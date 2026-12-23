// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailPlan.cpp
//! Designs the cuts of the rails at crossings: frogs with wing rails, noses which move, obtuse crossings, corners with guard rails.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::carve;
use super::checks::{knuckle_bend, replaced_by_wing, replaced_check};
use super::crossings::Crossing;
use super::gauge::{GaugePoints, plan, unit};
use super::knots::{self, Line, mix};
use super::layout::{CheckRail, Cut, Design, End, Fill, Guard, Layout, Tread};
use super::rules::{
    CASTING_REACH, CHECK_FLANGEWAY, FLANGEWAY, GUARD_REACH, MIDDLE_ANGLE, NOSE_TIP, ROLLED_BAND,
    SPACER_LENGTH, SPACER_PITCH, SQUARE_SLOPE, TREAD_FADE, WIDE_ANGLE,
};
use super::shape::RailSize;
use super::world::{World, by_rail, by_rail_mut};

/// How far a wing rail reaches past the crossing point.
fn wing_reach(slope: f64) -> f64 {
    0.15 / slope + 0.3
}

/// How far from its tip a movable nose bends.
fn nose_length(slope: f64) -> f64 {
    0.4 / slope
}

impl World {
    /// The layout of a track before its rails are carved.
    pub fn design(&self, track: usize) -> &Design {
        self.memo[track].design.get_or_init(|| {
            let layout = Planner::new(self, track).lay_out();
            let rails = carve::rails(self, track, &layout);
            Design { layout, rails }
        })
    }

    /// The layout of a track, its rails carved.
    pub fn plan(&self, track: usize) -> &Layout {
        self.memo[track].plan.get_or_init(|| carve::carved(self, track))
    }

    /// A wing rail ending right beside a check rail of the rail it runs along goes on in its place: how far.
    fn wing_extension(
        &self,
        track: usize,
        checks: &super::layout::CheckSet,
        crossing: &Crossing,
        toward: f64,
        slope: f64,
    ) -> Option<f64> {
        let partner = crossing.track;
        let direction = if crossing.aligned { -toward } else { toward };
        let theirs = if partner == track {
            checks
        } else {
            self.checks(partner)
        };
        let wing_end = crossing.other_at + direction * wing_reach(slope);
        let far = replaced_check(
            by_rail(theirs, crossing.other_path, crossing.other_side),
            wing_end,
            direction,
        )?;
        let rail = &self.rails[partner];
        let segment = &rail.paths[crossing.other_path];
        let line = GaugePoints::new(segment, crossing.other_side * (0.5 * rail.gauge - FLANGEWAY), 0.0);
        let ours = self.line(track, crossing.path, crossing.side, false);
        let target = line.of(segment).at(far).0;
        let mut s = crossing.at - toward * (wing_reach(slope) + (far - wing_end).abs());
        ours.lateral(crossing.side, target, &mut s);
        Some(s)
    }

