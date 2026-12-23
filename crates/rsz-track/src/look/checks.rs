// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCrossings.cpp
//! The check rails beside the rails opposite frogs and at obtuse crossings.

use rsz_core::glam::{DVec2, dvec2};

use super::crossings::{Crossing, SIDES};
use super::gauge::{Gauge, GaugePoints, meet, plan};
use super::knots::{self, Line};
use super::layout::{CheckRail, CheckSet, Sides};
use super::rules::MIDDLE_ANGLE;
use super::world::{World, by_rail_mut};

/// How long a check rail is, by the slope of the crossing.
pub(super) fn check_length(slope: f64) -> f64 {
    (0.5 / slope).clamp(3.6, 9.0)
}

/// How far the end of a rail at a knuckle leans, metres along for each metre out.
pub(super) fn knuckle_bend(into: f64) -> f64 {
    into.abs() / (1.0 + (1.0 - into * into).max(0.0).sqrt())
}

/// The far end of a check rail which starts right beside the end of a wing rail running along the same rail: the wing goes on in its
/// place.
pub(super) fn replaced_check(checks: &[CheckRail], wing_end: f64, direction: f64) -> Option<f64> {
    checks.iter().find_map(|check| {
        let (near, far) = if direction > 0.0 {
            (check.from, check.to)
        } else {
            (check.to, check.from)
        };
        let gap = (near - wing_end) * direction;
        (gap > -0.5 && gap < 1.0 && (far - wing_end) * direction > 0.5).then_some(far)
    })
}

/// `wing_ends`: where wings end along the rail, and which way they run.
pub(super) fn replaced_by_wing(check: &CheckRail, wing_ends: &[DVec2]) -> bool {
    (wing_ends.iter()).any(|wing| replaced_check(std::slice::from_ref(check), wing.x, wing.y).is_some())
}

/// A check rail as it should be, before it is cut to keep clear of other rails.
#[derive(Clone, Copy, Debug)]
struct Planned {
    from: f64,
    to: f64,
    flares: [bool; 2],
    shortest: f64,
    flare: f64,
    bends: [f64; 2],
    /// Opposite an acute crossing: it keeps clear of the rails of the crossing tracks.
    acute: bool,
}

impl Planned {
    fn acute(at: f64, toward: f64, slope: f64, flare: f64) -> Self {
        let half = 0.5 * check_length(slope);
        Self {
            from: at + toward * 0.25 - half,
            to: at + toward * 0.25 + half,
            flares: [true; 2],
            shortest: 1.5,
            flare,
            bends: [0.0; 2],
            acute: true,
        }
    }

    /// Beside the knuckle of an obtuse crossing.
    fn knuckle(at: f64, into: f64) -> Self {
        let bend = knuckle_bend(into);
        let inwards = into > 0.0;
        Self {
            from: if inwards { at } else { at - 1.2 },
            to: if inwards { at + 1.2 } else { at },
            flares: [!inwards, inwards],
            shortest: 0.5,
            flare: 0.02,
            bends: if inwards { [-bend, 0.0] } else { [0.0, bend] },
            acute: false,
        }
    }

    /// Cut where something is in the way.
    fn cut(&self, blocks: &[DVec2], result: &mut Vec<CheckRail>) {
        let mut add = |from: f64, to: f64| {
            let whole = [from <= self.from, to >= self.to];
            let end = |end: usize| {
                let flare = if !whole[end] || self.flares[end] {
                    self.flare
                } else {
                    0.0
                };
                (flare, if whole[end] { self.bends[end] } else { 0.0 })
            };
            let ends = [end(0), end(1)];
            result.push(CheckRail {
                from,
                to,
                flares: ends.map(|end| end.0),
                bends: ends.map(|end| end.1),
            });
        };
        let mut from = self.from;
        for block in blocks {
            if block.y <= from || block.x >= self.to {
                continue;
            }
            if block.x - from >= self.shortest {
                add(from, block.x);
            }
            from = from.max(block.y);
        }
        if self.to - from >= self.shortest {
            add(from, self.to);
        }
    }
}

/// Those less than 2 m apart made one.
fn merge(checks: &mut Vec<Planned>) {
    checks.sort_by(|a, b| a.from.total_cmp(&b.from));
    checks.dedup_by(|next, last| {
        if next.from >= last.to + 2.0 {
            return false;
        }
        if next.to > last.to {
            last.to = next.to;
            last.flares[1] = next.flares[1];
            last.bends[1] = next.bends[1];
        }
        last.shortest = last.shortest.min(next.shortest);
        last.flare = last.flare.max(next.flare);
        last.acute |= next.acute;
        true
    });
}

/// Whether a line lies in the way within a clearance inwards of a point.
fn blocked_by(others: &[GaugePoints], point: DVec2, inward: DVec2, clearance: f64) -> bool {
    others.iter().any(|other| {
        other.points.windows(2).any(|pair| {
            let a = plan(pair[0]);
            meet(point, inward, a, plan(pair[1]) - a, 1e-9)
                .is_some_and(|(t, u)| u > -1e-6 && u < 1.0 + 1e-6 && t > -0.05 && t < clearance)
        })
    })
}

impl World {
    /// The check rails of a track at its crossings.
    pub fn checks(&self, track: usize) -> &CheckSet {
        self.memo[track]
            .checks
            .get_or_init(|| self.check_rails(track, self.crossings(track, true)))
    }

