// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperFastenings.cpp
//! The fastenings of the rails on the beams. Which rails lie on a timber, and what each is there, is found as in the original. The parts
//! are our own: rails whose fastenings would touch lie on one plate, with clips where there is room between them.

use rsz_core::glam::{DMat4, DVec2, DVec3, dvec2};

use super::SleeperKind;
use super::beams::Beam;
use super::crossings::SIDES;
use super::gauge::{meet, plan, unit};
use super::knots::{self, Line, mix};
use super::layout::{part_offsets, part_rises};
use super::parts::Shape;
use super::rules::{
    CHAIR_LEAD, CHECK_SEATS, CROSSING_SINE_MIN, FASTENING_CLIP, FASTENING_GAP, FASTENING_MERGE,
    FASTENING_STEP, HALF_WIDTH, LEVEL_TOLERANCE, PITCH, PLATE, SLIDE,
};
use super::world::World;

/// What a rail is where it lies on a timber. The later ones win where two lie on one another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Role {
    Blade,
    Plain,
    Checked,
    Stock,
}

/// A rail by points along its middle.
#[derive(Clone, Debug)]
pub(super) struct Run {
    points: Vec<DVec3>,
    distances: Vec<f64>,
    /// In plan, towards the middle of its track.
    inward: Vec<DVec2>,
    low: DVec2,
    high: DVec2,
    blade: Option<DVec2>,
    stock: Option<DVec2>,
    checks: Vec<DVec2>,
    /// How far its foot is raised, metres.
    rises: Line,
    /// Half the foot.
    foot: f64,
}

/// Where a rail lies on a beam.
#[derive(Clone, Copy, Debug)]
struct Hit {
    /// Along the beam.
    at: f64,
    role: Role,
    /// Which way along the beam the middle of its track is.
    inward: f64,
    /// The same in plan, square to the rail.
    square: DVec2,
    foot: f64,
    rise: f64,
}

/// Where a rail lies on a timber, for the fastenings of a model.
#[derive(Clone, Copy, Debug)]
pub(super) struct Seat {
    /// Along the timber.
    pub at: f64,
    /// Under the middle of the rail, on the top of the timber.
    pub point: DVec3,
    pub role: Role,
    /// Square to the rail, level, towards the middle of its track.
    pub inward: DVec3,
    /// Half the foot.
    pub foot: f64,
    /// How far its foot is raised.
    pub rise: f64,
}

/// A part of a fastening put somewhere.
pub(super) type Put = (Shape, DMat4);

impl Run {
    fn role(&self, distance: f64) -> Role {
        let within = |stretch: &DVec2| (stretch.x..=stretch.y).contains(&distance);
        if self.blade.as_ref().is_some_and(within) {
            Role::Blade
        } else if self.stock.as_ref().is_some_and(within) {
            Role::Stock
        } else if self.checks.iter().any(within) {
            Role::Checked
        } else {
            Role::Plain
        }
    }
}

