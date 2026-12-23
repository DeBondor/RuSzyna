// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailLayer.cpp, world/Track.cpp
//! Lays the rails of a track by their layout: the parts between the cuts, blades, noses, guard rails, check rails and the blocks between
//! them.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::carve::laid_from;
use super::checks::replaced_by_wing;
use super::crossings::SIDES;
use super::knots::{self, Line};
use super::layout::{Cut, CutPart, Guard, Layout, Tread, part_offsets, part_rises, sort_cuts};
use super::loft::{self, Span};
use super::rules::{
    BLEND, CHAIR_LEAD, FLANGEWAY, GUARD_BEVEL, GUARD_FLARE, GUARD_PLANING, SLIDE, WHEEL_PLAY,
};
use super::shape::{Fineness, Point, RailShape};
use super::wear::Wear;
use super::world::{World, by_rail};
use super::{Level, Mesh};

/// The gap between the ends of two rails at a joint, metres.
const JOINT: f64 = 0.007;
const FAR: f64 = 1e9;

/// Where along a rail the wheels roll on it, and how bright they keep it.
#[derive(Default)]
struct Rolling<'a> {
    /// The wheels of its own path roll on it.
    own: bool,
    rolled: &'a [DVec2],
    worn: &'a [DVec2],
    worn_by: f64,
    treads: Vec<&'a Tread>,
    /// How far out it is laid: the lines of the treads are from the gauge line, not from the gauge face.
    offsets: &'a [DVec2],
}

impl Rolling<'_> {
    /// The place on the picture: how bright a point is there.
    fn shade(&self, wear: Wear, distance: f64, x: f64, share: f64) -> f32 {
        let fades = |inside: f64, over: f64| (inside / over + 0.5).clamp(0.0, 1.0);
        let mut bright = 0.0;
        if self.own {
            let within = if self.rolled.is_empty() {
                1.0
            } else {
                fades(knots::sample(self.rolled, distance, 0.0) + WHEEL_PLAY - x, BLEND)
            };
            bright = f64::from(wear.polish) * within;
        }
        if !self.worn.is_empty() {
            let from = knots::sample(self.worn, distance, FAR) - WHEEL_PLAY;
            bright = bright.max(self.worn_by * fades(x - from, BLEND));
        }
        for tread in &self.treads {
            if distance < tread.from || distance > tread.to {
                continue;
            }
            let within = if tread.edge.is_empty() {
                1.0
            } else {
                let out = x + knots::sample(self.offsets, distance, 0.0);
                let (a, b) = (
                    knots::sample(&tread.edge, distance, 0.0),
                    knots::sample(&tread.gauge, distance, 0.0),
                );
                fades((out - a.min(b)).min(a.max(b) - out), tread.fade)
            };
            bright = bright.max(tread.polish * within);
        }
        let own = Wear {
            polish: bright.clamp(0.0, 1.0) as f32,
            ..wear
        };
        own.shade(share)
    }
}

/// The part of a path which is laid: all of it, or a stretch of a long track.
#[derive(Clone, Copy, Debug)]
pub(super) struct Stretch {
    pub from: f64,
    pub to: f64,
}

/// Lays the rails of one track.
pub(super) struct Layer<'a> {
    world: &'a World,
    track: usize,
    shape: &'a RailShape,
    level: Level,
    stretch: Stretch,
    origin: DVec3,
    pub mesh: Mesh,
}

/// A part of a rail or of a guard rail between two cuts.
struct Piece<'a> {
    from: f64,
    to: f64,
    offsets: &'a [DVec2],
    extents: &'a [DVec2],
    inner: &'a [DVec2],
    rises: &'a [DVec2],
    bends: [f64; 2],
    caps: [bool; 2],
}

impl<'a> Layer<'a> {
    pub fn new(world: &'a World, track: usize, level: Level, stretch: Stretch, origin: DVec3) -> Self {
        Self {
            world,
            track,
            shape: world.shape(track),
            level,
            stretch,
            origin,
            mesh: Mesh::default(),
        }
    }

