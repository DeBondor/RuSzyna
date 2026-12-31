// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.cpp (paths_beyond, beside_switches, bridge)
//! The tracks around a curve: those which go on from its ends and lead the gauge in, the switches on it which widen the gauge, and
//! those which fill the gaps between its pieces.

use std::collections::HashMap;

use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Item, Stretch, TrackKind, Way};

use super::curve::{
    Cubic, SPACING, Sample, gauge_along, in_plan, piece_length, plan_distance, sample, widened,
};
use super::definition::SweepDefinition;
use super::gauge::RAIL_HEIGHT;

/// The gauge changes from 26 m ahead of a curve or of a cant ramp, so the tracks beyond the ends are looked at this far, metres.
const LEAD_REACH: f64 = 26.0;
/// How far from a switch the line through it is looked at, metres.
const OUTER_REACH: f64 = 30.0;
/// Paths join where their ends are this near, metres.
const JOINED: f64 = 0.01;
/// Half of the side of the world of the original, metres.
const WORLD: f64 = 250_000.0;

/// A path gone the other way.
pub(super) fn turned(path: &Stretch) -> Stretch {
    Stretch {
        start: path.end,
        control1: path.control2,
        control2: path.control1,
        end: path.start,
        roll: [-path.roll[1], -path.roll[0]],
        radius: path.radius,
    }
}

fn same_points(a: &Stretch, b: &Stretch) -> bool {
    [
        (a.start, b.start),
        (a.control1, b.control1),
        (a.control2, b.control2),
        (a.end, b.end),
    ]
    .iter()
    .all(|(a, b)| a.distance(*b) <= 1e-3)
}

/// The same path, whichever way it goes.
fn same(a: &Stretch, b: &Stretch) -> bool {
    same_points(a, b) || same_points(&turned(a), b)
}

fn heading(path: &Stretch, t: f64) -> DVec3 {
    in_plan(Cubic::new(path).direction(t))
}

fn straightness(path: &Stretch) -> f64 {
    heading(path, 0.0).dot(heading(path, 1.0))
}

/// The paths of a track.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    rail: bool,
    switch: bool,
    paths: Vec<Stretch>,
}

type Cell = (i64, i64);

/// The square metre a point is in.
fn cell(point: DVec3) -> Cell {
    (point.x.floor() as i64, point.z.floor() as i64)
}

/// The tracks of a scenery by where their paths begin and end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Neighbours {
    lines: Vec<Line>,
    /// The track, the path and whether it is its end, in the order of the scenery.
    ends: HashMap<Cell, Vec<(u32, u32, bool)>>,
}