impl World {
    /// The rails of a track in their parts between the cuts.
    fn runs(&self, track: usize) -> &[Run] {
        self.memo[track].runs.get_or_init(|| {
            let rail = &self.rails[track];
            let size = self.shape(track).size;
            let mut runs = Vec::new();
            let plan = rail.cut.then(|| self.plan(track));
            for (path, segment) in rail.paths.iter().enumerate() {
                let length = segment.length();
                for side in SIDES {
                    let index = usize::from(side > 0.0);
                    let cuts = plan.map_or(&[][..], |plan| &plan.plans[path][index]);
                    let is_blade = rail.switch && side == rail.blade_side(path);
                    let stock = (rail.switch && !is_blade).then(|| {
                        let tip = self.blade(track, 1 - path).tip;
                        dvec2((tip - CHAIR_LEAD).max(0.0), self.blade_length(track, 1 - path))
                    });
                    let blade = is_blade.then(|| dvec2(0.0, self.blade_length(track, path)));
                    let guards = plan.map_or(&[][..], |plan| &plan.guards[path][index]);
                    // the guard rails of crossings at wide angles lie on the chairs of check rails
                    let mut checks: Vec<DVec2> =
                        guards.iter().map(|guard| dvec2(guard.from, guard.to)).collect();
                    if let Some(plan) = plan {
                        checks.extend(
                            plan.checks[path][index]
                                .iter()
                                .map(|check| dvec2(check.from, check.to)),
                        );
                    }
                    let mut add = |from: f64, to: f64, offsets: &Line, rises: Line| {
                        if to - from < FASTENING_MERGE {
                            return;
                        }
                        let count = ((to - from) / FASTENING_STEP).ceil().clamp(1.0, 1e5) as usize;
                        let mut run = Run {
                            points: Vec::with_capacity(count + 1),
                            distances: Vec::with_capacity(count + 1),
                            inward: Vec::with_capacity(count + 1),
                            low: DVec2::INFINITY,
                            high: DVec2::NEG_INFINITY,
                            blade,
                            stock,
                            checks: checks.clone(),
                            rises,
                            foot: size.web - size.low,
                        };
                        for i in 0..=count {
                            let distance = mix(from, to, i as f64 / count as f64);
                            let (point, across) = segment.plan_frame(distance);
                            let far = 0.5 * rail.gauge + size.web + knots::sample(offsets, distance, 0.0);
                            let place = point + across * (side * far);
                            run.points.push(place);
                            run.distances.push(distance);
                            run.inward.push(super::gauge::plan(across) * -side);
                            run.low = run.low.min(super::gauge::plan(place));
                            run.high = run.high.max(super::gauge::plan(place));
                        }
                        runs.push(run);
                    };
                    for i in 0..=cuts.len() {
                        let (before, after) = (i.checked_sub(1).and_then(|i| cuts.get(i)), cuts.get(i));
                        let from = before.map_or(0.0, |cut| cut.start.max(0.0));
                        // over the gap at an obtuse crossing, where its check rail lies
                        let to = after.map_or(length, |cut| cut.end.max(cut.start).min(length));
                        let heel = blade.map_or(0.0, |blade| blade.y);
                        let mut rises = part_rises(before, after, stock, heel);
                        rises.iter_mut().for_each(|knot| knot.y *= SLIDE);
                        add(from, to, &part_offsets(before, after), rises);
                    }
                }
            }
            runs
        })
    }

    /// The rails lying across a beam, in order along it.
    fn hits(&self, beam: &Beam, near: &[usize]) -> Vec<Hit> {
        let start = plan(beam.from);
        let span = plan(beam.to) - start;
        let length = span.length();
        let axis = unit(span);
        let (low, high) = (start.min(start + span), start.max(start + span));
        let mut hits = Vec::new();
        for run in near.iter().flat_map(|track| self.runs(*track)) {
            if run.high.cmplt(low).any() || run.low.cmpgt(high).any() {
                continue;
            }
            for i in 1..run.points.len() {
                let from = plan(run.points[i - 1]);
                let chord = plan(run.points[i]) - from;
                let Some((u, v)) = meet(start, span, from, chord, 1e-12) else {
                    continue;
                };
                let last = i + 1 == run.points.len();
                if !(0.0..=1.0).contains(&u) || !(v >= 0.0 && (v < 1.0 || (last && v == 1.0))) {
                    continue;
                }
                let level = mix(run.points[i - 1].y, run.points[i].y, v) - mix(beam.from.y, beam.to.y, u);
                if axis.perp_dot(unit(chord)).abs() < CROSSING_SINE_MIN || level.abs() > LEVEL_TOLERANCE {
                    continue;
                }
                let distance = mix(run.distances[i - 1], run.distances[i], v);
                hits.push(Hit {
                    at: u * length,
                    role: run.role(distance),
                    inward: run.inward[i].dot(axis).signum(),
                    square: run.inward[i],
                    foot: run.foot,
                    rise: knots::sample(&run.rises, distance, 0.0),
                });
            }
        }
        hits.sort_by(|a, b| a.at.total_cmp(&b.at));
        // one where several lie on one another, but the blades, which slide on the chairs of their stock rails
        let mut merged: Vec<Hit> = Vec::new();
        let mut last = f64::NEG_INFINITY;
        for hit in hits {
            match merged.last_mut() {
                Some(kept) if hit.at - last < FASTENING_MERGE => {
                    let rise = kept.rise.max(hit.rise);
                    if hit.role > kept.role {
                        *kept = hit;
                    }
                    kept.rise = rise;
                }
                _ => merged.push(hit),
            }
            last = hit.at;
        }
        merged.retain(|hit| hit.role != Role::Blade);
        merged
    }

