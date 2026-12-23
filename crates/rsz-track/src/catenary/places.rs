// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! Where the points of a chain are.

use rsz_core::glam::DVec3;
use rsz_core::math;
use rsz_scenery::{Name, SpanEnd, Traction, WireMaterial};
use rsz_text::{Diagnostics, Location, Severity};

use super::cable::{SpanInput, solve_span};
use super::entry::{Chain, Condition, Suspension};
use super::overlap;
use super::scene::{Catenary, Held, Moored, Place, Span, Strung};
use super::span::plan;
use super::support::{HINGE, Kind};
use super::tension::{ALUMINIUM, COPPER, Device, Ends, SET_AT, Tension, TensionInput, swing};
use crate::num::{clamp, lerp};

/// How far the second wire of a bracket for two lines is from the first one, metres.
const SECOND_NET: f64 = 0.4;

impl Catenary {
    /// What holds a chain at one of its points, without what goes on straight.
    pub(super) fn held_at(&self, chain: &Strung, point: usize) -> Option<Place> {
        let entry = &chain.entry;
        let Some(name) = entry.suspension_at(point) else {
            let end = usize::from(point > 0 || entry.anchors[0].is_empty());
            let name = &entry.anchors[end];
            if point >= entry.points() || name.is_empty() {
                return None;
            }
            let ends = self.anchor(chain.file, name)?.device?.ends;
            let contact = match entry.contact_anchors[end].as_str() {
                "" => ends.contact,
                name => self.anchor(chain.file, name)?.device?.ends.contact,
            };
            return Some(Place {
                contact,
                rope: ends.messenger,
                anchored: true,
                known: [true; 2],
            });
        };
        let held = self.suspension(chain.file, name)?;
        let mut place = Place {
            contact: held.entry.at? + held.moved[0],
            rope: held.entry.rope? + held.moved[1],
            anchored: false,
            known: [true; 2],
        };
        let other = self.other_rope(chain, point, name);
        if entry.is_second_net(name) {
            // the second clamps of the bracket, on the side away from the pole
            let mast = held.entry.pole.as_ref().map(|pole| pole.at).or(held.entry.attach);
            let run = mast.map_or(DVec3::ZERO, |mast| (place.contact - mast).with_y(0.0));
            let aside = run.normalize_or_zero() * SECOND_NET;
            place.contact += aside;
            place.rope += aside;
            place.known[1] = held.entry.card / 10 == 102 || other.is_some();
        }
        place.rope = other.unwrap_or(place.rope);
        Some(place)
    }

    /// The messenger at a point where another suspension holds it.
    pub(super) fn other_rope(&self, chain: &Strung, point: usize, name: &str) -> Option<DVec3> {
        let entry = &chain.entry;
        let holder = entry.messenger_holder(name);
        if holder == name {
            return None;
        }
        let own = self.suspension(chain.file, name)?.entry.at?;
        let holding = &self.suspension(chain.file, holder)?.entry;
        let rope = holding.rope?;
        // one which holds it at the points beside too has it go straight through; alone it bends the messenger
        let place = point - chain.offset;
        let beside = |place: Option<usize>| place.and_then(|place| entry.suspensions.get(place));
        let next = beside(Some(place + 1));
        let before = beside(place.checked_sub(1));
        let same = |name: Option<&String>| name.is_some_and(|name| entry.messenger_holder(name) == holder);
        if !same(next) && !same(before) {
            return Some(rope);
        }
        let at = |name: Option<&String>| {
            let found = name.and_then(|name| self.suspension(chain.file, name)?.entry.at);
            found.unwrap_or(own)
        };
        let run = (at(next) - at(before)).with_y(0.0);
        if run.length() < 0.1 {
            return Some(rope);
        }
        let along = run.normalize();
        Some(rope + along * (own - holding.at?).with_y(0.0).dot(along))
    }