    fn fineness(&self) -> Fineness {
        match self.level {
            Level::Near => Fineness::Fine,
            Level::Middle => Fineness::Medium,
            Level::Far => Fineness::Coarse,
        }
    }

    /// The rails which don't move.
    pub fn rails(&mut self) {
        let rail = &self.world.rails[self.track];
        let whole = Layout::default();
        let layout = if self.level == Level::Far || !rail.cut {
            &whole
        } else {
            self.world.plan(self.track)
        };
        for path in 0..rail.paths.len() {
            for side in SIDES {
                self.guards(layout, path, side);
                self.checks(layout, path, side);
                self.parts(layout, path, side, None);
                if self.level == Level::Near {
                    self.fills(layout, path, side);
                }
            }
        }
    }

    /// What moves with a switch: the blades and a movable nose. `opening`: how far each blade stands off its stock rail, 0 to 1;
    /// `nose`: how far the nose has gone over to the branch.
    pub fn moving(&mut self, opening: [f64; 2], nose: f64) {
        let rail = &self.world.rails[self.track];
        if !rail.switch {
            return;
        }
        for (path, opening) in opening.into_iter().enumerate() {
            self.blade(path, self.world.throw(self.track) * opening.clamp(0.0, 1.0));
        }
        if rail.movable_nose && rail.cut && self.level != Level::Far {
            let layout = self.world.plan(self.track);
            for path in 0..2 {
                let push = if path == 0 { nose } else { 1.0 - nose };
                for side in SIDES {
                    self.parts(layout, path, side, Some(push.clamp(0.0, 1.0)));
                }
            }
        }
    }

    fn piece(
        &mut self,
        path: usize,
        side: f64,
        piece: &Piece<'_>,
        profile: &[Point],
        wear: Wear,
        rolling: &Rolling<'_>,
    ) {
        let from = piece.from.max(self.stretch.from);
        let to = piece.to.min(self.stretch.to);
        // an end which is only that of the stretch goes on in the next one
        let ends = [from <= piece.from, to >= piece.to];
        // the state of the rail there, dulled as much as the caller has it
        let own = self.world.rails[self.track].wear[path];
        let dulled = if own.polish > 0.0 {
            wear.polish / own.polish
        } else {
            1.0
        };
        let shade = |distance: f64, x: f64, share: f64| {
            let mut here = self.world.wear(self.track, path, distance);
            here.polish *= dulled;
            rolling.shade(here, distance, x, share)
        };
        let mut stations: Vec<f64> = Vec::new();
        let rail = &self.world.rails[self.track];
        for (end, over) in [(0, rail.blend[0][0]), (1, rail.blend[0][1 + path])] {
            let next = rail.links[path][end]
                .map(|(other, link)| self.world.rails[other].wear[usize::from(link.path & 1)]);
            if next.is_some_and(|next| next != own) {
                let over = f64::from(over);
                stations.push(if end == 0 { over } else { rail.length(path) - over });
            }
        }
        for tread in &rolling.treads {
            stations.extend([tread.from - 0.01, tread.from, tread.to, tread.to + 0.01]);
            stations.extend(tread.edge.iter().map(|knot| knot.x));
        }
        stations.extend(rolling.rolled.iter().map(|knot| knot.x));
        let span = Span {
            offsets: piece.offsets,
            extents: piece.extents,
            inner: piece.inner,
            rises: piece.rises,
            bends: [0, 1].map(|end| if ends[end] { piece.bends[end] } else { 0.0 }),
            caps: [0, 1].map(|end| ends[end] && piece.caps[end]),
            walls: !piece.extents.is_empty() || !piece.inner.is_empty(),
            neck: self.shape.size.neck,
            crest: self.shape.size.crest,
            stations: &stations,
            tolerance: self.level.tolerance(),
            ..Span::plain(self.track, path, side, from, to, &shade)
        };
        loft::loft(self.world, &span, profile, self.origin, &mut self.mesh);
    }