    /// A wing rail bent out along the flangeway of the other rail of its frog, from where that closes in on ours.
    fn wing(&self, track: usize, crossing: &Crossing, throat: f64, wing_end: f64) -> Line {
        let ours = self.line(track, crossing.path, crossing.side, false);
        let theirs = self.line(crossing.track, crossing.other_path, crossing.other_side, false);
        let direction = if wing_end > throat { 1.0 } else { -1.0 };
        let start = throat - direction * 2.0;
        let count = ((wing_end - start).abs() / 0.05).ceil().clamp(2.0, 2000.0) as usize;
        let mut distance = theirs.nearest(ours.at(start).0);
        let mut wing = Line::with_capacity(count + 1);
        for i in 0..=count {
            let at = mix(start, wing_end, i as f64 / count as f64);
            let point = ours.at(at).0;
            let outwards = -unit(plan(ours.normal(at, crossing.side)));
            let mut offset = 0.0;
            for _ in 0..3 {
                let shifted = DVec3::new(
                    point.x + outwards.x * offset,
                    point.y,
                    point.z + outwards.y * offset,
                );
                let across = theirs.lateral(crossing.other_side, shifted, &mut distance);
                let facing = outwards.dot(-unit(plan(theirs.normal(distance, crossing.other_side))));
                if facing.abs() < 0.1 {
                    break;
                }
                offset += (-FLANGEWAY - across) / facing;
            }
            wing.push(dvec2(at, offset));
        }
        // from where the flangeway of the other rail reaches the gauge line of ours
        let mut first = 0;
        while first + 1 < wing.len() && wing[first + 1].y <= 0.0 {
            first += 1;
        }
        let mut result = Line::new();
        if wing[first].y <= 0.0 && first + 1 < wing.len() {
            let (a, b) = (wing[first], wing[first + 1]);
            result.push(dvec2(mix(a.x, b.x, a.y / (a.y - b.y).min(-1e-12)), 0.0));
            first += 1;
        } else {
            result.push(dvec2(start, 0.0));
        }
        result.extend(wing[first..].iter().map(|knot| dvec2(knot.x, knot.y.max(0.0))));
        knots::sort(&mut result);
        knots::simplified(&result, 0.0001)
    }
}

/// Where a guard rail gives way to the running rail and the flangeway of the other track.
fn wide_cut(crossing: &Crossing, head: f64, guard: [f64; 2]) -> Cut {
    let (at, into, facing) = (crossing.at, crossing.into, crossing.facing);
    let (from, to) = (-head, FLANGEWAY);
    let across = guard.map(|x| x * facing);
    let low = (from + across[0].min(across[1]) - 0.005) / into;
    let high = (to + across[0].max(across[1]) + 0.005) / into;
    let edges = if into > 0.0 {
        [from - 0.005, to + 0.005]
    } else {
        [to + 0.005, from - 0.005]
    };
    let mut cut = Cut {
        at,
        end: at + low.min(high),
        start: at + low.max(high),
        ..Cut::default()
    };
    cut.ending.miter = dvec2(at + edges[0] / into, facing / into);
    cut.starting.miter = dvec2(at + edges[1] / into, facing / into);
    cut
}

/// The corner two rails meet at, mitred from the gauge corner to the outer one.
fn corner_cut(crossing: &Crossing, face: f64, toward: f64, head: f64, other: f64) -> Cut {
    let miter = |edge: f64, flange: f64| {
        let slope = flange * other / (toward * head);
        dvec2(
            crossing.at + (edge - face * slope) / crossing.into,
            (slope + crossing.facing) / crossing.into,
        )
    };
    let (rail, guard) = (miter(0.0, 1.0), miter(FLANGEWAY, -1.0));
    let (ending, starting) = if crossing.into > 0.0 {
        (rail, guard)
    } else {
        (guard, rail)
    };
    let mut cut = Cut {
        at: crossing.at,
        end: ending.x + ending.y * face,
        start: starting.x + starting.y * face,
        ..Cut::default()
    };
    (cut.ending.miter, cut.ending.bend) = (ending, ending.y);
    (cut.starting.miter, cut.starting.bend) = (starting, starting.y);
    cut
}

