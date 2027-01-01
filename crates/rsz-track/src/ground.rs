// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackUneven.cpp, world/TrackBuckle.cpp, world/Segment.cpp
//! The track as the wheels feel it: uneven, with dips at the joints of the rails, buckled, and with what one track takes over
//! from the next one it is joined to.

use std::collections::HashMap;

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Side, TrackKind, Way};

use crate::network::Network;
use crate::num::clamp;
use crate::segment::Placement;
use crate::track::Track;
use crate::uneven::{Amounts, DIP_REACH, Field, SIDE_PER_MM, UP_PER_MM};
use crate::uneven::{across_only, amounts_along, joint_dip, joint_roll, rail_phase};

/// How near an end of a path of a switch counts as being at a point, metres.
const AT_SWITCH: f64 = 0.3;
/// Ends of joined paths farther apart than that stay as they are, metres.
const JOINT_REACH: f64 = 0.2;
/// Ends less alike in direction than that stay as they are, cosine.
const JOINT_ALIKE: f64 = 0.9;

/// How uneven a switch is with the tracks it is joined to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Stray {
    paths: [Amounts; 2],
    ends: [[Amounts; 2]; 2],
}

/// Where a track is along the rails which run on from track to track.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    origin: f64,
    /// Against the direction of the track.
    back: bool,
}

/// What is worked out along the joined tracks. Empty when no track is uneven, and none has joints.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ground {
    field: Field,
    strays: Vec<Stray>,
    runs: Vec<Option<Run>>,
    /// How long the blades of switches are, as far as it was told.
    pub(crate) blades: HashMap<TrackId, [f64; 2]>,
}

impl Network {
    fn is_switch(&self, index: usize) -> bool {
        self.tracks[index].kind == TrackKind::Switch
    }

    fn joined_to(&self, index: usize) -> impl Iterator<Item = usize> {
        let [[start, end], [other_start, other_end]] = self.live[index].links;
        ([start, other_start, end, other_end].into_iter().flatten()).map(|link| link.track.index())
    }

    /// Works all of it out again.
    pub(crate) fn settle_ground(&mut self) {
        let any = self.tracks.iter().any(Track::is_uneven);
        let count = if any { self.tracks.len() } else { 0 };
        let mut strays = vec![Stray::default(); count];
        let mut done = vec![false; count];
        for index in 0..count {
            if self.is_switch(index) && !done[index] {
                self.settle_switches(index, &mut strays, &mut done);
            }
        }
        self.ground.strays = strays;
        let run_on = |network: &Self, index: usize| {
            network.tracks[index].joint_depth() > 0.0 || network.has_rail_joints(TrackId::from(index))
        };
        let any = (0..self.tracks.len()).any(|index| run_on(self, index));
        let mut runs = vec![None; if any { self.tracks.len() } else { 0 }];
        for index in 0..runs.len() {
            if runs[index].is_none() && run_on(self, index) {
                self.settle_run(index, &mut runs);
            }
        }
        self.ground.runs = runs;
    }

    /// The same if there is anything to work out.
    pub(crate) fn relink_uneven(&mut self) {
        if !self.ground.strays.is_empty() || !self.ground.runs.is_empty() {
            self.settle_ground();
        }
    }

    /// The switches joined to one another share the least unevenness of each path, and none where a plain track has none.
    fn settle_switches(&self, first: usize, strays: &mut [Stray], done: &mut [bool]) {
        let mut group = vec![first];
        done[first] = true;
        let mut next = 0;
        while let Some(&index) = group.get(next) {
            next += 1;
            for other in self.joined_to(index) {
                if self.is_switch(other) && !done[other] {
                    done[other] = true;
                    group.push(other);
                }
            }
        }
        let mut values = [0, 1].map(|path| self.tracks[first].declared(path));
        for &index in &group {
            for (path, value) in values.iter_mut().enumerate() {
                *value = value.least(self.tracks[index].declared(path));
            }
            for other in self.joined_to(index).filter(|other| !self.is_switch(*other)) {
                // any other comes to the value of the switch near it
                let theirs = self.tracks[other].declared(0);
                for value in &mut values {
                    if theirs.up <= 0.0 {
                        value.up = 0.0;
                    }
                    if theirs.side <= 0.0 {
                        value.side = 0.0;
                    }
                }
            }
        }
        for &index in &group {
            strays[index].paths = values;
        }
        for &index in &group {
            let paths = |other: usize, point: DVec3| {
                let paths = strays[other].paths;
                self.least_at(other, point, &paths, |path, _| paths[path])
            };
            let ends = [0, 1].map(|path| {
                [0, 1].map(|end| {
                    let point = self.tracks[index].paths[path].end(end);
                    let value = paths(index, point);
                    match self.live[index].links[path][end].map(|link| link.track.index()) {
                        Some(other) if self.is_switch(other) => value.least(paths(other, point)),
                        _ => value,
                    }
                })
            });
            strays[index].ends = ends;
        }
    }

