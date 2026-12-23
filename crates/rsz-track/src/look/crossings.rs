// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCrossings.cpp
//! Where the rails of a track cross those of others, and the frog of a switch.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::gauge::{Gauge, meet, plan, unit};
use super::knots::mix;
use super::rules::{FLANGEWAY, MIDDLE_ANGLE};
use super::world::{World, overlap};
use crate::segment::Segment;

/// The sides of a track: the rail on the left, and that on the right.
pub(super) const SIDES: [f64; 2] = [-1.0, 1.0];

/// How far apart the boxes around the middles of two tracks may be while their rails cross.
const RAILS_OUT: f64 = 3.2;

/// Where a rail of a track crosses a rail of another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Crossing {
    /// The other one.
    pub track: usize,
    pub path: usize,
    /// The rail of ours: 1 the right one, -1 the left one.
    pub side: f64,
    /// The distance along our path; past its ends where the crossing is on the track which goes on from there.
    pub at: f64,
    pub angle: f64,
    /// Our direction against the gauge normal of the other rail. Above zero: into the other track.
    pub into: f64,
    /// The gauge normals against each other. Below zero: an acute frog.
    pub facing: f64,
    pub other_path: usize,
    pub other_side: f64,
    pub other_at: f64,
    /// Both paths run the same way.
    pub aligned: bool,
    /// The track it is on, if that is a neighbour.
    pub owner: Option<usize>,
}

impl Crossing {
    fn same_place(&self, path: usize, side: f64, at: f64) -> bool {
        self.path == path && self.side == side && (self.at - at).abs() < 0.05
    }
}

/// A rail of a path, looked at from a distance along it.
struct Run<'a> {
    track: usize,
    path: usize,
    side: f64,
    line: Gauge<'a>,
    from: f64,
}

/// The frog of a switch: where the inner rails of its paths cross.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frog {
    pub side: [f64; 2],
    pub at: [f64; 2],
    pub angle: f64,
}

impl World {
    /// The crossings of the rails of a track with others; with those of its neighbours near its ends, if asked for.
    pub fn crossings(&self, track: usize, with_joined: bool) -> &[Crossing] {
        if !self.rails[track].cut {
            return &[];
        }
        let own = self.memo[track].own.get_or_init(|| {
            let mut found = Vec::new();
            for other in self.near(track, RAILS_OUT) {
                if self.rails[other].cut {
                    self.meet_track(track, other, true, &mut found);
                }
            }
            found
        });
        if !with_joined {
            return own;
        }
        self.memo[track].joined.get_or_init(|| {
            let mut all = own.clone();
            self.add_neighbours(track, &mut all);
            all
        })
    }

    /// Those with the blades of the switches left out of the account; `whole`: also with tracks whose rails aren't cut.
    fn unbladed(&self, track: usize, whole: bool) -> Vec<Crossing> {
        let mut found = Vec::new();
        for other in self.near(track, RAILS_OUT) {
            let rail = &self.rails[other];
            if if whole { rail.visible } else { rail.cut } {
                self.meet_track(track, other, false, &mut found);
            }
        }
        found
    }

    fn meet_track(&self, track: usize, other: usize, blades: bool, found: &mut Vec<Crossing>) {
        for other_path in 0..self.rails[other].paths.len() {
            for other_side in SIDES {
                let from = if blades && self.rails[other].switch {
                    self.blade_length(other, other_path)
                } else {
                    0.0
                };
                let theirs = Run {
                    track: other,
                    path: other_path,
                    side: other_side,
                    line: self.line(other, other_path, other_side, blades),
                    from,
                };
                for path in 0..self.rails[track].paths.len() {
                    for side in SIDES {
                        let ours = Run {
                            track,
                            path,
                            side,
                            line: self.line(track, path, side, false),
                            from: 0.0,
                        };
                        self.meet_rails(&ours, &theirs, found);
                    }
                }
            }
        }
    }

