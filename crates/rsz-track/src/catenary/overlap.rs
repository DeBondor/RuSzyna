// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! Which spans of different chains run side by side where one chain takes over from another one, and which cross over a switch: a
//! pantograph has to look for the lower one of them all the time.

use std::collections::HashMap;

use rsz_core::glam::{DVec2, DVec3};

use super::entry::Condition;
use super::scene::{Catenary, Strung};
use crate::num::{clamp, lerp};

/// The size of a cell the spans are looked for in, metres.
const CELL: f64 = 20.0;
/// Wires side by side are nearer than that across, metres, and lie along each other for that part of the shorter one.
const ACROSS: f64 = 0.8;
const ALONG: f64 = 0.5;
/// Wires which cross come nearer than half a slide, and are no farther apart in height, metres.
const SLIDE: f64 = 0.98;
const HEIGHT: f64 = 1.0;
/// The most cells of a span on each axis.
const MOST_CELLS: i64 = 200;

type Wire = [DVec3; 2];

fn flat(point: DVec3) -> DVec2 {
    DVec2::new(point.x, point.z)
}

/// Whether one wire runs beside another one.
pub(super) fn side_by_side(a: &Wire, b: &Wire) -> bool {
    let run = flat(b[1]) - flat(b[0]);
    let (length, own) = (run.length(), (flat(a[1]) - flat(a[0])).length());
    if length < 1.0 || own < 1.0 {
        return false;
    }
    let way = run / length;
    let mut at = [0.0; 2];
    for (at, point) in at.iter_mut().zip(a) {
        let offset = flat(*point) - flat(b[0]);
        *at = offset.dot(way);
        let beyond = lerp(b[0].y, b[1].y, clamp(*at / length, 0.0, 1.0));
        if way.perp_dot(offset).abs() >= ACROSS || (point.y - beyond).abs() >= HEIGHT {
            return false;
        }
    }
    let shared = at[0].max(at[1]).min(length) - at[0].min(at[1]).max(0.0);
    shared.max(0.0) / own.min(length) >= ALONG
}

/// Whether two wires come so near each other that a slide can pass from one to the other.
pub(super) fn cross(a: &Wire, b: &Wire) -> bool {
    let run = flat(b[1]) - flat(b[0]);
    let square = run.length_squared();
    if square < 1.0 {
        return false;
    }
    let (low_a, high_a) = (flat(a[0]).min(flat(a[1])), flat(a[0]).max(flat(a[1])));
    let (low_b, high_b) = (flat(b[0]).min(flat(b[1])), flat(b[0]).max(flat(b[1])));
    if (high_a + SLIDE).cmplt(low_b).any() || (low_a - SLIDE).cmpgt(high_b).any() {
        return false;
    }
    let length = (flat(a[1]) - flat(a[0])).length();
    let steps = clamp((length / 0.5) as u32, 4, 10_000);
    (0..=steps).any(|step| {
        let point = a[0] + (a[1] - a[0]) * (f64::from(step) / f64::from(steps));
        let t = clamp((flat(point) - flat(b[0])).dot(run) / square, 0.0, 1.0);
        let near = b[0] + (b[1] - b[0]) * t;
        (flat(point) - flat(near)).length() < SLIDE && (point.y - near.y).abs() < HEIGHT
    })
}

/// Whether a chain says of a span that there is, or isn't, another wire beside.
fn told(chain: &Strung, span: usize) -> Option<bool> {
    let entry = &chain.entry;
    let key = entry.suspension_at(span).unwrap_or("start");
    let said = entry.shared.iter().find(|(name, _)| name == key)?;
    Some(said.1)
}

fn cells(wire: &Wire, margin: f64) -> impl Iterator<Item = (i64, i64)> + use<> {
    let low = (flat(wire[0]).min(flat(wire[1])) - margin) / CELL;
    let high = (flat(wire[0]).max(flat(wire[1])) + margin) / CELL;
    let range = |low: f64, high: f64| {
        let low = low.floor() as i64;
        low..=(high.floor() as i64).min(low.saturating_add(MOST_CELLS))
    };
    let z = range(low.y, high.y);
    range(low.x, high.x).flat_map(move |x| z.clone().map(move |z| (x, z)))
}

/// Finds for every span the one of another chain which runs beside it, or else crosses it.
pub(super) fn link(line: &mut Catenary) {
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let shares = |line: &Catenary, span: usize| {
        let span = &line.spans[span];
        let chain = &line.chains[span.chain];
        let said = told(chain, span.number);
        (chain.entry.condition == Condition::Whole && said != Some(false)).then_some(said)
    };
    for (index, span) in line.spans.iter().enumerate() {
        if shares(line, index).is_some() {
            for cell in cells(&span.traction.contact, 1.0) {
                grid.entry(cell).or_default().push(index);
            }
        }
    }
    for index in 0..line.spans.len() {
        let Some(said) = shares(line, index) else { continue };
        let span = &line.spans[index];
        let named = &line.chains[span.chain].entry.parallel;
        if !named.is_empty() {
            line.spans[index].traction.parallel = Some(named.as_str().into());
            continue;
        }
        let wire = &span.traction.contact;
        let near = || {
            cells(wire, 0.0)
                .filter_map(|cell| grid.get(&cell))
                .flatten()
                .copied()
        };
        let others = || near().filter(|other| line.spans[*other].chain != span.chain);
        let find = |test: fn(&Wire, &Wire) -> bool| {
            others().find(|other| test(wire, &line.spans[*other].traction.contact))
        };
        let beside = find(side_by_side).or_else(|| find(cross));
        // told to have one beside without any: it is looked for all the same, so it is beside itself
        line.spans[index].beside = beside.or((said == Some(true)).then_some(index));
        if let Some(beside) = beside {
            line.beside_of.entry(beside).or_default().push(index);
        }
    }
}

impl Catenary {
    /// The end of its chain a span is nearer to, 0 or 1: an overlap with another chain is at an end.
    fn nearer_end(chain: &Strung, span: usize) -> usize {
        let last = chain.spans.len().saturating_sub(1);
        let from_end = last.saturating_sub(span);
        if span != from_end {
            return usize::from(span > from_end);
        }
        let entry = &chain.entry;
        let bare = [0, 1].map(|end: usize| entry.anchors[end].is_empty());
        if bare[0] != bare[1] {
            return usize::from(bare[0]);
        }
        usize::from(entry.isolated[1].is_some() && entry.isolated[0].is_none())
    }

    /// Whether the overlap of two spans is joined: neither of the ends there is insulated.
    pub(super) fn is_shorted(&self, a: usize, b: usize) -> bool {
        [a, b].iter().all(|span| {
            let span = &self.spans[*span];
            let chain = &self.chains[span.chain];
            chain.entry.isolated[Self::nearer_end(chain, span.number)].is_none()
        })
    }
}