    /// The parts of a rail between its cuts. With `push`, only the legs of a movable nose which move, pushed over by that much.
    fn parts(&mut self, layout: &Layout, path: usize, side: f64, push: Option<f64>) {
        let world = self.world;
        let rail = &world.rails[self.track];
        let (start, length) = (laid_from(world, self.track, path, side), rail.length(path));
        let cuts = by_rail(&layout.plans, path, side);
        let treads = by_rail(&layout.treads, path, side);
        let wear = rail.wear[path];
        // the stretch it is the stock rail of a blade along, and the blade it goes on from
        let is_blade = rail.switch && side == rail.blade_side(path);
        let stock = (rail.switch && !is_blade).then(|| {
            let tip = world.blade(self.track, 1 - path).tip;
            dvec2(
                (tip - CHAIR_LEAD).max(0.0),
                world.blade_length(self.track, 1 - path),
            )
        });
        let heel = if rail.switch && !is_blade { 0.0 } else { start };
        for i in 0..=cuts.len() {
            let before = i.checked_sub(1).and_then(|i| cuts.get(i));
            let after = cuts.get(i);
            let open = [0, 1].map(|end| rail.links[path][end].is_none());
            let a = before.map_or(start, |cut| cut.start.max(start));
            let b = after.map_or(length, |cut| cut.end.min(length));
            // the leg of a nose moves up to where it bends no more
            let moves = before.filter(|cut| cut.throwable && !cut.starting.pushed.is_empty());
            let settled = moves
                .and_then(|cut| cut.starting.pushed.last())
                .map(|knot| knot.x.min(b));
            let (from, to, pushed) = match (push, settled) {
                (Some(push), Some(settled)) => {
                    let line = moves.map(|cut| &cut.starting.pushed[..]).unwrap_or_default();
                    (
                        a,
                        settled,
                        line.iter().map(|knot| dvec2(knot.x, knot.y * push)).collect(),
                    )
                }
                (Some(_), None) => continue,
                (None, Some(settled)) => (settled, b, Line::new()),
                (None, None) => (a, b, Line::new()),
            };
            if to - from <= 0.01 {
                continue;
            }
            // where both cuts are carved, each has the lines of all of the part
            let own = after.filter(|after| !(after.carved && before.is_some_and(|cut| cut.carved)));
            let line = |of: fn(&CutPart) -> &Line, lower: bool| {
                let first = before.map_or(&[][..], |cut| of(&cut.starting));
                let second = own.map_or(&[][..], |cut| of(&cut.ending));
                knots::bound(first, second, lower)
            };
            let offsets = knots::sum(&part_offsets(before, after), &pushed);
            let (extents, inner) = (line(|p| &p.extents, true), line(|p| &p.inner, false));
            let (rolled, worn) = (line(|p| &p.rolled, true), line(|p| &p.worn, true));
            let rises = scaled(&part_rises(before, after, stock, heel), SLIDE);
            let cap = |cut: Option<&Cut>, end: usize, inside: bool| {
                if inside {
                    cut.is_none_or(|cut| {
                        if end == 0 {
                            cut.starting.cap
                        } else {
                            cut.ending.cap
                        }
                    })
                } else {
                    open[end]
                }
            };
            let rolling = Rolling {
                own: true,
                rolled: &rolled,
                worn: &worn,
                worn_by: before
                    .map_or(0.0, |cut| cut.starting.worn_by)
                    .max(own.map_or(0.0, |cut| cut.ending.worn_by)),
                treads: (treads.iter())
                    .filter(|tread| match tread.anchor {
                        0 => tread.to > from && tread.from < to,
                        1.. => b > tread.from + 0.01 && b < tread.to + 0.01,
                        _ => a > tread.from - 0.01 && a < tread.to - 0.01,
                    })
                    .collect(),
                offsets: &offsets,
            };
            let polished = !rolled.is_empty() || !worn.is_empty() || !rolling.treads.is_empty();
            let shape = self.shape;
            let profile = shape.outline(self.fineness(), polished);
            let mut piece = Piece {
                from,
                to,
                offsets: &offsets,
                extents: &extents,
                inner: &inner,
                rises: &rises,
                bends: [
                    before
                        .filter(|cut| cut.start > start)
                        .map_or(0.0, |cut| cut.starting.bend),
                    after
                        .filter(|cut| cut.end < length)
                        .map_or(0.0, |cut| cut.ending.bend),
                ],
                caps: [
                    from > start && settled.is_none_or(|_| push.is_some()) && cap(before, 0, true)
                        || from <= start && cap(None, 0, false),
                    if to < length {
                        settled.is_none_or(|settled| to > settled) && cap(after, 1, true)
                    } else {
                        cap(None, 1, false)
                    },
                ],
            };
            // whole between two joints, where nothing is cut
            for joint in self.joints(from, to) {
                let last = piece.to;
                (piece.to, piece.caps[1], piece.bends[1]) = (joint - 0.5 * JOINT, true, 0.0);
                self.piece(path, side, &piece, profile, wear, &rolling);
                (piece.from, piece.caps[0], piece.bends[0]) = (joint + 0.5 * JOINT, true, 0.0);
                (piece.to, piece.caps[1]) = (last, last < length || open[1]);
                piece.bends[1] = after
                    .filter(|cut| cut.end < length)
                    .map_or(0.0, |cut| cut.ending.bend);
            }
            self.piece(path, side, &piece, profile, wear, &rolling);
        }
    }