    /// The least of the values of the ends of a switch at a point, or of its paths when none is there.
    fn least_at(
        &self,
        index: usize,
        point: DVec3,
        paths: &[Amounts; 2],
        value: impl Fn(usize, usize) -> Amounts,
    ) -> Amounts {
        let mut least = None;
        for (path, segment) in self.tracks[index].paths.iter().take(2).enumerate() {
            for end in 0..2 {
                if (segment.end(end) - point).length() < AT_SWITCH {
                    least = Some(least.unwrap_or(Amounts::MOST).least(value(path, end)));
                }
            }
        }
        least.unwrap_or_else(|| paths[0].least(paths[1]))
    }

    /// The next track of the rails past an end, and the end it is joined with.
    fn rails_onward(&self, index: usize, end: usize) -> Option<(usize, usize)> {
        let link = self.live[index].links[0][end]?;
        let other = link.track.index();
        let (own, track) = (&self.tracks[index], &self.tracks[other]);
        let dips = [own, track].map(|track| track.joint_depth() > 0.0);
        // the joints that dip run on by themselves, as they do without the joints drawn
        let same = if dips[0] || dips[1] {
            dips[0] && dips[1]
        } else {
            [index, other]
                .into_iter()
                .all(|track| self.has_rail_joints(TrackId::from(track)))
        };
        let runs_on = other != index && same && track.joint_distance == own.joint_distance;
        runs_on.then_some((other, usize::from(link.end)))
    }

    /// Where the start of a plain track lies along the run of the rails it is part of, and which way it follows that: 1 or -1.
    pub(crate) fn rail_run(&self, track: TrackId) -> Option<(f64, f64)> {
        let run = self.ground.runs.get(track.index()).copied().flatten()?;
        Some((run.origin, if run.back { -1.0 } else { 1.0 }))
    }

    /// Numbers the metres of the rails which run through a track, from the end of them with the lesser coordinates, so that
    /// the joints are where they are whichever track one starts from.
    fn settle_run(&self, first: usize, runs: &mut [Option<Run>]) {
        let walk = |mut end: usize| {
            let mut index = first;
            for _ in 0..self.tracks.len() {
                match self.rails_onward(index, end) {
                    Some((next, joined)) if next != first => {
                        index = next;
                        end = 1 - joined;
                    }
                    _ => break,
                }
            }
            (index, end)
        };
        let place = |(index, end): (usize, usize)| {
            let point = self.tracks[index].paths[0].end(end);
            (point.x, point.z)
        };
        let (mut at, other) = (walk(0), walk(1));
        if place(other) < place(at) {
            at = other;
        }
        let mut along = 0.0;
        let mut next = Some(at);
        while let Some((index, end)) = next
            && runs[index].is_none()
        {
            let length = self.tracks[index].paths[0].length();
            runs[index] = Some(Run {
                origin: if end == 0 { along } else { along + length },
                back: end != 0,
            });
            along += length;
            next = self.rails_onward(index, 1 - end);
        }
        // tracks joined one way only can leave this one out
        runs[first].get_or_insert(Run {
            origin: 0.0,
            back: false,
        });
    }

    /// How uneven a track is at a distance, millimetres.
    pub fn uneven_at(&self, track: TrackId, path: u8, distance: f64) -> Amounts {
        let index = track.index();
        let Some(owner) = self.tracks.get(index) else {
            return Amounts::default();
        };
        if owner.kind == TrackKind::Switch {
            let path = path & 1;
            let stray = self.ground.strays.get(index).copied().unwrap_or_default();
            let full = stray.paths[usize::from(path)];
            let length = owner.path(path).length();
            return amounts_along(full, stray.ends[usize::from(path)], distance, length);
        }
        let ends = [0, 1].map(|end| self.uneven_met(index, end));
        amounts_along(owner.declared(0), ends, distance, owner.paths[0].length())
    }