    fn planned_checks(&self, track: usize, crossings: &[Crossing]) -> Sides<Vec<Planned>> {
        let mut plans: Sides<Vec<Planned>> = Sides::default();
        for crossing in crossings {
            if crossing.angle > MIDDLE_ANGLE {
                continue;
            }
            if crossing.facing < 0.0 {
                let toward = if crossing.into > 0.0 { 1.0 } else { -1.0 };
                by_rail_mut(&mut plans, crossing.path, -crossing.side).push(Planned::acute(
                    crossing.at,
                    toward,
                    crossing.angle.tan(),
                    0.02,
                ));
            } else {
                by_rail_mut(&mut plans, crossing.path, crossing.side)
                    .push(Planned::knuckle(crossing.at, crossing.into));
            }
        }
        // a movable nose leaves no gap for the wheels
        if let Some(frog) = self.frog(track).filter(|_| !self.rails[track].movable_nose) {
            for path in 0..2 {
                by_rail_mut(&mut plans, path, -frog.side[path]).push(Planned::acute(
                    frog.at[path],
                    -1.0,
                    frog.angle.tan(),
                    0.04,
                ));
            }
        }
        plans
    }

    fn check_rails(&self, track: usize, crossings: &[Crossing]) -> CheckSet {
        let mut result = CheckSet::default();
        let mut plans = self.planned_checks(track, crossings);
        let head = self.shape(track).size.head;
        let clearance = 0.046 + 0.04 * head / 0.0735 + head;
        let mut crossers: Vec<usize> = Vec::new();
        for crossing in crossings {
            if crossing.track != track && !crossers.contains(&crossing.track) {
                crossers.push(crossing.track);
            }
        }
        let crossing: Vec<GaugePoints> = crossers
            .iter()
            .flat_map(|other| self.both_rails(*other, None))
            .collect();
        for path in 0..self.rails[track].paths.len() {
            for side in SIDES {
                let checks = by_rail_mut(&mut plans, path, side);
                if checks.is_empty() {
                    continue;
                }
                merge(checks);
                let blocks = self.check_blocks(track, path, side, checks, clearance, &crossing);
                let result = by_rail_mut(&mut result, path, side);
                for check in checks {
                    check.cut(&blocks, result);
                }
            }
        }
        result
    }

    /// The gauge lines of the rails of a track, or of one of its paths.
    fn both_rails(&self, track: usize, path: Option<usize>) -> Vec<GaugePoints> {
        let rail = &self.rails[track];
        (rail.paths.iter().enumerate())
            .filter(|(index, _)| path.is_none_or(|path| path == *index))
            .flat_map(|(_, segment)| {
                SIDES.map(|side| GaugePoints::new(segment, side * 0.5 * rail.gauge, 0.0))
            })
            .collect()
    }

    /// Where there can be no check rail: at the blades and the rails of the other path of a switch, here and in a switch at an end, and
    /// where the rails of crossing tracks are, for those opposite acute crossings.
    fn check_blocks(
        &self,
        track: usize,
        path: usize,
        side: f64,
        checks: &[Planned],
        clearance: f64,
        crossing: &[GaugePoints],
    ) -> Line {
        let rail = &self.rails[track];
        let segment = &rail.paths[path];
        let length = segment.length();
        let ends = [0, 1].map(|end| plan(segment.end(end)));
        let mut blocks = Line::new();
        let mut others = Vec::new();
        if rail.switch {
            let heel = [0, 1].map(|path| {
                let blade = self.blade(track, path);
                if blade.valid { blade.heel } else { 0.0 }
            });
            blocks.push(dvec2(-1e9, heel[0].max(heel[1]) + 0.3));
            others.extend(self.both_rails(track, Some(1 - path)));
        }
        for neighbour in rail.links[0].iter().flatten().map(|(other, _)| *other) {
            let other = &self.rails[neighbour];
            if neighbour == track || !other.switch {
                continue;
            }
            let tip = plan(other.paths[0].end(0));
            if ends[0].distance(tip) < 0.1 {
                blocks.push(dvec2(-1e9, 0.3));
                continue;
            }
            if ends[1].distance(tip) < 0.1 {
                blocks.push(dvec2(length - 0.3, 1e9));
                continue;
            }
            for (index, theirs) in other.paths.iter().enumerate() {
                let touches = |point: DVec2| (0..2).any(|end| point.distance(plan(theirs.end(end))) < 0.1);
                if !touches(ends[0]) && !touches(ends[1]) {
                    others.extend(self.both_rails(neighbour, Some(index)));
                }
            }
        }
        if !others.is_empty() || !crossing.is_empty() {
            let ours = self.line(track, path, side, false);
            for check in checks {
                block(ours, side, check, [&others, crossing], clearance, &mut blocks);
            }
        }
        knots::sort(&mut blocks);
        blocks
    }
}

/// The places along a check rail, every 10 cm, where a rail comes nearer than the clearance.
fn block(
    ours: Gauge<'_>,
    side: f64,
    check: &Planned,
    [others, crossing]: [&[GaugePoints]; 2],
    clearance: f64,
    blocks: &mut Line,
) {
    let mut s = check.from;
    while s <= check.to {
        let point = plan(ours.at(s).0);
        let inward = plan(ours.normal(s, side));
        if blocked_by(others, point, inward, clearance)
            || (check.acute && blocked_by(crossing, point, inward, clearance))
        {
            blocks.push(dvec2(s - 0.3, s + 0.3));
        }
        s += 0.1;
    }
}
