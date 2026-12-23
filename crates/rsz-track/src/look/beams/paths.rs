// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperPaths.cpp, world/SleeperGeometry.h
//! The paths of the tracks as the sleepers are laid out along them: sampled in plan, with how close they run to each other.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::super::gauge::{plan, unit};
use super::super::knots::mix;
use super::super::rules::{
    BEAM_OVERHANG, BEAM_OVERHANG_MIN, COPLANAR, END_GAP, GRID_ANGLE, HALF_WIDTH, LEVEL_TOLERANCE, RAIL_REACH,
    SAMPLE_STEP,
};
use super::super::world::World;

/// So many samples have a box of their own.
const BLOCK: usize = 24;

/// A path by samples along it.
#[derive(Clone, Debug)]
pub(super) struct Sampled {
    pub track: usize,
    pub path: usize,
    pub switch: bool,
    pub length: f64,
    pub gauge: f64,
    /// How far out from the middle its rails reach.
    pub rails: f64,
    /// Half the length of the sleepers of the path alone, and of the plain ones it lays.
    pub reach: f64,
    pub half: f64,
    /// The length of the line of tracks it is part of.
    pub line: f64,
    /// It runs level and without cant.
    pub level: bool,
    pub feet: f64,
    pub points: Vec<DVec3>,
    pub distances: Vec<f64>,
    pub low: DVec2,
    pub high: DVec2,
    boxes: Vec<(DVec2, DVec2)>,
}

/// The angle between two directions, either way along them.
pub(super) fn angle_between(a: DVec2, b: DVec2) -> f64 {
    a.dot(b).abs().min(1.0).acos()
}

/// The direction turned from x to z.
pub(super) fn rotated(direction: DVec2, angle: f64) -> DVec2 {
    let (sin, cos) = angle.sin_cos();
    dvec2(
        direction.x * cos - direction.y * sin,
        direction.x * sin + direction.y * cos,
    )
}

/// The angle a direction is turned off the forward way, either way along it.
pub(super) fn turn_off(forward: DVec2, direction: DVec2) -> f64 {
    let direction = if forward.dot(direction) < 0.0 {
        -direction
    } else {
        direction
    };
    forward.perp_dot(direction).atan2(forward.dot(direction))
}

impl World {
    /// The length of the line of tracks joined end to end a plain track is part of. It goes on through the main path of a switch and
    /// ends where it comes to the branch.
    fn line_length(&self, track: usize) -> f64 {
        if self.rails[track].switch {
            return 0.0;
        }
        let mut result = self.rails[track].length(0);
        for end in 0..2 {
            let (mut last, mut next) = (track, self.neighbour(track, 0, end));
            for _ in 0..1000 {
                let Some(current) = next.filter(|next| *next != track) else {
                    break;
                };
                let rail = &self.rails[current];
                let onward = |end: usize| self.neighbour(current, 0, end);
                let from_start =
                    onward(0) == Some(last) || (rail.switch && self.neighbour(current, 1, 0) == Some(last));
                if rail.switch && !from_start && onward(1) != Some(last) {
                    break;
                }
                result += rail.length(0);
                last = current;
                next = onward(usize::from(from_start));
            }
        }
        result
    }