    /// The unevenness a plain track comes to at its end.
    fn uneven_met(&self, index: usize, end: usize) -> Amounts {
        let Some(link) = self.live[index].links[0][end] else {
            return Amounts::default();
        };
        let other = link.track.index();
        if self.is_switch(other) {
            let stray = self.ground.strays.get(other).copied().unwrap_or_default();
            let point = self.tracks[index].paths[0].end(end);
            return self.least_at(other, point, &stray.paths, |path, end| stray.ends[path][end]);
        }
        self.tracks[index]
            .declared(0)
            .least(self.tracks[other].declared(0))
    }

    /// The distance of a place on a track from the joint of the rails behind it, metres, along the rails which run on from
    /// track to track. None: the rails are welded, or the track has no dips at its joints.
    pub fn rail_phase(&self, track: TrackId, distance: f64) -> Option<f64> {
        let owner = self.tracks.get(track.index())?;
        let rail = f64::from(owner.joint_distance);
        if owner.joint_depth() <= 0.0 || rail <= 2.0 * DIP_REACH {
            return None;
        }
        let (origin, way) = self.rail_run(track)?;
        Some(rail_phase(origin + way * distance, rail))
    }

    /// How far the rails are down at the joint near a place, metres.
    fn dip_at(&self, index: usize, distance: f64) -> f64 {
        let Some(phase) = self.rail_phase(TrackId::from(index), distance) else {
            return 0.0;
        };
        let track = &self.tracks[index];
        let depth = track.joint_depth();
        let ends = self.live[index].links[0].map(|link| {
            let other = link.map(|link| &self.tracks[link.track.index()]);
            match other.filter(|other| other.joint_distance == track.joint_distance) {
                Some(other) => depth.min(other.joint_depth()),
                None => 0.0,
            }
        });
        let length = track.paths[0].length();
        joint_dip(
            phase,
            f64::from(track.joint_distance),
            depth,
            ends,
            distance,
            length,
        )
    }

    /// How far a point of a track is from where the scenery has it.
    pub(crate) fn stray(
        &self,
        index: usize,
        point: DVec3,
        amount: Amounts,
        distance: f64,
        across: DVec3,
    ) -> DVec3 {
        let mut stray = DVec3::ZERO;
        if self.tracks[index].is_uneven() {
            let field = self.ground.field.at(point);
            stray = DVec3::new(
                field.x * amount.side * SIDE_PER_MM,
                field.y * amount.up * UP_PER_MM,
                field.z * amount.side * SIDE_PER_MM,
            );
            stray.y -= self.dip_at(index, distance);
        }
        if let Some(buckle) = &self.live[index].buckle {
            stray += across * buckle.offset(distance);
        }
        stray
    }

    pub(crate) fn field(&self) -> &Field {
        &self.ground.field
    }

    /// Where an axle is at a distance along a path of a track, and how it is turned. The direction and the slope are those of
    /// the design: the physics takes the grade and the radius from them.
    pub fn placement(&self, track: TrackId, path: u8, distance: f64) -> Placement {
        let index = track.index();
        let Some(owner) = self.tracks.get(index) else {
            return Placement::default();
        };
        let mut place = owner.path(path).placement(distance);
        let uneven = owner.is_uneven();
        if !uneven && self.live[index].buckle.is_none() {
            return place;
        }
        let gauge = owner.gauge();
        let amount = if uneven {
            self.uneven_at(track, path, distance)
        } else {
            Amounts::default()
        };
        let across = place.across();
        let field = &self.ground.field;
        place.roll += (UP_PER_MM
            * (amount.up * field.roll(place.position, across, gauge)
                + amount.cross * field.level(place.position, across) / gauge)) as f32;
        place.position += across_only(
            self.stray(index, place.position, amount, distance, across),
            across,
        );
        place
    }