/// Blocks at even steps between two rails, and the castings of the crossings.
fn spacers(whole: Fill, castings: &[DVec2]) -> Vec<Fill> {
    let mut pieces = Line::new();
    for casting in castings {
        match pieces.last_mut() {
            Some(last) if casting.x <= last.y => last.y = last.y.max(casting.y),
            _ => pieces.push(*casting),
        }
    }
    let mut blocks = Line::new();
    let mut place = |start: f64, end: f64, step: f64| {
        let count = ((end - start - 0.5 * SPACER_LENGTH) / SPACER_PITCH).floor() as i32;
        for i in 1..=count.min(1000) {
            let at = if step > 0.0 { start } else { end } + step * f64::from(i) * SPACER_PITCH;
            blocks.push(dvec2(at - 0.5 * SPACER_LENGTH, at + 0.5 * SPACER_LENGTH));
        }
    };
    let (first, last) = (whole.from + SPACER_LENGTH, whole.to - SPACER_LENGTH);
    match (pieces.first(), pieces.last()) {
        (Some(start), Some(end)) => {
            place(first, start.x, -1.0);
            for pair in pieces.windows(2) {
                let middle = 0.5 * (pair[0].y + pair[1].x);
                place(pair[0].y, middle, 1.0);
                place(middle, pair[1].x, -1.0);
            }
            place(end.y, last, 1.0);
        }
        _ => place(first - SPACER_PITCH, last, 1.0),
    }
    pieces.extend(blocks);
    (pieces.into_iter())
        .map(|piece| Fill {
            from: piece.x.max(whole.from),
            to: piece.y.min(whole.to),
            ..whole
        })
        .filter(|fill| fill.to - fill.from > 0.01)
        .collect()
}

struct Planner<'a> {
    world: &'a World,
    track: usize,
    size: RailSize,
    /// How far out the gauge face of a guard rail lies.
    guard_offset: f64,
    layout: Layout,
    corners: Vec<Crossing>,
}

impl<'a> Planner<'a> {
    fn new(world: &'a World, track: usize) -> Self {
        let size = world.shape(track).size;
        Self {
            world,
            track,
            size,
            guard_offset: -(FLANGEWAY + size.head),
            layout: Layout::default(),
            corners: Vec::new(),
        }
    }

    fn lay_out(mut self) -> Layout {
        let (world, track) = (self.world, self.track);
        let rail = &world.rails[track];
        if rail.cut {
            self.layout.checks = world.checks(track).clone();
            for crossing in world.crossings(track, true) {
                self.add(crossing);
            }
            self.join_guards();
            self.frame_middle();
            if rail.switch {
                for path in 0..2 {
                    let side = -rail.blade_side(path);
                    let span = dvec2(0.0, world.blade_length(track, 1 - path));
                    self.tread(path, side, span, (track, 1 - path), Some(side), 0);
                }
                self.switch_frog();
            }
        }
        for path in 0..2 {
            for side in [-1.0, 1.0] {
                let mut fills = Vec::new();
                for guard in by_rail(&self.layout.guards, path, side) {
                    let whole = Fill {
                        from: guard.from,
                        to: guard.to,
                        inner: self.size.web - (FLANGEWAY + self.size.head),
                        outer: self.size.web,
                        lift: if guard.through { 0.0 } else { -0.001 },
                    };
                    fills.extend(spacers(whole, &guard.castings));
                }
                let wings = by_rail(&self.layout.wing_ends, path, side);
                let alone = |check: &&CheckRail| !replaced_by_wing(check, wings);
                for check in by_rail(&self.layout.checks, path, side).iter().filter(alone) {
                    let whole = Fill {
                        from: check.from + check.flare(),
                        to: check.to - check.flare(),
                        inner: -CHECK_FLANGEWAY,
                        outer: self.size.web,
                        lift: 0.0,
                    };
                    fills.extend(spacers(whole, &[]));
                }
                *by_rail_mut(&mut self.layout.fills, path, side) = fills;
            }
        }
        self.layout
    }

    fn cuts(&mut self, crossing: &Crossing) -> &mut Vec<Cut> {
        by_rail_mut(&mut self.layout.plans, crossing.path, crossing.side)
    }