    /// The joints of a jointed track within a part, as far as they are drawn.
    fn joints(&self, from: f64, to: f64) -> Vec<f64> {
        if self.level != Level::Near {
            return Vec::new();
        }
        let (low, high) = (from.max(self.stretch.from - 1.0), to.min(self.stretch.to + 1.0));
        let mut joints = self.world.joints(self.track, low, high);
        joints.retain(|at| *at > from + 0.6 && *at < to - 0.6);
        joints
    }

    fn blade(&mut self, path: usize, thrown: f64) {
        let world = self.world;
        let rail = &world.rails[self.track];
        let blade = world.blade(self.track, path);
        let side = rail.blade_side(path);
        let length = rail.length(path);
        let offsets: Line = blade
            .bends
            .iter()
            .map(|bend| dvec2(bend.x, -thrown * bend.y))
            .collect();
        let rises = [dvec2(blade.tip, SLIDE)];
        let wear = rail.wear[path];
        let polish = f64::from(wear.polish);
        // no wheel rolls on the point: it takes over where it is as high as the stock rail
        let shade = |distance: f64, _: f64, share: f64| {
            let low = knots::sample(&blade.drops, distance, 0.0);
            let bright = polish * (1.0 - low / 0.006).clamp(0.12, 1.0);
            let own = Wear {
                polish: bright as f32,
                ..wear
            };
            own.shade(share)
        };
        let profile = self.shape.outline(self.fineness(), false);
        // in its own track, then on along the plain one behind it
        let next = world
            .runon(self.track, path)
            .filter(|_| blade.heel > length + 1e-3);
        let runs = [Some((self.track, path, 0.0, blade.tip, blade.heel.min(length)))]
            .into_iter()
            .chain([next.map(|next| (next, 0, length, length, blade.heel))]);
        for (track, path, shift, from, to) in runs.flatten() {
            let along = |line: &[DVec2]| -> Line { line.iter().map(|k| dvec2(k.x - shift, k.y)).collect() };
            let (offsets, extents, drops) = (along(&offsets), along(&blade.extents), along(&blade.drops));
            let shade = |distance: f64, x: f64, share: f64| shade(distance + shift, x, share);
            let span = Span {
                offsets: &offsets,
                extents: &extents,
                drops: &drops,
                rises: &rises,
                caps: [shift == 0.0, false],
                cap_shade: wear.shade(0.0),
                walls: true,
                neck: self.shape.size.neck,
                crest: self.shape.size.crest,
                tolerance: self.level.tolerance(),
                ..Span::plain(track, path, side, from - shift, to - shift, &shade)
            };
            loft::loft(world, &span, profile, self.origin, &mut self.mesh);
        }
    }