    fn meet_rails(&self, ours: &Run<'_>, theirs: &Run<'_>, found: &mut Vec<Crossing>) {
        let (line, other) = (ours.line.line, theirs.line.line);
        if !overlap((line.low, line.high), (other.low, other.high)) {
            return;
        }
        for i in 1..line.points.len() {
            let a0 = plan(line.points[i - 1]);
            let a = plan(line.points[i]) - a0;
            let reach = 0.02 * a.length() + 1e-6;
            let piece = (a0.min(a0 + a) - reach, a0.max(a0 + a) + reach);
            if !overlap(piece, (other.low - 1.0, other.high + 1.0)) {
                continue;
            }
            for j in 1..other.points.len() {
                let b0 = plan(other.points[j - 1]);
                let b = plan(other.points[j]) - b0;
                let reach = 0.02 * b.length();
                if !overlap(piece, (b0.min(b0 + b) - reach, b0.max(b0 + b) + reach)) {
                    continue;
                }
                let Some((u, v)) = meet(a0, a, b0, b, 1e-12) else {
                    continue;
                };
                let near = -0.01..=1.01;
                if !near.contains(&u) || !near.contains(&v) {
                    continue;
                }
                let (s, t) = refined(
                    ours.line,
                    theirs.line,
                    ours.line.between(i, u),
                    theirs.line.between(j, v),
                );
                found.extend(self.crossing(ours, theirs, s, t, found));
            }
        }
    }

    /// The crossing at these distances, if there is a new one.
    fn crossing(
        &self,
        ours: &Run<'_>,
        theirs: &Run<'_>,
        s: f64,
        t: f64,
        found: &[Crossing],
    ) -> Option<Crossing> {
        let (length, their_length) = (ours.line.segment.length(), theirs.line.segment.length());
        let ((p, tp), (q, tq)) = (ours.line.at(s), theirs.line.at(t));
        if plan(p).distance(plan(q)) > 0.01
            || !(0.0..=length).contains(&s)
            || !(theirs.from..=their_length).contains(&t)
            || (p.y - q.y).abs() > 0.5
        {
            return None;
        }
        let at_end = |at: f64, length: f64| at < 0.5 || at > length - 0.5;
        if at_end(s, length) && at_end(t, their_length) && self.joined(ours.track, theirs.track) {
            return None;
        }
        let (tangent, other_tangent) = (unit(plan(tp)), unit(plan(tq)));
        let along = tangent.dot(other_tangent);
        let angle = along.abs().min(1.0).acos();
        if angle < 0.03
            || found
                .iter()
                .any(|crossing| crossing.same_place(ours.path, ours.side, s))
        {
            return None;
        }
        let normal = unit(plan(ours.line.normal(s, ours.side)));
        let other_normal = unit(plan(theirs.line.normal(t, theirs.side)));
        Some(Crossing {
            track: theirs.track,
            path: ours.path,
            side: ours.side,
            at: s,
            angle,
            into: tangent.dot(other_normal),
            facing: normal.dot(other_normal),
            other_path: theirs.path,
            other_side: theirs.side,
            other_at: t,
            aligned: along > 0.0,
            owner: None,
        })
    }

    /// The crossings of the neighbours within 10 m of the ends, on whose rails the check rails and wings reach this track.
    fn add_neighbours(&self, track: usize, all: &mut Vec<Crossing>) {
        const EXTENSION: f64 = 10.0;
        let own = all.len();
        let rail = &self.rails[track];
        for path in 0..rail.paths.len() {
            for end in 0..2 {
                let Some(neighbour) = self.neighbour(track, path, end) else {
                    continue;
                };
                let next = &self.rails[neighbour];
                if neighbour == track || !next.cut {
                    continue;
                }
                let joint = rail.paths[path].end(end);
                for (next_path, segment) in next.paths.iter().enumerate() {
                    let [to_start, to_end] = [0, 1].map(|end| segment.end(end).distance(joint));
                    if to_start.min(to_end) > 0.05 {
                        continue;
                    }
                    let at_start = to_start <= to_end;
                    let same = at_start == (end == 1);
                    for crossing in self.crossings(neighbour, false) {
                        if crossing.path != next_path || crossing.track == track {
                            continue;
                        }
                        let along = if at_start {
                            crossing.at
                        } else {
                            segment.length() - crossing.at
                        };
                        if along > EXTENSION {
                            continue;
                        }
                        let turn = if same { 1.0 } else { -1.0 };
                        let mapped = Crossing {
                            path,
                            at: if end == 1 {
                                rail.length(path) + along
                            } else {
                                -along
                            },
                            owner: Some(neighbour),
                            side: turn * crossing.side,
                            into: turn * crossing.into,
                            aligned: crossing.aligned == same,
                            ..*crossing
                        };
                        if !(all[..own].iter())
                            .any(|other| other.same_place(mapped.path, mapped.side, mapped.at))
                        {
                            all.push(mapped);
                        }
                    }
                }
            }
        }
    }