    fn add(&mut self, crossing: &Crossing) {
        let other = self.world.shape(crossing.track).size;
        if crossing.angle > WIDE_ANGLE {
            self.cross_wide(crossing, &other);
            return;
        }
        if crossing.angle > MIDDLE_ANGLE {
            self.corners.push(*crossing);
        }
        if crossing.facing < 0.0 {
            self.acute(crossing, if crossing.into > 0.0 { 1.0 } else { -1.0 });
            return;
        }
        let point = self
            .world
            .line(self.track, crossing.path, crossing.side, false)
            .at(crossing.at)
            .0;
        self.obtuse(crossing, plan(point));
        let reach = (ROLLED_BAND + self.size.head + TREAD_FADE) / crossing.angle.tan().max(0.01) + 0.2;
        self.tread(
            crossing.path,
            crossing.side,
            dvec2(crossing.at - reach, crossing.at + reach),
            (crossing.track, crossing.other_path),
            Some(crossing.other_side),
            0,
        );
    }

    /// The rail ends mitred where it meets the other one, the knuckle, and starts again where its point keeps out of the flangeway.
    fn obtuse(&mut self, crossing: &Crossing, mark: DVec2) {
        let bend = knuckle_bend(crossing.into);
        let mut cut = Cut {
            at: crossing.at,
            end: crossing.at,
            start: crossing.at,
            carved: true,
            obtuse: true,
            mark,
            ..Cut::default()
        };
        if crossing.into > 0.0 {
            (cut.ending.bend, cut.ending.kind) = (-bend, End::Mitre);
            cut.starting.kind = End::Blunt;
        } else {
            cut.ending.kind = End::Blunt;
            (cut.starting.bend, cut.starting.kind) = (bend, End::Mitre);
        }
        self.cuts(crossing).push(cut);
    }

    /// The wing rail bent out along the flangeway ends in a point; the leg of the nose begins blunt past where the rails cross.
    fn acute(&mut self, crossing: &Crossing, toward: f64) {
        let slope = crossing.angle.tan();
        let wing_end = crossing.at - toward * wing_reach(slope);
        by_rail_mut(&mut self.layout.wing_ends, crossing.path, crossing.side).push(dvec2(wing_end, -toward));
        let world = self.world;
        let end = world
            .wing_extension(self.track, &self.layout.checks, crossing, toward, slope)
            .unwrap_or(wing_end);
        let throat = crossing.at + toward * FLANGEWAY / slope;
        let wing = world.wing(self.track, crossing, throat, end);
        let mut cut = Cut {
            at: crossing.at,
            end: crossing.at,
            start: crossing.at,
            carved: true,
            ..Cut::default()
        };
        let (wing_part, nose) = if toward < 0.0 {
            cut.end = end;
            (&mut cut.ending, &mut cut.starting)
        } else {
            cut.start = end;
            (&mut cut.starting, &mut cut.ending)
        };
        nose.kind = End::Blunt;
        wing_part.rolled = rolled(&wing);
        wing_part.offsets = wing;
        wing_part.kind = End::Point;
        wing_part.anchor = throat;
        wing_part.runon = 1.0;
        self.cuts(crossing).push(cut);
        // the nose isn't carved yet: it ends near where its legs get as wide as its tip
        let half = slope / (1.0 + (1.0 + slope * slope).sqrt());
        let nose = crossing.at - toward * (0.5 * NOSE_TIP / half - 0.1);
        let shared = crossing.at - toward * (ROLLED_BAND + self.size.head + TREAD_FADE) / slope;
        self.tread(
            crossing.path,
            crossing.side,
            dvec2(nose.min(shared), nose.max(shared)),
            (crossing.track, crossing.other_path),
            Some(crossing.other_side),
            if toward > 0.0 { 1 } else { -1 },
        );
    }