    fn checks(&mut self, layout: &Layout, path: usize, side: f64) {
        let length = self.world.rails[self.track].length(path);
        let wings = by_rail(&layout.wing_ends, path, side);
        let start = laid_from(self.world, self.track, path, side);
        for check in by_rail(&layout.checks, path, side) {
            if replaced_by_wing(check, wings) {
                continue;
            }
            let flare = check.flare();
            let offsets = [
                dvec2(check.from, -check.flares[0]),
                dvec2(check.from + flare, 0.0),
                dvec2(check.to - flare, 0.0),
                dvec2(check.to, -check.flares[1]),
            ];
            let piece = Piece {
                from: check.from.max(start).max(0.0),
                to: check.to.min(length),
                offsets: &offsets,
                extents: &[],
                inner: &[],
                rises: &[],
                bends: [
                    if check.from >= start { check.bends[0] } else { 0.0 },
                    if check.to <= length { check.bends[1] } else { 0.0 },
                ],
                caps: [check.from >= 0.0, check.to <= length],
            };
            if piece.to - piece.from > 0.01 {
                // the wheels rub along its face
                let wear = self.rubbed(path);
                let rolling = Rolling {
                    own: true,
                    ..Rolling::default()
                };
                let shape = self.shape;
                self.piece(path, side, &piece, shape.check(), wear, &rolling);
            }
        }
    }

    /// What only the backs of the wheels touch.
    fn rubbed(&self, path: usize) -> Wear {
        let wear = self.world.rails[self.track].wear[path];
        Wear {
            polish: 0.7 * wear.polish,
            ..wear
        }
    }

    fn guards(&mut self, layout: &Layout, path: usize, side: f64) {
        for guard in by_rail(&layout.guards, path, side) {
            self.guard(guard, path, side);
        }
    }

    /// A guard rail in its parts between the cuts, its flared ends cut back aslant.
    fn guard(&mut self, guard: &Guard, path: usize, side: f64) {
        let size = self.shape.size;
        let offset = -(FLANGEWAY + size.head);
        let top = FLANGEWAY + size.head + size.low - 0.002;
        let back = -size.low;
        let length = self.world.rails[self.track].length(path);
        let begin = laid_from(self.world, self.track, path, side).max(0.0);
        let offsets = [dvec2(guard.from, offset), dvec2(guard.to, offset)];
        let miter = |miter: DVec2, square: f64, latest: bool| {
            if miter.y == 0.0 {
                return square;
            }
            let ends = [size.low, top].map(|x| miter.x + miter.y * (x + offset));
            if latest {
                ends[0].max(ends[1])
            } else {
                ends[0].min(ends[1])
            }
        };
        let mut cuts = guard.cuts.clone();
        sort_cuts(&mut cuts);
        let mut start = (guard.from, guard.miters[0]);
        for i in 0..=cuts.len() {
            let end = (cuts.get(i)).map_or((guard.to, guard.miters[1]), |cut| (cut.end, cut.ending.miter));
            let bevels = [
                start.0 == guard.from && start.1.y == 0.0 && guard.flares[0] && guard.from >= begin,
                i == cuts.len() && end.1.y == 0.0 && guard.flares[1] && guard.to <= length,
            ];
            let from = if bevels[0] {
                guard.from + GUARD_BEVEL * back
            } else {
                miter(start.1, start.0, false).max(begin)
            };
            let to = if bevels[1] {
                guard.to - GUARD_BEVEL * back
            } else {
                miter(end.1, end.0, true)
                    .min(length)
                    .min(miter(guard.miters[1], guard.to, true))
            };
            if to - from > 0.01 {
                // the face planed off towards the flared ends, and the head cut along the mitres
                let mut uppers = vec![dvec2(0.0, top)];
                let mut lowers = Vec::new();
                let planing = GUARD_PLANING / GUARD_FLARE.min(0.25 * (guard.to - guard.from));
                if guard.flares[0] {
                    uppers.push(dvec2(planing, size.head - GUARD_PLANING - planing * guard.from));
                }
                if guard.flares[1] {
                    uppers.push(dvec2(-planing, size.head - GUARD_PLANING + planing * guard.to));
                }
                for (miter, ending) in [(start.1, false), (end.1, true)] {
                    if miter.y != 0.0 {
                        let line = dvec2(1.0 / miter.y, -miter.x / miter.y - offset);
                        if ending == (miter.y < 0.0) {
                            &mut uppers
                        } else {
                            &mut lowers
                        }
                        .push(line);
                    }
                }
                let piece = Piece {
                    from,
                    to,
                    offsets: &offsets,
                    extents: &envelope(&uppers, true, from, to),
                    inner: &envelope(&lowers, false, from, to),
                    rises: &[],
                    bends: [
                        if bevels[0] { GUARD_BEVEL } else { 0.0 },
                        if bevels[1] { -GUARD_BEVEL } else { 0.0 },
                    ],
                    caps: [true; 2],
                };
                let rolling = Rolling {
                    treads: guard.treads.iter().collect(),
                    ..Rolling::default()
                };
                let shape = self.shape;
                let profile = shape.outline(self.fineness(), self.level == Level::Near);
                self.piece(
                    path,
                    side,
                    &piece,
                    profile,
                    self.world.rails[self.track].wear[path],
                    &rolling,
                );
            }
            if let Some(cut) = cuts.get(i).filter(|cut| cut.start > start.0) {
                start = (cut.start, cut.starting.miter);
            }
        }
    }