impl Neighbours {
    /// The tracks of a scenery.
    pub fn new<'a>(entries: impl IntoIterator<Item = &'a Entry>) -> Self {
        let mut all = Self::default();
        for entry in entries {
            if let Item::Track(track) = &entry.item {
                all.add(
                    track.way == Way::Rail,
                    track.kind == TrackKind::Switch,
                    track.paths.iter().map(|path| path.whole).collect(),
                );
            }
        }
        all
    }

    /// Adds a track.
    pub(super) fn add(&mut self, rail: bool, switch: bool, paths: Vec<Stretch>) {
        let line = self.lines.len() as u32;
        for (index, path) in paths.iter().enumerate() {
            for (point, end) in [(path.start, false), (path.end, true)] {
                let own = self.ends.entry(cell(point)).or_default();
                own.push((line, index as u32, end));
            }
        }
        self.lines.push(Line { rail, switch, paths });
    }

    /// The paths which begin at a point, turned where they end there, in the order of the scenery.
    fn from(&self, point: DVec3) -> Vec<(&Line, Stretch)> {
        let (low, high) = (cell(point - JOINED), cell(point + JOINED));
        let mut found: Vec<(u32, u32, bool)> = (low.0..=high.0)
            .flat_map(|x| (low.1..=high.1).map(move |z| (x, z)))
            .filter_map(|cell| self.ends.get(&cell))
            .flatten()
            .copied()
            .collect();
        found.sort_unstable();
        let paths = found.into_iter().filter_map(|(line, path, end)| {
            let line = self.lines.get(line as usize)?;
            let path = line.paths.get(path as usize)?;
            Some((line, if end { turned(path) } else { *path }))
        });
        paths
            // written so that a path of broken numbers is left out
            .filter(|(_, path)| path.start.distance(point) <= JOINED)
            .collect()
    }

    /// The straightest of the paths going on from the end of the last of the pieces.
    fn next(&self, last: &Stretch, own: &[Stretch], found: &[Stretch]) -> Option<Stretch> {
        if !(last.end.x.abs() < WORLD && last.end.z.abs() < WORLD) {
            return None;
        }
        let way = heading(last, 1.0);
        let mut next: Option<Stretch> = None;
        for (line, path) in self.from(last.end) {
            if !line.rail
                || way.dot(heading(&path, 0.0)) < 0.9
                || own.iter().chain(found).any(|known| same(known, &path))
                || next.is_some_and(|next| straightness(&path) <= straightness(&next))
            {
                continue;
            }
            next = Some(path);
        }
        next
    }

    /// The paths going on from the end of a piece, each leading away from it, as far as the gauge is led in.
    pub(super) fn beyond(&self, last: &Stretch, own: &[Stretch]) -> Vec<Stretch> {
        let mut result: Vec<Stretch> = Vec::new();
        let mut length = 0.0;
        let mut last = *last;
        while length < LEAD_REACH && result.len() < 16 {
            let Some(next) = self.next(&last, own, &result) else {
                break;
            };
            let curve = Cubic::new(&next);
            let point = |k: u32| curve.point(f64::from(k) / 8.0);
            length += (1..=8)
                .map(|k| plan_distance(point(k - 1), point(k)))
                .sum::<f64>();
            result.push(next);
            last = next;
        }
        result
    }

    /// The paths one after another from the end of a piece to a point. None when they don't get there.
    fn between(&self, piece: &Stretch, target: DVec3) -> Vec<Stretch> {
        let mut result = Vec::new();
        let mut previous = *piece;
        for _ in 0..20 {
            let way = heading(&previous, 1.0);
            let mut best: Option<(f64, Stretch)> = None;
            for (_, path) in self.from(previous.end) {
                if same(&path, &previous) || way.dot(heading(&path, 0.0)) < 0.5 {
                    continue;
                }
                let distance = path.end.distance(target);
                if best.is_none_or(|(least, _)| distance < least) {
                    best = Some((distance, path));
                }
            }
            let Some((distance, path)) = best else {
                break;
            };
            previous = path;
            result.push(path);
            if distance < JOINED {
                return result;
            }
        }
        Vec::new()
    }

    /// Fills the gaps between the pieces of a curve with the paths of the tracks which join them, and moves the range of the copies
    /// with them. Tells whether there was any.
    pub fn bridge(&self, definition: &mut SweepDefinition) -> bool {
        let mut changed = false;
        let mut station = 0.0;
        let given = std::mem::take(&mut definition.pieces);
        let mut pieces: Vec<Stretch> = Vec::with_capacity(given.len());
        for piece in given {
            if let Some(last) = pieces.last().copied() {
                let gap = last.end.distance(piece.start);
                let fill = if gap < JOINED {
                    Vec::new()
                } else {
                    self.between(&last, piece.start)
                };
                if !fill.is_empty() {
                    let added: f64 = fill.iter().map(piece_length).sum();
                    let shift = added - plan_distance(last.end, piece.start);
                    for end in [&mut definition.from, &mut definition.to] {
                        if *end >= station {
                            *end += shift;
                        }
                    }
                    station += added;
                    pieces.extend(fill);
                    changed = true;
                }
            }
            station += piece_length(&piece);
            pieces.push(piece);
        }
        definition.pieces = pieces;
        changed
    }

    /// Widens the gauge beside the switches whose points lie on the curve.
    pub(super) fn beside_switches(&self, definition: &SweepDefinition, samples: &mut [Sample]) {
        if samples.len() < 3 {
            return;
        }
        let first = samples[0].position;
        let (low, high) = samples.iter().fold((first, first), |(low, high), sample| {
            (low.min(sample.position), high.max(sample.position))
        });
        for line in &self.lines {
            if !line.switch || line.paths.len() < 2 {
                continue;
            }
            let point = line.paths[0].start;
            let within = point.x >= low.x - 1.0
                && point.x <= high.x + 1.0
                && point.z >= low.z - 1.0
                && point.z <= high.z + 1.0;
            let Some(switch) = within.then(|| Switch::on(point, samples)).flatten() else {
                continue;
            };
            for path in &line.paths {
                let way = heading(path, 0.0).dot(switch.along);
                if way.abs() < 0.9 {
                    continue;
                }
                let beyond = self.beyond(path, std::slice::from_ref(path));
                let mut chain = switch.through(path, way > 0.0, &beyond, samples);
                gauge_along(&mut chain);
                switch.clear(definition, &chain, samples);
            }
        }
    }
}