    fn cross_wide(&mut self, crossing: &Crossing, other: &RailSize) {
        let head = self.size.head;
        self.cuts(crossing)
            .push(corner_cut(crossing, 0.0, -1.0, head, other.head));
        let theirs = self.polish(crossing.track, crossing.other_path);
        if theirs > self.polish(self.track, crossing.path) + 0.01 {
            let tread = wide_tread(crossing, theirs, 0.0, head);
            by_rail_mut(&mut self.layout.treads, crossing.path, crossing.side).push(tread);
        }
        let reach = (FLANGEWAY + head + GUARD_REACH) / crossing.into.abs();
        let casting = (FLANGEWAY + other.head + CASTING_REACH) / crossing.into.abs();
        let mut tread = wide_tread(crossing, theirs, self.guard_offset, head);
        tread.fade = 0.001;
        self.merge_guard(
            crossing,
            Guard {
                from: crossing.at - reach,
                to: crossing.at + reach,
                cuts: vec![corner_cut(crossing, -FLANGEWAY, 1.0, head, other.head)],
                flares: [true; 2],
                miters: [DVec2::ZERO; 2],
                through: self.track < crossing.track,
                treads: vec![tread],
                castings: vec![dvec2(crossing.at - casting, crossing.at + casting)],
            },
        );
    }

    fn merge_guard(&mut self, crossing: &Crossing, guard: Guard) {
        let guards = by_rail_mut(&mut self.layout.guards, crossing.path, crossing.side);
        for span in guards.iter_mut() {
            if guard.from < span.to + 2.0 && guard.to > span.from - 2.0 {
                span.from = span.from.min(guard.from);
                span.to = span.to.max(guard.to);
                span.cuts.extend(guard.cuts);
                span.through &= guard.through;
                span.treads.extend(guard.treads);
                span.castings.extend(guard.castings);
                knots::sort(&mut span.castings);
                return;
            }
        }
        guards.push(guard);
    }

    /// The guard rails stretched over those on the other side of the track.
    fn join_guards(&mut self) {
        for guards in &mut self.layout.guards {
            let spans = [0, 1].map(|side: usize| {
                guards[side]
                    .iter()
                    .map(|guard| dvec2(guard.from, guard.to))
                    .collect::<Line>()
            });
            for (side, own) in guards.iter_mut().enumerate() {
                for guard in own {
                    for opposite in &spans[1 - side] {
                        if opposite.x < guard.to && opposite.y > guard.from {
                            guard.from = guard.from.min(opposite.x);
                            guard.to = guard.to.max(opposite.y);
                        }
                    }
                }
            }
        }
    }

    /// Guard rails along the sides of the square between tracks crossing at a middle angle.
    fn frame_middle(&mut self) {
        self.corners.sort_by(|a, b| a.at.total_cmp(&b.at));
        for (i, start) in self
            .corners
            .iter()
            .enumerate()
            .filter(|(_, corner)| corner.into > 0.0)
        {
            let end = (self.corners[i + 1..].iter()).find(|other| framed(start, other, start.side));
            if let Some(end) = end.filter(|end| end.into < 0.0) {
                let guard = self.frame_guard(start, end);
                if guard.to - guard.from > 0.1 {
                    by_rail_mut(&mut self.layout.guards, start.path, start.side).push(guard);
                }
            }
        }
    }

    fn frame_guard(&self, start: &Crossing, end: &Crossing) -> Guard {
        let head = self.size.head;
        let offsets = [self.guard_offset, self.guard_offset + head];
        let ends = [start, end];
        let glued =
            ends.map(|c| c.at + (FLANGEWAY + (offsets[0] * c.facing).max(offsets[1] * c.facing)) / c.into);
        let miters = ends.map(|c| dvec2(c.at + FLANGEWAY / c.into, c.facing / c.into));
        let mut guard = Guard {
            from: glued[0],
            to: glued[1],
            cuts: Vec::new(),
            flares: [false; 2],
            miters,
            through: true,
            treads: Vec::new(),
            castings: Line::new(),
        };
        for (forward, corner) in [(false, start), (true, end)] {
            if corner.facing < 0.0 {
                continue;
            }
            let near = if forward { guard.to } else { guard.from };
            let mut reach = near;
            for opposite in self
                .corners
                .iter()
                .filter(|other| framed(start, other, -start.side))
            {
                let margin = (FLANGEWAY + head + 0.3) / opposite.into.abs();
                reach = if forward {
                    reach.max(opposite.at + margin)
                } else {
                    reach.min(opposite.at - margin)
                };
            }
            if reach == near {
                continue;
            }
            let mut cut = wide_cut(corner, self.world.shape(corner.track).size.head, offsets);
            let end = usize::from(forward);
            if forward {
                (cut.end, cut.ending.miter) = (guard.to, guard.miters[end]);
                guard.to = reach;
            } else {
                (cut.start, cut.starting.miter) = (guard.from, guard.miters[end]);
                guard.from = reach;
            }
            guard.miters[end] = DVec2::ZERO;
            guard.flares[end] = true;
            guard.cuts.push(cut);
        }
        guard
    }