    /// The paths of a track by samples.
    pub(super) fn sampled(&self, track: usize) -> Vec<Sampled> {
        let rail = &self.rails[track];
        let line = self.line_length(track);
        (rail.paths.iter().enumerate())
            .map(|(path, segment)| {
                let length = segment.length();
                let count = (length / SAMPLE_STEP).ceil().clamp(1.0, 100_000.0) as usize;
                let distances: Vec<f64> = (0..=count).map(|i| length * i as f64 / count as f64).collect();
                let points: Vec<DVec3> = distances.iter().map(|at| segment.point_at(*at)).collect();
                let level = segment.rolls().iter().all(|roll| roll.abs() < 1e-6)
                    && segment.roll_at(0.5 * length).abs() < 1e-6
                    && points.iter().all(|point| (point.y - points[0].y).abs() <= 1e-4);
                let bounds = |points: &[DVec3]| {
                    points
                        .iter()
                        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(low, high), point| {
                            (low.min(plan(*point)), high.max(plan(*point)))
                        })
                };
                let boxes = (0..count)
                    .step_by(BLOCK)
                    .map(|i| bounds(&points[i..=(i + BLOCK).min(count)]))
                    .collect();
                let (low, high) = bounds(&points);
                let rails = 0.5 * rail.gauge + RAIL_REACH;
                Sampled {
                    track,
                    path,
                    switch: rail.switch,
                    length,
                    gauge: rail.gauge,
                    rails,
                    reach: rails + BEAM_OVERHANG,
                    half: rail.beams.map_or(rails + BEAM_OVERHANG, |beams| beams.half),
                    line,
                    level,
                    feet: points[0].y - self.seat(track),
                    points,
                    distances,
                    low,
                    high,
                    boxes,
                }
            })
            .collect()
    }

    /// The middle between the feet of the rails, across to the right one with the cant, and along with the grade.
    fn rail_frame(&self, path: &Sampled, distance: f64) -> [DVec3; 3] {
        let segment = &self.rails[path.track].paths[path.path];
        let at = |d: f64| segment.point_at(d.clamp(0.0, path.length));
        let along = (at(distance + 0.1) - at(distance - 0.1)).normalize_or(DVec3::Z);
        let flat = DVec3::new(-along.z, 0.0, along.x).normalize_or(DVec3::X);
        let (sin, cos) = f64::from(segment.roll_at(distance)).sin_cos();
        let across = flat * cos - DVec3::Y * sin;
        [at(distance) - DVec3::Y * self.seat(path.track), across, along]
    }

    /// How far the feet of the rails of a path at a point stand off the plane of those of the other path.
    pub(super) fn off_plane(&self, path: &Sampled, point: DVec3, other: &Sampled) -> f64 {
        if path.level && other.level {
            return (path.feet - other.feet).abs();
        }
        let [middle, across, _] = self.rail_frame(path, path.nearest_on(plan(point)).0);
        let [their_middle, their_across, their_along] =
            self.rail_frame(other, other.nearest_on(plan(point)).0);
        let normal = their_across.cross(their_along).normalize_or(DVec3::Y);
        let off = |side: f64| {
            (middle + across * (side * path.gauge) - their_middle)
                .dot(normal)
                .abs()
        };
        off(-0.5).max(off(0.5))
    }

    /// Whether a path at a point is carried by the beams of another one, which it runs beside so close that their plain sleepers would
    /// touch, and in one plane with it, or too close to be parted. Where they cross too wide for one timber, only where the sleepers
    /// would meet.
    pub(super) fn shares_with(
        &self,
        path: &Sampled,
        point: DVec3,
        direction: DVec2,
        other: &Sampled,
    ) -> bool {
        let Some((gap, theirs)) = other.beside(point, path.half + other.half + HALF_WIDTH + END_GAP) else {
            return false;
        };
        let angle = angle_between(direction, theirs);
        if angle >= GRID_ANGLE {
            return gap < other.half + HALF_WIDTH + END_GAP;
        }
        gap < path.touching(other, angle)
            && (gap < path.shared_spacing(other) || self.off_plane(path, point, other) <= COPLANAR)
    }
}

impl Sampled {
    /// The direction in plan about a distance.
    pub fn heading(&self, distance: f64) -> DVec2 {
        let i = (self.distances.partition_point(|at| *at <= distance)).clamp(1, self.points.len() - 1);
        plan(self.points[i] - self.points[i - 1]).normalize_or(DVec2::Y)
    }

    /// Whether this one lays the beams where the two are merged: a switch before a plain track, the main path before the branch, a
    /// longer line before a shorter one.
    pub fn before(&self, other: &Self) -> bool {
        if self.switch != other.switch {
            return self.switch;
        }
        if self.path != other.path {
            return self.path < other.path;
        }
        if (self.line - other.line).abs() > 0.001 {
            return self.line > other.line;
        }
        if (self.length - other.length).abs() > 0.001 {
            return self.length > other.length;
        }
        self.track < other.track
    }

    pub fn near(&self, point: DVec3, distance: f64) -> bool {
        let point = plan(point);
        point.cmpgt(self.low - distance).all() && point.cmplt(self.high + distance).all()
    }