    /// Where rails lie along a timber rather than across it, as those of a track crossing another square to it do.
    fn lying_along(&self, beam: &Beam, near: &[usize]) -> Vec<(f64, f64)> {
        let start = plan(beam.from);
        let span = plan(beam.to) - start;
        let (length, axis, side) = (span.length(), unit(span), unit(plan(beam.along)));
        let mut found: Vec<(f64, f64)> = Vec::new();
        for run in near.iter().flat_map(|track| self.runs(*track)) {
            for (i, point) in run.points.iter().enumerate() {
                let offset = plan(*point) - start;
                let (at, out) = (offset.dot(axis), offset.dot(side));
                let way =
                    plan(run.points[(i + 1).min(run.points.len() - 1)] - run.points[i.saturating_sub(1)]);
                let on = (0.1..=length - 0.1).contains(&at)
                    && out > -HALF_WIDTH + 0.02
                    && out <= HALF_WIDTH + 0.02
                    && axis.perp_dot(unit(way)).abs() < CROSSING_SINE_MIN
                    && (point.y - beam.from.y).abs() < LEVEL_TOLERANCE;
                if on && found.iter().all(|(other, _)| (other - at).abs() >= 0.8 * PITCH) {
                    found.push((at, out));
                }
            }
        }
        found
    }

    /// Where rails lie on a timber.
    pub fn seats(&self, beam: &Beam, near: &[usize]) -> Vec<Seat> {
        let span = beam.to - beam.from;
        let length = plan(span).length().max(1e-6);
        let seat = |hit: Hit| Seat {
            at: hit.at,
            point: beam.from + span * (hit.at / length),
            role: hit.role,
            inward: DVec3::new(hit.square.x, 0.0, hit.square.y),
            foot: hit.foot,
            rise: hit.rise,
        };
        self.hits(beam, near).into_iter().map(seat).collect()
    }

    /// The parts of the fastenings on a beam of a track. `near`: the tracks whose rails may lie on it.
    pub fn fastenings(&self, beam: &Beam, kind: SleeperKind, near: &[usize], put: &mut Vec<Put>) {
        let length = beam.from.distance(beam.to);
        let Some(frame) = Frame::new(beam).filter(|_| length > 0.3) else {
            return;
        };
        let clip = match kind {
            SleeperKind::Concrete => Shape::ElasticClip,
            SleeperKind::Timber => Shape::BoltedClip,
        };
        if beam.plain {
            // nothing but its own two rails: the core is from the foot of the one to that of the other
            let foot = 2.0 * (super::rules::RAIL_REACH - super::rules::RAIL_WEB);
            let half = 0.5 * foot;
            for at in [beam.core[0] + half, beam.core[1] - half] {
                put.push((
                    Shape::Plate,
                    frame.wide(at - half - FASTENING_CLIP, at + half + FASTENING_CLIP, 0.0, PLATE),
                ));
                put.push((clip, frame.at(at + half, PLATE, 1.0)));
                put.push((clip, frame.at(at - half, PLATE, -1.0)));
            }
            return;
        }
        let hits = self.hits(beam, near);
        // how far each reaches: with its check rail on the inside
        let reach = |hit: &Hit| {
            let mut ends = [hit.at - hit.foot, hit.at + hit.foot];
            if hit.role == Role::Checked {
                let check = hit.at + hit.inward * CHECK_SEATS;
                ends = [
                    ends[0].min(check - 0.6 * hit.foot),
                    ends[1].max(check + 0.6 * hit.foot),
                ];
            } else if hit.role == Role::Stock {
                let slide = hit.at + hit.inward * (hit.foot + 0.13);
                ends = [ends[0].min(slide), ends[1].max(slide)];
            }
            ends
        };
        let mut first = 0;
        let mut taken: Vec<[f64; 2]> = Vec::new();
        while first < hits.len() {
            let mut last = first;
            let [low, mut high] = reach(&hits[first]);
            let mut low = low;
            while let Some(next) = hits.get(last + 1) {
                let ends = reach(next);
                if ends[0] - high >= 2.0 * FASTENING_CLIP + FASTENING_GAP {
                    break;
                }
                (low, high) = (low.min(ends[0]), high.max(ends[1]));
                last += 1;
            }
            let group = &hits[first..=last];
            // raised as a blade where all of its rails are
            let lift = group.iter().map(|hit| hit.rise).fold(f64::INFINITY, f64::min);
            let edges = [
                (low - FASTENING_CLIP).max(0.02),
                (high + FASTENING_CLIP).min(length - 0.02),
            ];
            put.push((Shape::Plate, frame.wide(edges[0], edges[1], 0.0, PLATE + lift)));
            taken.push(edges);
            for (i, hit) in group.iter().enumerate() {
                let foot = [hit.at - hit.foot, hit.at + hit.foot];
                if hit.rise - lift > 0.002 {
                    put.push((
                        Shape::Plate,
                        frame.wide(foot[0], foot[1], PLATE + lift, hit.rise - lift),
                    ));
                }
                for (end, way) in [-1.0, 1.0].into_iter().enumerate() {
                    let edge = foot[end];
                    let beside = if way < 0.0 {
                        i.checked_sub(1).and_then(|i| group.get(i))
                    } else {
                        group.get(i + 1)
                    };
                    let room = beside.map_or(1.0, |other| (other.at - edge) * way - other.foot);
                    let inside = way == hit.inward;
                    match hit.role {
                        Role::Stock if inside => {
                            let (a, b) = (edge + way * 0.004, edge + way * 0.13);
                            put.push((Shape::Slide, frame.wide(a.min(b), a.max(b), PLATE, SLIDE - 0.001)));
                        }
                        Role::Stock if room > 0.12 => put.push((Shape::Brace, frame.at(edge, PLATE, way))),
                        Role::Checked if inside => put.push((
                            Shape::CheckChair,
                            frame.at(hit.at + way * (CHECK_SEATS + 0.01), PLATE, way),
                        )),
                        // one between two rails close to each other, put by the first of them
                        _ if room >= 2.0 * 0.075 || (room >= 0.05 && way > 0.0) => {
                            put.push((clip, frame.at(edge, PLATE + hit.rise, way)));
                        }
                        _ => {}
                    }
                }
            }
            first = last + 1;
        }
        for (at, out) in self.lying_along(beam, near) {
            let free = taken
                .iter()
                .all(|edges| at < edges[0] - 0.12 || at > edges[1] + 0.12);
            if free {
                put.push((Shape::Plate, frame.lengthways(at, out)));
            }
        }
    }
}

