// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_network.cpp
//! A span of a type in the world: its wires, ropes, droppers and clamps.

use rsz_core::glam::DVec3;
use rsz_core::math;

use super::cable::{
    HalfStitch, Point2, Solved, SpanError, SpanInput, join_stitch, solve_free_span, solve_span,
};
use super::types::LineType;
use crate::num::clamp;

/// Metres between the points of the messenger.
const STEP: f64 = 4.0;
/// The same without droppers.
const FREE_STEP: f64 = 2.0;

/// Where a span is held.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpanPoints {
    /// The axis of the contact wires at each end.
    pub contact: [DVec3; 2],
    /// The messenger at each end.
    pub messenger: [DVec3; 2],
    /// The lower messenger, where it doesn't end right under the upper one.
    pub second: [Option<DVec3>; 2],
    /// The distance between the contact wires in their clamps, metres. 0: that of the type.
    pub spread: [f64; 2],
    /// The length of the stitch wire at each end, metres. None: that of the type.
    pub stitches: [Option<f64>; 2],
}

/// Fits the distances of the droppers to a span: those chosen for another length are stretched, so that the droppers don't vanish.
fn fitted(mut gaps: Vec<f64>, length: f64) -> Vec<f64> {
    let sum: f64 = gaps.iter().sum();
    if gaps.len() >= 2 && sum > 0.0 && (sum - length).abs() > 0.01 {
        for gap in &mut gaps {
            *gap *= length / sum;
        }
    }
    gaps
}

/// The distance in plan.
pub(super) fn plan(a: DVec3, b: DVec3) -> f64 {
    math::hypot(b.x - a.x, b.z - a.z)
}

/// Works out a span between its points. Without distances of the droppers it is one without them, to an anchor. An unusual span is
/// tried without its stitch wires, and then without its droppers.
pub fn solve_points(
    line: &LineType,
    gaps: &[f64],
    points: &SpanPoints,
    stitched: [bool; 2],
) -> Result<Solved, SpanError> {
    let [c0, c1] = points.contact;
    let length = plan(c0, c1);
    if !(1.0..1e6).contains(&length) {
        return Err(SpanError::Short);
    }
    let heights = [0, 1].map(|end| (points.messenger[end].y - points.contact[end].y).max(0.0));
    let mut input = SpanInput {
        length,
        gaps: fitted(gaps.to_vec(), length),
        heights,
        stitched,
        stitches: points.stitches,
    };
    let free = || solve_free_span(line, length, heights, FREE_STEP);
    let mut solved = if gaps.is_empty() {
        free()?
    } else {
        solve_span(line, &input, STEP)
            .or_else(|_| {
                input.stitched = [false; 2];
                solve_span(line, &input, STEP)
            })
            .or_else(|_| free())?
    };
    // a messenger below the contact wire is pulled up over it, but not over the straight line between its ends
    let lowest = if line.messengers > 1 { line.stack } else { 0.0 } + 0.02;
    let [first, last] = &mut solved.stitch;
    for point in solved.messenger.iter_mut().chain(first).chain(last) {
        let chord = heights[0] + (heights[1] - heights[0]) * clamp(point.x / length, 0.0, 1.0);
        point.y = point.y.max(lowest.min(chord));
    }
    for hanger in &mut solved.hangers {
        hanger.length = hanger.length.max(0.0);
    }
    Ok(solved)
}

/// Half of a stitch wire in the world, to work out its way in plan together with the other half.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StitchSide {
    /// Metres from the support to the clamp.
    pub reach: f64,
    /// The clamp on the messenger.
    pub junction: DVec3,
    /// The messenger at the support.
    pub axis: DVec3,
}

impl StitchSide {
    /// That of an end of a span, if it has a stitch wire there.
    pub fn of(solved: &Solved, points: &SpanPoints, end: usize) -> Option<Self> {
        let reach = solved.halves[end].reach;
        let [m0, m1] = points.messenger;
        let t = if end == 1 { solved.length - reach } else { reach } / solved.length;
        (reach > 0.0).then(|| Self {
            reach,
            axis: points.messenger[end],
            junction: m0 + (m1 - m0) * t,
        })
    }
}