    /// How far a point is from the path in plan and which way that runs there, if it is beside it within a distance, at about the same
    /// level, and not past an end.
    pub fn beside(&self, point: DVec3, distance: f64) -> Option<(f64, DVec2)> {
        if self.points.len() < 2 || !self.near(point, distance) {
            return None;
        }
        let place = plan(point);
        let mut nearest = distance * distance;
        let mut found = None;
        let last = self.points.len() - 2;
        for (block, (low, high)) in self.boxes.iter().enumerate() {
            if place.clamp(*low, *high).distance_squared(place) > nearest {
                continue;
            }
            let first = block * BLOCK;
            for i in first..=(first + BLOCK - 1).min(last) {
                let (from, to) = (self.points[i], self.points[i + 1]);
                let (chord, offset) = (plan(to - from), place - plan(from));
                let squared = chord.length_squared();
                let along = if squared > 0.0 {
                    offset.dot(chord) / squared
                } else {
                    0.0
                };
                let share = along.clamp(0.0, 1.0);
                let gap = (offset - chord * share).length_squared();
                if gap >= nearest || (mix(from.y, to.y, share) - point.y).abs() > LEVEL_TOLERANCE {
                    continue;
                }
                nearest = gap;
                let past = (i == 0 && along < 1e-6) || (i == last && along > 1.0 - 1e-6);
                found = Some((past, unit(chord)));
            }
        }
        found
            .filter(|(past, _)| !past)
            .map(|(_, direction)| (nearest.sqrt(), direction))
    }

    /// The place nearest to a point in plan: the distance along, where it is and which way the path runs.
    pub fn nearest_on(&self, point: DVec2) -> (f64, DVec2, DVec2) {
        let mut best = (0.0, plan(self.points[0]), self.heading(0.0));
        let mut nearest = f64::INFINITY;
        for (block, (low, high)) in self.boxes.iter().enumerate() {
            if point.clamp(*low, *high).distance_squared(point) > nearest {
                continue;
            }
            let first = block * BLOCK;
            for i in first..(first + BLOCK).min(self.points.len() - 1) {
                let from = plan(self.points[i]);
                let chord = plan(self.points[i + 1]) - from;
                let squared = chord.length_squared();
                if squared <= 0.0 {
                    continue;
                }
                let along = ((point - from).dot(chord) / squared).clamp(0.0, 1.0);
                let position = from + chord * along;
                let gap = position.distance_squared(point);
                if gap < nearest {
                    nearest = gap;
                    best = (
                        mix(self.distances[i], self.distances[i + 1], along),
                        position,
                        unit(chord),
                    );
                }
            }
        }
        best
    }

    /// How far apart the middles of two paths at an angle are where their plain sleepers would just touch.
    pub fn touching(&self, other: &Self, angle: f64) -> f64 {
        other.half + self.half * angle.cos() + HALF_WIDTH * angle.sin() + END_GAP
    }

    /// How close two paths run where their sleepers can't be laid apart.
    pub fn shared_spacing(&self, other: &Self) -> f64 {
        self.rails + other.rails + 2.0 * BEAM_OVERHANG_MIN + END_GAP
    }

    /// The stretches where a test of the place and the direction holds, the ends narrowed down.
    pub fn stretches(&self, test: impl Fn(DVec3, DVec2) -> bool) -> Vec<DVec2> {
        let holds = |distance: f64| {
            let edge = (0.5 * self.length).min(0.01);
            let at = distance.clamp(edge, self.length - edge);
            let i = (self.distances.partition_point(|d| *d <= at)).clamp(1, self.points.len() - 1);
            let share = (at - self.distances[i - 1]) / (self.distances[i] - self.distances[i - 1]).max(1e-9);
            test(self.points[i - 1].lerp(self.points[i], share), self.heading(at))
        };
        let count = (self.length / (0.5 * SAMPLE_STEP)).ceil().clamp(1.0, 200_000.0) as usize;
        let mut result = Vec::new();
        let (mut was, mut start, mut last) = (holds(0.0), 0.0, 0.0);
        for step in 1..=count {
            let distance = self.length * step as f64 / count as f64;
            let is = holds(distance);
            if is != was {
                let (mut low, mut high) = (last, distance);
                for _ in 0..8 {
                    let middle = 0.5 * (low + high);
                    if holds(middle) == was {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                let edge = 0.5 * (low + high);
                if was {
                    result.push(dvec2(start, edge));
                }
                (start, was) = (edge, is);
            }
            last = distance;
        }
        if was {
            result.push(dvec2(start, self.length));
        }
        result
    }
}