/// The frame of a beam: along it, up, and along the track, from the middle of its top at its first end.
struct Frame {
    origin: DVec3,
    x: DVec3,
    y: DVec3,
    z: DVec3,
}

impl Frame {
    fn new(beam: &Beam) -> Option<Self> {
        let (x, y, z) = axes(beam)?;
        Some(Self {
            origin: beam.from,
            x,
            y,
            z,
        })
    }

    fn matrix(&self, at: f64, up: f64, out: f64, scale: DVec3, turned: bool) -> DMat4 {
        let (x, z) = if turned {
            (self.z, -self.x)
        } else {
            (self.x, self.z)
        };
        DMat4::from_cols(
            (x * scale.x).extend(0.0),
            (self.y * scale.y).extend(0.0),
            (z * scale.z).extend(0.0),
            (self.origin + self.x * at + self.y * up + self.z * out).extend(1.0),
        )
    }

    /// A part one metre wide and high as it is made, from one place to another.
    fn wide(&self, from: f64, to: f64, up: f64, height: f64) -> DMat4 {
        self.matrix(
            0.5 * (from + to),
            up,
            0.0,
            DVec3::new(to - from, height, 1.0),
            false,
        )
    }

    /// A part with its +x the given way along the beam. It goes round by half, so that nothing is mirrored.
    fn at(&self, at: f64, up: f64, way: f64) -> DMat4 {
        self.matrix(at, up, 0.0, DVec3::new(way, 1.0, way), false)
    }

    /// A plate under a rail which runs along the beam.
    fn lengthways(&self, at: f64, out: f64) -> DMat4 {
        let width = 0.15 + 2.0 * FASTENING_CLIP;
        self.matrix(at, 0.0, out, DVec3::new(width, PLATE, 1.0), true)
    }
}

/// The axes of a beam: along it, up and along the track.
pub(super) fn axes(beam: &Beam) -> Option<(DVec3, DVec3, DVec3)> {
    let x = (beam.to - beam.from).try_normalize()?;
    let z = (beam.along - x * beam.along.dot(x)).try_normalize()?;
    let y = z.cross(x);
    Some(if y.y < 0.0 { (x, -y, -z) } else { (x, y, z) })
}
