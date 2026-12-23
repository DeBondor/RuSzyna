// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_span.cpp
//! How a span of a scenery with a type hangs, with its stitch wires in common with the spans beside it.

use rsz_core::glam::DVec3;
use rsz_scenery::Traction;

use super::cable::Solved;
use super::span::{Beyond, SpanPoints, SpanShape, StitchSide, build_joined, plan, solve_points};
use super::types::{LineType, Types};

/// An end of a span: the number of the span, and 0 or 1.
pub(super) type End = (usize, usize);

/// Spans and how they are joined.
pub struct Net<'a> {
    /// The types.
    pub types: &'a Types,
    /// A span by its number.
    pub span: &'a dyn Fn(usize) -> Option<&'a Traction>,
    /// What an end of a span is joined to.
    pub next: &'a dyn Fn(End) -> Option<End>,
}

/// A span with its type.
struct Hung<'a> {
    traction: &'a Traction,
    line: LineType,
    /// The distances of its droppers. Empty: it has none, as it goes to an anchor.
    gaps: Vec<f64>,
    length: f64,
}

impl<'a> Hung<'a> {
    fn new(net: &Net<'a>, span: usize) -> Option<Self> {
        let traction = (net.span)(span)?;
        let mut line = net.types.find(traction.line_type.as_deref()?)?.clone();
        let [messenger, contact] = traction.tension;
        if messenger > 0.0 {
            line.messenger_tension = 10.0 * messenger;
        }
        if contact > 0.0 && line.contact_tension > 0.0 {
            line.contact_tension = 10.0 * contact;
        }
        let length = plan(traction.contact[0], traction.contact[1]);
        let gaps = match traction.pull {
            _ if traction.sections == 0 => Vec::new(),
            // divided by pull-offs: the droppers of the whole which are in this part of it
            Some([from, full]) if full > length + 0.01 => {
                let mut at = -from;
                let mut before = 0.0;
                let mut gaps = Vec::new();
                for gap in net.types.gaps(&line.hangers, full) {
                    at += gap;
                    if at > 0.05 && at < length - 0.05 {
                        gaps.push(at - before);
                        before = at;
                    }
                }
                gaps.push(length - before);
                gaps
            }
            _ => net.types.gaps(&line.hangers, length),
        };
        Some(Self {
            traction,
            line,
            gaps,
            length,
        })
    }

    /// The length of the stitch wire the type has at an end. 0: none.
    fn stitch(&self, end: usize) -> f64 {
        let traction = self.traction;
        if self.gaps.is_empty() || self.line.stitch_tension <= 0.0 || traction.ends[end].no_stitch {
            return 0.0;
        }
        let whole = self.pull().map_or(self.length, |[_, full]| full);
        let height = traction.messenger[end].y - traction.contact[end].y;
        let length = self.line.stitch_length_at(whole, height);
        if length < self.length { length } else { 0.0 }
    }

    fn pull(&self) -> Option<[f64; 2]> {
        self.traction.pull.filter(|[_, full]| *full > self.length + 0.01)
    }

    /// The end is at a pull-off, which doesn't carry the line.
    fn is_pulled(&self, end: usize) -> bool {
        self.pull().is_some_and(|[from, full]| match end {
            0 => from > 0.01,
            _ => from + self.length < full - 0.01,
        })
    }

    /// A section insulator is nearer to an end than that: a stitch wire there would go around it.
    fn has_gap_within(&self, end: usize, reach: f64) -> bool {
        let gaps = [self.traction.contact_gap, self.traction.messenger_gap];
        let near = |gap: &[f64; 2]| if end == 0 { gap[0] } else { self.length - gap[1] };
        gaps.iter().flatten().any(|gap| near(gap) < reach)
    }