    fn switch_frog(&mut self) {
        let (world, track) = (self.world, self.track);
        let Some(frog) = world.frog(track) else { return };
        let frames = [0, 1].map(|path| {
            let line = world.line(track, path, frog.side[path], false);
            let normal = unit(plan(line.normal(frog.at[path], frog.side[path])));
            (unit(plan(line.at(frog.at[path]).1)), normal)
        });
        for path in 0..2 {
            let crossing = Crossing {
                track,
                path,
                side: frog.side[path],
                at: frog.at[path],
                angle: frog.angle,
                into: frames[path].0.dot(frames[1 - path].1),
                facing: frames[0].1.dot(frames[1].1),
                other_path: 1 - path,
                other_side: frog.side[1 - path],
                other_at: frog.at[1 - path],
                aligned: true,
                owner: None,
            };
            if world.rails[track].movable_nose {
                self.movable(&crossing);
            } else {
                self.acute(&crossing, -1.0);
            }
        }
    }

    /// The nose reaches back to the throat and lies against the wing rail of the path which is set, its leg of the other one pushed over
    /// the flangeway, bending back to its place towards the heel.
    fn movable(&mut self, crossing: &Crossing) {
        let slope = crossing.angle.tan();
        let throat = crossing.at - FLANGEWAY / slope;
        let length = nose_length(slope);
        let flare = (crossing.at + wing_reach(slope)).max(throat + length + 0.5);
        let wing = self.world.wing(self.track, crossing, throat, flare);
        let pushed: Line = (0..=(length / 0.1).ceil() as i32)
            .map(|i| {
                let t = (0.1 * f64::from(i) / length).min(1.0);
                dvec2(throat + t * length, -FLANGEWAY * (1.0 - t * t * (3.0 - 2.0 * t)))
            })
            .collect();
        by_rail_mut(&mut self.layout.wing_ends, crossing.path, crossing.side).push(dvec2(flare, 1.0));
        let mut cut = Cut {
            at: crossing.at,
            end: flare,
            start: throat,
            carved: true,
            throwable: true,
            ..Cut::default()
        };
        cut.ending.rolled = rolled(&wing);
        cut.ending.offsets = wing;
        (cut.ending.kind, cut.ending.anchor) = (End::Point, throat);
        cut.starting.kind = End::Sharp;
        if crossing.path == 1 {
            // carved as they lie with the first path set, whichever is
            cut.starting.carve.clone_from(&pushed);
        }
        cut.starting.pushed = pushed;
        self.cuts(crossing).push(cut);
    }

    fn polish(&self, track: usize, path: usize) -> f64 {
        f64::from(self.world.rails[track].wear[path].polish)
    }