    /// How far the blades of a part of a double slip may reach: short of the check rails of the crossings of the diamond, and at the
    /// latest short of their throats.
    pub fn slip_reach(&self, track: usize) -> (f64, f64) {
        let mut reach = (1e9_f64, 1e9_f64);
        for crossing in self.unbladed(track, true) {
            if crossing.angle <= MIDDLE_ANGLE {
                let slope = crossing.angle.tan();
                reach.0 = (reach.0).min(crossing.at - 0.25 - 0.5 * super::checks::check_length(slope) - 0.3);
                reach.1 = reach.1.min(crossing.at - FLANGEWAY / slope - 0.6);
            }
        }
        reach
    }

    /// How far the blade of a switch may reach: short of the throat of a frog of another track on its rail.
    pub fn blade_reach(&self, track: usize, path: usize, side: f64) -> f64 {
        (self.unbladed(track, false).iter())
            .filter(|c| c.path == path && c.side == side && c.angle <= MIDDLE_ANGLE)
            .map(|c| c.at - FLANGEWAY / c.angle.tan() - 0.05)
            .fold(1e9, f64::min)
    }

    /// The frog of a switch, if its rails are cut and the inner ones cross behind the blades.
    pub fn frog(&self, track: usize) -> Option<Frog> {
        let rail = &self.rails[track];
        if !rail.switch || !rail.cut {
            return None;
        }
        let side = [rail.blade_side(0), -rail.blade_side(0)];
        let blades = [0, 1].map(|path| self.blade_length(track, path));
        let lines = [0, 1].map(|path| gauge_samples(&rail.paths[path], side[path] * 0.5 * rail.gauge));
        let at = meet_lines(&lines, blades)?;
        let across = [0, 1].map(|path| rail.paths[path].plan_frame(at[path]).1);
        let angle = across[0].dot(across[1]).abs().min(1.0).acos();
        let clear =
            |path: usize| at[path] - FLANGEWAY / angle.tan() > blades[path] && at[path] < rail.length(path);
        ((0.01..=0.5).contains(&angle) && clear(0) && clear(1)).then_some(Frog { side, at, angle })
    }
}

/// A rail in plan every 25 cm, with the distances.
fn gauge_samples(segment: &Segment, offset: f64) -> Vec<(DVec2, f64)> {
    let length = segment.length();
    let count = (length / 0.25).ceil().clamp(1.0, 1e5);
    (0..=count as usize)
        .map(|i| {
            let distance = length * i as f64 / count;
            let (point, across): (DVec3, DVec3) = segment.plan_frame(distance);
            (plan(point + across * offset), distance)
        })
        .collect()
}

fn meet_lines(lines: &[Vec<(DVec2, f64)>; 2], blades: [f64; 2]) -> Option<[f64; 2]> {
    for one in lines[0].windows(2).filter(|pair| pair[1].1 > blades[0]) {
        for other in lines[1].windows(2).filter(|pair| pair[1].1 > blades[1]) {
            let (a, b) = (one[1].0 - one[0].0, other[1].0 - other[0].0);
            if let Some((u, v)) = meet(one[0].0, a, other[0].0, b, 1e-12)
                && (0.0..=1.0).contains(&u)
                && (0.0..=1.0).contains(&v)
            {
                return Some([mix(one[0].1, one[1].1, u), mix(other[0].1, other[1].1, v)]);
            }
        }
    }
    None
}

/// The distances of a meeting on the curves, from those on the chords.
fn refined(ours: Gauge<'_>, theirs: Gauge<'_>, mut s: f64, mut t: f64) -> (f64, f64) {
    for _ in 0..6 {
        let ((p, tp), (q, tq)) = (ours.at(s), theirs.at(t));
        let (tp, tq) = (plan(tp), plan(tq));
        let d = tp.perp_dot(tq);
        if d.abs() < 1e-9 {
            break;
        }
        let offset = plan(q) - plan(p);
        let step = dvec2(offset.perp_dot(tq) / d, offset.perp_dot(tp) / d);
        s += step.x;
        t += step.y;
        if step.abs().max_element() < 1e-9 {
            break;
        }
    }
    (s, t)
}