    /// A point of a chain. What nothing holds there goes straight between the points beside which do hold it.
    pub(super) fn place(&self, chain: &Strung, point: usize) -> Option<Place> {
        let mut place = self.held_at(chain, point)?;
        for which in 0..2 {
            if place.known[which] {
                continue;
            }
            let of = |place: &Place| if which == 0 { place.contact } else { place.rope };
            let known = |point: usize| {
                let place = self.held_at(chain, point).filter(|place| place.known[which]);
                place.map(|place| of(&place))
            };
            let before = (0..point).rev().find_map(known);
            let after = (point + 1..chain.entry.points()).find_map(known);
            let Some((a, b)) = before.zip(after) else { continue };
            let run = (b - a).with_y(0.0);
            let t = (place.contact - a).dot(run) / run.length_squared().max(1e-9);
            let straight = a.lerp(b, clamp(t, 0.0, 1.0));
            if which == 0 {
                place.contact = straight;
            } else {
                place.rope = straight;
            }
        }
        Some(place)
    }

    pub(super) fn is_pull_off(&self, chain: &Strung, point: usize) -> bool {
        let held = chain.entry.suspension_at(point).and_then(|name| self.suspension(chain.file, name));
        held.is_some_and(|held| Kind::of(held.entry.card) == Kind::PullOff)
    }

    /// The spans between two supports which a span is one of, where pull-offs divide them: the first and the last point, the metres
    /// from the first one, and all of them.
    pub(super) fn divided(&self, chain: &Strung, span: usize) -> Option<(usize, usize, f64, f64)> {
        let points = chain.entry.points();
        let pulled = |point| self.is_pull_off(chain, point);
        if span + 1 >= points || (!pulled(span) && !pulled(span + 1)) {
            return None;
        }
        let first = (0..=span).rev().find(|point| !pulled(*point))?;
        let last = (span + 1..points).find(|point| !pulled(*point))?;
        let (mut full, mut offset) = (0.0, 0.0);
        let mut before = self.held_at(chain, first)?.contact;
        for point in first..=last {
            let at = self.held_at(chain, point)?.contact;
            full += plan(before, at);
            if point == span {
                offset = full;
            }
            before = at;
        }
        (full > 1.0).then_some((first, last, offset, full))
    }

    /// A pull-off doesn't carry the line, so the messenger is there as high as it hangs between the supports.
    pub(super) fn hang_pull_offs(&mut self, index: usize) {
        let mut ropes = Vec::new();
        let chain = &self.chains[index];
        let line = self.line_type(&chain.entry);
        for span in 0..chain.entry.points().saturating_sub(1) {
            let Some((first, last, _, full)) = self.divided(chain, span).filter(|run| run.0 == span) else {
                continue;
            };
            let ends = [first, last].map(|point| self.held_at(chain, point));
            let [Some(start), Some(end)] = ends else { continue };
            let heights = [start, end].map(|place| place.rope.y - place.contact.y);
            let solve = |line: &LineType, stitched: bool| {
                let input = SpanInput {
                    length: full,
                    gaps: self.types.gaps(&line.hangers, full),
                    heights: heights.map(|height| height.max(0.0)),
                    stitched: [stitched; 2],
                    stitches: [None; 2],
                };
                solve_span(line, &input, 1.0).ok()
            };
            let solved = line.and_then(|line| solve(line, true).or_else(|| solve(line, false)));
            let mut along = 0.0;
            let mut before = start.contact;
            for point in first + 1..last {
                let name = chain.entry.suspension_at(point).unwrap_or_default();
                let Some(held) = self.suspension_index(chain.file, name) else {
                    continue;
                };
                let entry = &self.suspensions[held].entry;
                let (Some(at), Some(rope)) = (entry.at, entry.rope) else {
                    continue;
                };
                along += plan(before, at);
                before = at;
                let t = clamp(along / full, 0.0, 1.0);
                // without a type about 0.3 m in 72 m, by the square of the length
                let part = full / 72.0;
                let mut height = lerp(heights[0], heights[1], t) - 1.2 * part * part * t * (1.0 - t);
                if let Some(solved) = &solved {
                    let two = solved.messenger.windows(2).find(|two| two[1].x >= along);
                    if let Some([a, b]) = two.or(solved.messenger.windows(2).last()) {
                        let u = clamp((along - a.x) / (b.x - a.x).max(1e-9), 0.0, 1.0);
                        height = lerp(a.y, b.y, u);
                    }
                }
                ropes.push((held, DVec3::new(rope.x, at.y + height.max(0.05), rope.z)));
            }
        }
        for (held, rope) in ropes {
            self.suspensions[held].entry.rope = Some(rope);
        }
    }
}