/// The way of a stitch wire in plan on a curve: a gentle arc past the bend the messenger has at the support.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StitchPlan {
    reach: f64,
    total: f64,
    start: DVec3,
    control: DVec3,
    end: DVec3,
}

impl StitchPlan {
    /// From the clamp in this span to that in the next one. Worked out from either side it is the same.
    pub fn new(line: &LineType, mine: &StitchSide, other: &StitchSide) -> Self {
        let axis = 0.5 * (mine.axis + other.axis);
        let middle = 0.5 * (mine.junction + other.junction);
        // the middle of the arc is halfway from the control point to the chord
        let weight = 2.0 * (1.0 - clamp(line.stitch_plan, 0.0, 1.0));
        Self {
            reach: mine.reach,
            total: mine.reach + other.reach,
            start: mine.junction,
            control: middle + (axis - middle) * weight,
            end: other.junction,
        }
    }

    /// The place so far from the support into this span. Its height means nothing.
    pub fn point(&self, distance: f64) -> DVec3 {
        let t = clamp((self.reach - distance) / self.total, 0.0, 1.0);
        self.start * ((1.0 - t) * (1.0 - t)) + self.control * (2.0 * t * (1.0 - t)) + self.end * (t * t)
    }
}

/// What a piece of a span is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Element {
    /// The contact wire.
    Contact,
    /// The messenger.
    Messenger,
    /// The stitch wire at a support.
    Stitch,
    /// A dropper.
    Hanger,
    /// A link between two messengers.
    Link,
}

/// A straight piece of a wire or a rope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// What it is.
    pub element: Element,
    /// Its ends.
    pub ends: [DVec3; 2],
}

/// What a clamp holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Clamp {
    /// A dropper on the messenger.
    Rope,
    /// A dropper on the stitch wire.
    Stitch,
    /// A dropper on the contact wire.
    Contact,
    /// The stitch wire on the messenger.
    Junction,
    /// Two messengers on each other.
    Link,
    /// Two contact wires apart, so far from each other.
    Spacer(f64),
}

/// A clamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fitting {
    /// What it holds.
    pub clamp: Clamp,
    /// Where it is.
    pub at: DVec3,
    /// The level direction of the wire, a unit vector.
    pub along: DVec3,
}

/// All a span is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpanShape {
    /// The wires.
    pub pieces: Vec<Piece>,
    /// The clamps.
    pub fittings: Vec<Fitting>,
}

impl SpanShape {
    /// The pieces of one kind.
    pub fn of(&self, element: Element) -> impl Iterator<Item = &Piece> {
        self.pieces.iter().filter(move |piece| piece.element == element)
    }

    /// The axis of the contact wires, or the upper messenger, so many metres in plan from the first end. None where nothing is.
    pub fn point(&self, points: &SpanPoints, element: Element, at: f64) -> Option<DVec3> {
        let (mut sum, mut count) = (DVec3::ZERO, 0);
        for piece in self.of(element) {
            let [a, b] = piece.ends.map(|end| along(points, end));
            if (b - a).abs() < 1e-9 || at < a.min(b) || at > a.max(b) {
                continue;
            }
            sum += piece.ends[0] + (piece.ends[1] - piece.ends[0]) * ((at - a) / (b - a));
            count += 1;
            if element == Element::Messenger {
                break;
            }
        }
        (count > 0).then(|| sum / f64::from(count))
    }