/// A switch whose points lie on the curve.
struct Switch {
    point: DVec3,
    /// How far along the curve.
    station: f64,
    /// The way of the curve there.
    along: DVec3,
}

impl Switch {
    fn on(point: DVec3, samples: &[Sample]) -> Option<Self> {
        let mut nearest = (f64::MAX, samples.first()?);
        for sample in samples {
            let distance = plan_distance(sample.position, point);
            if distance < nearest.0 {
                nearest = (distance, sample);
            }
        }
        let (distance, sample) = nearest;
        let along = in_plan(sample.tangent);
        let toward = (point - sample.position).with_y(0.0);
        let aside = toward.dot(DVec3::new(-along.z, 0.0, along.x)).abs();
        (distance <= SPACING && aside <= 0.05).then(|| Self {
            point,
            station: sample.station + toward.dot(along),
            along,
        })
    }

    /// The curve up to the switch and on along a path of it; or with a path leading against the curve, the path and the curve after it.
    fn through(&self, path: &Stretch, ahead: bool, beyond: &[Stretch], samples: &[Sample]) -> Vec<Sample> {
        let mut chain: Vec<Sample> = Vec::new();
        let mut station = 0.0;
        let own = self.station;
        if ahead {
            let before = samples
                .iter()
                .filter(|sample| sample.station >= own - OUTER_REACH && sample.station <= own + 1e-3);
            chain.extend(before);
            if let Some(last) = chain.last() {
                station = last.station;
            }
            for piece in std::iter::once(path).chain(beyond) {
                sample(piece, &mut chain, &mut station);
            }
            return chain;
        }
        for piece in beyond.iter().rev().chain(std::iter::once(path)) {
            sample(&turned(piece), &mut chain, &mut station);
        }
        let shift = station - own;
        let after = samples
            .iter()
            .filter(|sample| sample.station > own + 1e-3 && sample.station <= own + OUTER_REACH);
        chain.extend(after.map(|sample| Sample {
            station: sample.station + shift,
            ..*sample
        }));
        chain
    }

    /// Widens the gauge of the samples near the switch to clear what runs along the chain.
    fn clear(&self, definition: &SweepDefinition, chain: &[Sample], samples: &mut [Sample]) {
        let side = definition.side();
        let sign = if definition.lateral >= 0.0 { 1.0 } else { -1.0 };
        let edge = (definition.height - RAIL_HEIGHT).max(0.0);
        for here in samples {
            if plan_distance(here.position, self.point) > OUTER_REACH + 2.0 * LEAD_REACH + 100.0 {
                continue;
            }
            let forward = in_plan(here.tangent);
            let toward = |sample: &Sample| (sample.position - here.position).with_y(0.0);
            // the point of the chain straight across
            let mut nearest: Option<(f64, &Sample)> = None;
            for point in chain {
                let gap = toward(point).dot(forward).abs();
                if nearest.is_none_or(|(least, _)| gap < least) {
                    nearest = Some((gap, point));
                }
            }
            let Some((_, nearest)) = nearest.filter(|(gap, _)| *gap <= 1.5 * SPACING) else {
                continue;
            };
            let offset = sign * toward(nearest).dot(DVec3::new(-forward.z, 0.0, forward.x));
            if offset > 0.05 {
                continue;
            }
            let needed = offset + widened(&nearest.gauge, side, edge);
            if needed > widened(&here.gauge, side, edge) {
                here.gauge.widening[side] = needed - here.gauge.cant[side].max(0.0) * edge / 1.5;
            }
        }
    }
}