    /// The blocks between the rails.
    fn fills(&mut self, layout: &Layout, path: usize, side: f64) {
        let world = self.world;
        let length = world.rails[self.track].length(path);
        let start = laid_from(world, self.track, path, side);
        let wear = world.rails[self.track].wear[path];
        let shade = |_: f64, _: f64, _: f64| wear.shade(0.0);
        for fill in by_rail(&layout.fills, path, side) {
            let (from, to) = (fill.from.max(start), fill.to.min(length));
            if to - from <= 0.01 || from < self.stretch.from || from >= self.stretch.to {
                continue;
            }
            let (middle, half) = (0.5 * (fill.inner + fill.outer), 0.5 * (fill.outer - fill.inner));
            let profile = self.shape.filler().map(|point| Point {
                x: middle + half * point.x,
                ..point
            });
            let span = Span {
                lift: fill.lift,
                caps: [true; 2],
                cap_shade: wear.shade(0.0),
                tolerance: self.level.tolerance(),
                ..Span::plain(self.track, path, side, from, to, &shade)
            };
            loft::loft(world, &span, &profile, self.origin, &mut self.mesh);
        }
    }
}

fn scaled(line: &[DVec2], by: f64) -> Line {
    line.iter().map(|knot| dvec2(knot.x, knot.y * by)).collect()
}

/// The lowest or the highest of straight lines (slope and height) between two places.
fn envelope(lines: &[DVec2], lowest: bool, a: f64, b: f64) -> Line {
    if lines.is_empty() {
        return Line::new();
    }
    let mut stations = vec![a, b];
    for (i, one) in lines.iter().enumerate() {
        for other in &lines[i + 1..] {
            if (one.x - other.x).abs() > 1e-12 {
                stations.extend(Some((other.y - one.y) / (one.x - other.x)).filter(|d| *d > a && *d < b));
            }
        }
    }
    stations.sort_by(f64::total_cmp);
    let at = |d: f64| {
        let values = lines.iter().map(|line| line.x * d + line.y);
        if lowest {
            values.fold(f64::INFINITY, f64::min)
        } else {
            values.fold(f64::NEG_INFINITY, f64::max)
        }
    };
    stations.into_iter().map(|d| dvec2(d, at(d))).collect()
}