    /// Takes out the contact wires or the messenger from one place to another, metres in plan from the first end, with the
    /// droppers there: a section insulator is in their place.
    pub fn cut(&mut self, points: &SpanPoints, contact: Option<[f64; 2]>, messenger: Option<[f64; 2]>) {
        let gaps = [contact, messenger].map(|gap| gap.filter(|gap| gap[1] > gap[0]));
        if gaps == [None; 2] {
            return;
        }
        let inside = |point: DVec3| {
            let at = along(points, point);
            gaps.iter().flatten().any(|gap| at > gap[0] && at < gap[1])
        };
        let mut kept = Vec::with_capacity(self.pieces.len());
        for piece in &self.pieces {
            let gap = match piece.element {
                Element::Contact => gaps[0],
                Element::Messenger => gaps[1],
                Element::Hanger if inside(piece.ends[0]) => continue,
                _ => None,
            };
            match gap {
                Some(gap) => outside(points, piece, gap, &mut kept),
                None => kept.push(*piece),
            }
        }
        self.pieces = kept;
        self.fittings.retain(|fitting| {
            let of_dropper = !matches!(fitting.clamp, Clamp::Junction | Clamp::Link);
            !(of_dropper && inside(fitting.at))
        });
    }
}

/// Metres in plan from the first end of a span.
pub(super) fn along(points: &SpanPoints, at: DVec3) -> f64 {
    let run = points.contact[1] - points.contact[0];
    let length = math::hypot(run.x, run.z);
    if length < 1e-6 {
        return 0.0;
    }
    ((at.x - points.contact[0].x) * run.x + (at.z - points.contact[0].z) * run.z) / length
}

/// Keeps what of a piece isn't in a gap.
fn outside(points: &SpanPoints, piece: &Piece, gap: [f64; 2], kept: &mut Vec<Piece>) {
    let [a, b] = piece.ends.map(|end| along(points, end));
    let (low, high) = (a.min(b), a.max(b));
    if high <= gap[0] || low >= gap[1] || high - low < 1e-9 {
        kept.push(*piece);
        return;
    }
    let at = |d: f64| piece.ends[0] + (piece.ends[1] - piece.ends[0]) * ((d - a) / (b - a));
    let mut keep = |end: usize, d: f64| {
        let mut part = *piece;
        part.ends[end] = at(d);
        kept.push(part);
    };
    if low < gap[0] {
        keep(usize::from(a < b), gap[0]);
    }
    if high > gap[1] {
        keep(usize::from(a >= b), gap[1]);
    }
}

struct Builder<'a> {
    line: &'a LineType,
    solved: &'a Solved,
    points: &'a SpanPoints,
    plans: [Option<StitchPlan>; 2],
    along: DVec3,
    side: DVec3,
    /// Half the distance between the contact wires.
    offset: f64,
    /// The first and the last dropper: up to there the contact wires come from the spread of their clamps to that of the type.
    hung: [f64; 2],
    shape: SpanShape,
}

/// Puts a span together. `offset` is half the distance between the contact wires, for a type which doesn't tell it.
pub fn build(
    line: &LineType,
    solved: &Solved,
    points: &SpanPoints,
    offset: f64,
    plans: [Option<StitchPlan>; 2],
) -> SpanShape {
    let [c0, c1] = points.contact;
    let along = DVec3::new(c1.x - c0.x, 0.0, c1.z - c0.z) / solved.length;
    let places = || solved.hangers.iter().map(|hanger| hanger.x);
    let offset = match line.contacts {
        0 | 1 => 0.0,
        _ if line.contact_spacing > 0.0 => 0.5 * line.contact_spacing,
        _ => offset,
    };
    let mut builder = Builder {
        line,
        solved,
        points,
        plans,
        along,
        side: DVec3::new(along.z, 0.0, -along.x),
        offset,
        hung: [0.0, solved.length],
        shape: SpanShape::default(),
    };
    if !solved.hangers.is_empty() {
        builder.hung = [
            places().fold(solved.length, f64::min),
            places().fold(0.0, f64::max),
        ];
    }
    builder.contacts();
    builder.ropes();
    if line.contacts > 1 && solved.length > 24.0 && !solved.hangers.is_empty() {
        builder.spacers();
    }
    for index in 0..solved.hangers.len() {
        builder.hanger(index);
    }
    builder.shape
}