    /// The polish of the wheels of another rail on one of ours, if it is the brighter one.
    fn tread(
        &mut self,
        path: usize,
        side: f64,
        span: DVec2,
        other: (usize, usize),
        other_side: Option<f64>,
        anchor: i8,
    ) {
        let polish = self.polish(other.0, other.1);
        if polish <= self.polish(self.track, path) + 0.01 || span.y <= span.x {
            return;
        }
        let mut tread = Tread {
            from: span.x,
            to: span.y,
            polish,
            anchor,
            edge: Line::new(),
            gauge: Line::new(),
            fade: TREAD_FADE,
        };
        if let Some(other_side) = other_side {
            self.tread_edge(path, side, other, other_side, &mut tread);
            let (mut from, mut to) = (f64::INFINITY, f64::NEG_INFINITY);
            for (edge, gauge) in tread.edge.iter().zip(&tread.gauge) {
                let (low, high) = (edge.y.min(gauge.y), edge.y.max(gauge.y));
                if low - TREAD_FADE < self.size.head && high + TREAD_FADE > 0.0 {
                    (from, to) = (from.min(edge.x), to.max(edge.x));
                }
            }
            tread.from = span.x.max(from - 0.1);
            tread.to = span.y.min(to + 0.1);
            if tread.to <= tread.from {
                return;
            }
        }
        by_rail_mut(&mut self.layout.treads, path, side).push(tread);
    }

    fn tread_edge(&self, path: usize, side: f64, other: (usize, usize), other_side: f64, tread: &mut Tread) {
        let ours = self.world.line(self.track, path, side, false);
        let theirs = self.world.line(other.0, other.1, other_side, false);
        let mut other_at = theirs.nearest(ours.at(tread.from).0);
        let count = ((tread.to - tread.from) / 0.1).ceil().clamp(1.0, 2000.0) as usize;
        for i in 0..=count {
            let distance = mix(tread.from, tread.to, i as f64 / count as f64);
            theirs.lateral(other_side, ours.at(distance).0, &mut other_at);
            let line = theirs.at(other_at).0;
            let normal = theirs.normal(other_at, other_side);
            for (knots, point) in [
                (&mut tread.gauge, line),
                (&mut tread.edge, line - normal * ROLLED_BAND),
            ] {
                let mut at = distance;
                let across = ours.lateral(side, point, &mut at);
                knots.push(dvec2(at, across));
            }
        }
        knots::sort(&mut tread.gauge);
        knots::sort(&mut tread.edge);
    }
}

fn rolled(wing: &[DVec2]) -> Line {
    wing.iter()
        .map(|knot| dvec2(knot.x, ROLLED_BAND - knot.y))
        .collect()
}

fn framed(corner: &Crossing, other: &Crossing, side: f64) -> bool {
    other.track == corner.track
        && other.path == corner.path
        && other.side == side
        && other.other_path == corner.other_path
}

/// The band of the wheels of a track crossing at a wide angle on a head lying at `base`.
fn wide_tread(crossing: &Crossing, polish: f64, base: f64, head: f64) -> Tread {
    let facing = if crossing.facing.abs() > 0.02 {
        crossing.facing
    } else {
        0.02_f64.copysign(crossing.facing)
    };
    let slope = crossing.into / facing;
    let mut tread = Tread {
        from: f64::INFINITY,
        to: f64::NEG_INFINITY,
        polish,
        anchor: 0,
        edge: Line::new(),
        gauge: Line::new(),
        fade: TREAD_FADE,
    };
    let square = slope.abs() > SQUARE_SLOPE;
    let (acrosses, edges, more) = if square {
        ([base + 0.5 * head; 2], [0.0, -ROLLED_BAND], 0.0)
    } else {
        ([base, base + head], [TREAD_FADE, -ROLLED_BAND - TREAD_FADE], 0.01)
    };
    for across in acrosses {
        for edge in edges {
            let distance = crossing.at + (edge + crossing.facing * across) / crossing.into;
            tread.from = tread.from.min(distance - more);
            tread.to = tread.to.max(distance + more);
        }
    }
    if !square {
        let line = |edge: f64| {
            [tread.from, tread.to]
                .map(|at| dvec2(at, ((at - crossing.at) * crossing.into - edge) / facing - base))
                .to_vec()
        };
        (tread.gauge, tread.edge) = (line(0.0), line(-ROLLED_BAND));
        tread.fade = TREAD_FADE * (1.0 + slope * slope).sqrt();
    }
    tread
}