    /// Whether an end has a stitch wire in common with the next span: both have to have the same one, and their messengers to meet.
    fn shares(&self, net: &Net<'a>, end: End) -> Option<(Hung<'a>, End)> {
        let (span, end) = end;
        let length = self.stitch(end);
        if length <= 0.0 || self.is_pulled(end) {
            return None;
        }
        let next = (net.next)((span, end))?;
        if (net.next)(next) != Some((span, end)) {
            return None;
        }
        let other = Hung::new(net, next.0)?;
        let same = (other.stitch(next.1) - length).abs() <= 0.01
            && self.line.stitch_tension == other.line.stitch_tension
            && self.line.stitch.mass == other.line.stitch.mass
            && self.line.messengers == other.line.messengers;
        let reach = 0.5 * length;
        let free = !self.has_gap_within(end, reach) && !other.has_gap_within(next.1, reach);
        let apart = self.traction.messenger[end].distance(other.traction.messenger[next.1]);
        (same && free && apart < 0.05).then_some((other, next))
    }

    fn points(&self) -> SpanPoints {
        let traction = self.traction;
        SpanPoints {
            contact: traction.contact,
            messenger: traction.messenger,
            second: traction.ends.map(|end| end.second_messenger),
            spread: traction.ends.map(|end| end.spread),
            stitches: [0, 1].map(|end| Some(self.stitch(end))),
        }
    }

    fn solve(&self, stitched: [bool; 2]) -> Option<Solved> {
        solve_points(&self.line, &self.gaps, &self.points(), stitched).ok()
    }
}

/// A span as it hangs.
#[derive(Clone, Debug, PartialEq)]
pub struct HungSpan {
    /// Its type, with the tensions of the span.
    pub line: LineType,
    /// Where it is held.
    pub points: SpanPoints,
    /// Its wires and clamps.
    pub shape: SpanShape,
    /// It has no droppers.
    pub free: bool,
}

impl Net<'_> {
    /// A span as it hangs. None for one without a type which is known, or which can't be worked out: [`crate::mesh::wire_lines`]
    /// draws it the older way.
    pub fn hang(&self, span: usize) -> Option<HungSpan> {
        let hung = Hung::new(self, span)?;
        let shared = [0, 1].map(|end| hung.shares(self, (span, end)));
        let solved = hung.solve([0, 1].map(|end| shared[end].is_some()))?;
        let points = hung.points();
        let halves = shared.map(|shared| {
            let (other, (number, end)) = shared?;
            // the half of the other span leans on its other end as well
            let stitched = [0, 1].map(|end| other.shares(self, (number, end)).is_some());
            let theirs = other.solve(stitched)?;
            let side = StitchSide::of(&theirs, &other.points(), end)?;
            Some((theirs.halves[end].clone(), side))
        });
        let traction = hung.traction;
        let offset = f64::from(traction.wire_offset);
        let mut shape = build_joined(&hung.line, solved, &points, offset, &Beyond { halves });
        shape.cut(&points, traction.contact_gap, traction.messenger_gap);
        Some(HungSpan {
            free: hung.gaps.is_empty(),
            line: hung.line,
            points,
            shape,
        })
    }
}

impl HungSpan {
    /// Lets every wire down by what `drop` tells for a place along the span, 0 to 1. The straight pieces between the droppers are
    /// cut up for it.
    pub(super) fn lower(&mut self, drop: impl Fn(f64) -> f64) {
        const PIECES: u32 = 12;
        if drop(0.5).abs() < 0.002 {
            return;
        }
        let points = self.points;
        let length = plan(points.contact[0], points.contact[1]).max(1e-3);
        let down = |at: DVec3| at - DVec3::Y * drop(super::span::along(&points, at) / length);
        let mut pieces = Vec::with_capacity(self.shape.pieces.len());
        for piece in &self.shape.pieces {
            let [a, b] = piece.ends;
            let count = ((plan(a, b) / length * f64::from(PIECES)).ceil() as u32).clamp(1, PIECES);
            for part in 0..count {
                let mut one = *piece;
                one.ends = [part, part + 1].map(|t| down(a.lerp(b, f64::from(t) / f64::from(count))));
                pieces.push(one);
            }
        }
        self.shape.pieces = pieces;
        for fitting in &mut self.shape.fittings {
            fitting.at = down(fitting.at);
        }
    }
}