impl Builder<'_> {
    fn spread(&self, x: f64) -> f64 {
        let length = self.solved.length;
        let mut half = self.offset;
        let [first, last] = self.hung;
        let mut blend = |spread: f64, t: f64| half = 0.5 * spread * (1.0 - t) + self.offset * t;
        let [start, end] = self.points.spread;
        if start > 0.0 && x < first {
            blend(start, if first > 1e-6 { x / first } else { 1.0 });
        }
        if end > 0.0 && x > last {
            let rest = length - last;
            blend(end, if rest > 1e-6 { (length - x) / rest } else { 1.0 });
        }
        half
    }

    fn contact(&self, x: f64, shift: f64) -> DVec3 {
        let [c0, c1] = self.points.contact;
        c0 + (c1 - c0) * (x / self.solved.length) + self.side * shift
    }

    /// In plan on the straight line between the ends of the messenger, `height` over the contact wire.
    fn rope(&self, x: f64, height: f64) -> DVec3 {
        let t = x / self.solved.length;
        let [c0, c1] = self.points.contact;
        let [m0, m1] = self.points.messenger;
        let mut point = m0 + (m1 - m0) * t;
        point.y = c0.y + (c1.y - c0.y) * t + height;
        point
    }

    fn on_stitch(&self, x: f64, height: f64, end: usize) -> DVec3 {
        let mut point = self.rope(x, height);
        if let Some(plan) = &self.plans[end] {
            let way = plan.point(if end == 1 { self.solved.length - x } else { x });
            (point.x, point.z) = (way.x, way.z);
        }
        point
    }

    fn polyline(&mut self, points: &[DVec3], element: Element) {
        let pieces = points.windows(2).map(|ends| Piece {
            element,
            ends: [ends[0], ends[1]],
        });
        self.shape.pieces.extend(pieces);
    }

    fn fitting(&mut self, clamp: Clamp, at: DVec3) {
        let along = self.along;
        self.shape.fittings.push(Fitting { clamp, at, along });
    }

    fn contacts(&mut self) {
        for wire in 0..self.line.contacts {
            let sign = match (self.line.contacts, wire) {
                (1, _) => 0.0,
                (_, 0) => -1.0,
                _ => 1.0,
            };
            let bent = if self.solved.contact.len() > 1 {
                self.solved.contact.clone()
            } else {
                [0.0, self.solved.length].map(|x| Point2 { x, y: 0.0 }).to_vec()
            };
            let points: Vec<DVec3> = bent
                .iter()
                .map(|point| {
                    let mut at = self.contact(point.x, sign * self.spread(point.x));
                    at.y += point.y;
                    at
                })
                .collect();
            self.polyline(&points, Element::Contact);
        }
    }

    /// The messenger, the stitch wires, and the lower one of two messengers.
    fn ropes(&mut self) {
        let points: Vec<DVec3> = self
            .solved
            .messenger
            .iter()
            .map(|p| self.rope(p.x, p.y))
            .collect();
        self.polyline(&points, Element::Messenger);
        let stitches = [0, 1].map(|end| self.stitch(end));
        self.polyline(&stitches[0], Element::Stitch);
        if self.line.messengers > 1 {
            self.lower_messenger(&stitches);
        }
        self.polyline(&stitches[1], Element::Stitch);
        let clamps = [stitches[0].last(), stitches[1].first()];
        for at in clamps.into_iter().flatten() {
            self.fitting(Clamp::Junction, *at);
        }
    }

    fn stitch(&self, end: usize) -> Vec<DVec3> {
        let line = &self.solved.stitch[end];
        let mut points = Vec::new();
        for (index, to) in line.iter().enumerate() {
            if let Some(from) = index.checked_sub(1).map(|before| line[before])
                && self.plans[end].is_some()
            {
                // cut up, so that it is smooth in plan
                let pieces = ((to.x - from.x) - 1e-9).ceil() as i32;
                for piece in 1..pieces {
                    let t = f64::from(piece) / f64::from(pieces);
                    let (x, y) = (from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
                    points.push(self.on_stitch(x, y, end));
                }
            }
            points.push(self.on_stitch(to.x, to.y, end));
        }
        points
    }

    fn lower_messenger(&mut self, stitches: &[Vec<DVec3>; 2]) {
        let messenger = &self.solved.messenger;
        let [reach_start, reach_end] = [0, 1].map(|end: usize| self.solved.halves[end].reach);
        let length = self.solved.length;
        let at_support = |x: f64| {
            (reach_start > 0.0 && x < reach_start + 1e-6)
                || (reach_end > 0.0 && x > length - reach_end - 1e-6)
        };
        // the ends which are told apart move the rope the more the nearer to them
        let shift = |end: usize, point: Option<&Point2>| {
            let usual = point.map(|point| self.rope(point.x, point.y - self.line.stack));
            self.points.second[end]
                .zip(usual)
                .map_or(DVec3::ZERO, |(own, usual)| own - usual)
        };
        let shifts = [shift(0, messenger.first()), shift(1, messenger.last())];
        let mut points: Vec<DVec3> = stitches[0].last().copied().into_iter().collect();
        for point in messenger.iter().filter(|point| !at_support(point.x)) {
            let t = if length > 1e-9 { point.x / length } else { 0.0 };
            let at = self.rope(point.x, point.y - self.line.stack);
            points.push(at + shifts[0] * (1.0 - t) + shifts[1] * t);
        }
        points.extend(stitches[1].first());
        self.polyline(&points, Element::Messenger);
    }

    /// One in the middle, two in a span longer than 50 m, each halfway between two droppers.
    fn spacers(&mut self) {
        let length = self.solved.length;
        let places: &[f64] = if length <= 50.0 {
            &[0.5]
        } else {
            &[1.0 / 3.0, 2.0 / 3.0]
        };
        for place in places {
            let x = place * length;
            let (mut before, mut after) = (0.0_f64, length);
            for hanger in &self.solved.hangers {
                if hanger.x <= x {
                    before = before.max(hanger.x);
                } else {
                    after = after.min(hanger.x);
                }
            }
            let x = 0.5 * (before + after);
            self.fitting(Clamp::Spacer(2.0 * self.spread(x)), self.contact(x, 0.0));
        }
    }

    fn hanger(&mut self, index: usize) {
        let hanger = self.solved.hangers[index];
        let drop = if hanger.on_stitch {
            self.line.stitch_hanger_drop
        } else {
            0.0
        };
        let top = hanger.length + drop;
        if top <= 0.01 {
            return;
        }
        // to the one contact wire and to the other in turn
        let shift = match self.line.contacts {
            0 | 1 => 0.0,
            _ if index.is_multiple_of(2) => -self.offset,
            _ => self.offset,
        };
        let end = usize::from(hanger.x >= 0.5 * self.solved.length);
        let upper = if hanger.on_stitch {
            self.on_stitch(hanger.x, top, end)
        } else {
            self.rope(hanger.x, top)
        };
        let lower = self.contact(hanger.x, shift);
        self.polyline(&[upper, lower], Element::Hanger);
        self.fitting(
            if hanger.on_stitch {
                Clamp::Stitch
            } else {
                Clamp::Rope
            },
            upper,
        );
        self.fitting(Clamp::Contact, lower);
        if self.line.messengers > 1 && !hanger.on_stitch && self.line.stack > 0.0 {
            let above = self.rope(hanger.x, top + self.line.stack);
            self.polyline(&[upper, above], Element::Link);
            let middle = DVec3::new(upper.x, 0.5 * (upper.y + above.y), upper.z);
            self.fitting(Clamp::Link, middle);
        }
    }
}

/// The other half of the stitch wire of each end, of the spans beyond.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beyond {
    /// How it hangs, and where it goes.
    pub halves: [Option<(HalfStitch, StitchSide)>; 2],
}

/// Joins the stitch wires of a span with those of the spans beyond, and puts it together.
pub fn build_joined(
    line: &LineType,
    mut solved: Solved,
    points: &SpanPoints,
    offset: f64,
    beyond: &Beyond,
) -> SpanShape {
    let mut plans = [None; 2];
    for end in 0..2 {
        let Some((half, other)) = &beyond.halves[end] else {
            continue;
        };
        join_stitch(line, &mut solved, end, half);
        plans[end] = StitchSide::of(&solved, points, end).map(|mine| StitchPlan::new(line, &mine, other));
    }
    build(line, &solved, points, offset, plans)
}