    /// How the unevenness bends a track around a place, 1/m along each axis of the world, over about a bogie. Without the
    /// buckle.
    pub fn uneven_bend(&self, track: TrackId, path: u8, distance: f64) -> DVec3 {
        const REACH: f64 = 1.5;
        let index = track.index();
        let Some(owner) = self.tracks.get(index).filter(|owner| owner.is_uneven()) else {
            return DVec3::ZERO;
        };
        let segment = owner.path(path);
        let strayed = |at: f64| {
            // past the ends of the path straight on: a short curved one would run off
            let on = clamp(at, 0.0, segment.length());
            let t = segment.parameter(on);
            let mut point = segment.point(t);
            let direction = segment.direction(t, 0.1 / segment.length());
            if on != at && direction.length() > 0.0 {
                point += direction * ((at - on) / direction.length());
            }
            let mut stray = DVec3::ZERO;
            let amount = self.uneven_at(track, path, at);
            let field = self.ground.field.at(point);
            stray.x = field.x * amount.side * SIDE_PER_MM;
            stray.y = field.y * amount.up * UP_PER_MM - self.dip_at(index, at);
            stray.z = field.z * amount.side * SIDE_PER_MM;
            stray
        };
        (strayed(distance + REACH) - 2.0 * strayed(distance) + strayed(distance - REACH)) / (REACH * REACH)
    }

    /// The curvature a buckle adds at a place, 1/m, averaged over `base` metres: positive bends the track the way it bends
    /// already, or to the right on a straight.
    pub fn buckle_curvature(&self, track: TrackId, distance: f64, base: f64) -> f64 {
        let Some(buckle) = self.state(track).buckle.filter(|buckle| buckle.within(distance)) else {
            return 0.0;
        };
        let bend = buckle.mean_bend(distance, base);
        match self
            .tracks
            .get(track.index())
            .and_then(|track| track.plan_radius(distance).1)
        {
            // the centre of the curve is away from the outer side
            Some(Side::Right) => -bend,
            _ => bend,
        }
    }

    /// How an end of a path meets the track joined to it.
    fn meet(&self, index: usize, path: usize, end: usize, other: usize) -> (Option<(DVec3, DVec3)>, f32) {
        let (track, neighbour) = (&self.tracks[index], &self.tracks[other]);
        let segment = &track.paths[path];
        let own = segment.design_roll(end);
        let mut result = (None, own);
        let at = |segment: &crate::segment::Segment, end: usize| {
            segment.plan_frame(if end == 0 { 0.0 } else { segment.length() })
        };
        let (point, across) = at(segment, end);
        let mut closest = JOINT_REACH;
        let paths = if neighbour.kind == TrackKind::Switch { 2 } else { 1 };
        for theirs in neighbour.paths.iter().take(paths) {
            for their_end in 0..2 {
                // laid towards each other, they look across and lean to opposite sides
                let sign = if their_end == end { -1.0 } else { 1.0 };
                let (their_point, their_across) = at(theirs, their_end);
                let their_across = their_across * sign;
                let gap = (their_point - point).length();
                if gap >= closest || across.dot(their_across) < JOINT_ALIKE {
                    continue;
                }
                closest = gap;
                let middle = 0.5 * (point + their_point);
                result.0 = Some((middle, (across + their_across).normalize()));
                if track.way == Way::Rail {
                    let their = theirs.design_roll(their_end) * sign as f32;
                    result.1 = joint_roll(
                        own,
                        their,
                        track.kind == TrackKind::Switch,
                        neighbour.kind == TrackKind::Switch,
                    );
                }
            }
        }
        result
    }

    /// Brings the ends of a track to those of its neighbours: halfway in their place, for what is drawn, and in their cant.
    pub(crate) fn share_joints(&mut self, index: usize) {
        let paths = if self.is_switch(index) { 2 } else { 1 };
        for path in 0..paths.min(self.tracks[index].paths.len()) {
            for end in 0..2 {
                let other = self.live[index].links[path][end].map(|link| link.track.index());
                let joined = other.filter(|other| {
                    // those made on the way leave the ends of the others as they are
                    let alike = |other: &Track| other.way == self.tracks[index].way && !other.made;
                    *other != index && !self.tracks[index].made && alike(&self.tracks[*other])
                });
                let (place, roll) = match joined {
                    Some(other) => self.meet(index, path, end, other),
                    None => (None, self.tracks[index].paths[path].design_roll(end)),
                };
                // a track as it was needn't be packed anew
                if !self.tracks[index].paths[path].is_joined_so(end, place, roll) {
                    self.tracks[index].paths[path].set_joint(end, place, roll);
                }
            }
        }
    }
}
