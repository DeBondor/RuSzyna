// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_solver.cpp
//! How the wires of a span hang: a rope without stiffness under its own weight and the droppers, which carry the contact wire
//! level.

use std::fmt;

use super::types::LineType;
use crate::num::clamp;

/// As the original has it here, m/s^2.
pub(super) const GRAVITY: f64 = 9.80665;
/// With the messenger lower than that over the contact wire, the stitch wire is the shortest one of the type, metres.
pub(super) const LOW_HEIGHT: f64 = 1.0;
/// Places nearer than that are one, metres.
const SAME: f64 = 1e-9;
/// The most points along a rope.
const MOST_POINTS: f64 = 10_000.0;

/// A place in the plane of a span: metres along it, and over the contact wire.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point2 {
    /// Along the span from its first support.
    pub x: f64,
    /// Over the contact wire.
    pub y: f64,
}

/// A dropper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hanger {
    /// Metres from the first support.
    pub x: f64,
    /// Metres from the contact wire to the rope it hangs on.
    pub length: f64,
    /// It hangs on a stitch wire.
    pub on_stitch: bool,
}

/// The half of a stitch wire on one side of a support, to be worked out with the other one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HalfStitch {
    /// How far from the support it is clamped to the messenger, metres. 0: there is none.
    pub reach: f64,
    /// The height of that clamp over the contact wire, metres.
    pub junction: f64,
    /// Its droppers: metres from the support, and newtons.
    pub loads: Vec<(f64, f64)>,
}

/// What a span is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanInput {
    /// Metres between the supports.
    pub length: f64,
    /// The distances of the droppers, with those to the supports.
    pub gaps: Vec<f64>,
    /// The height of the messenger over the contact wire at each support, metres.
    pub heights: [f64; 2],
    /// Whether a support has a stitch wire, if the type has one.
    pub stitched: [bool; 2],
    /// The length of the stitch wire at a support, metres. None: that of the type for such a span.
    pub stitches: [Option<f64>; 2],
}

/// A span worked out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solved {
    /// Metres between the supports.
    pub length: f64,
    /// The droppers.
    pub hangers: Vec<Hanger>,
    /// The upper messenger.
    pub messenger: Vec<Point2>,
    /// The stitch wire of each support, along the span.
    pub stitch: [Vec<Point2>; 2],
    /// The most the messenger hangs under the straight line between its ends, metres.
    pub sag: f64,
    /// The halves of the stitch wires.
    pub halves: [HalfStitch; 2],
    /// The contact wire against the straight line between its ends. Empty: it is straight.
    pub contact: Vec<Point2>,
}

/// Why a span can't be worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanError {
    /// Its length isn't positive.
    Length,
    /// It has no droppers.
    Hangers,
    /// The distances of the droppers aren't its length.
    Gaps,
    /// Its messenger isn't tensioned.
    Tension,
    /// The stitch wire takes all of the tension.
    Stitch,
    /// It is less than a metre long.
    Short,
}

impl fmt::Display for SpanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "span length must be positive",
            Self::Hangers => "at least one hanger is required",
            Self::Gaps => "hanger gaps do not add up to span length",
            Self::Tension => "messenger tension must be positive",
            Self::Stitch => "Y tension must be lower than messenger tension",
            Self::Short => "span shorter than 1 m",
        })
    }
}

impl std::error::Error for SpanError {}

/// A part of a rope with one tension and one weight.
#[derive(Clone, Copy, Debug)]
struct Zone {
    end: f64,
    tension: f64,
    weight: f64,
}

/// A part of a rope between two places where something changes.
#[derive(Clone, Copy, Debug)]
struct Part {
    start: f64,
    end: f64,
    tension: f64,
    weight: f64,
    /// The load up to its start, newtons.
    carried: f64,
    height: f64,
}

/// A rope between two heights with zones of tension and weight, and loads at places.
#[derive(Clone, Debug)]
pub(super) struct Cable {
    length: f64,
    ends: [f64; 2],
    zones: Vec<Zone>,
    loads: Vec<(f64, f64)>,
    parts: Vec<Part>,
    reaction: f64,
}

impl Cable {
    pub fn new(length: f64, start: f64, end: f64) -> Self {
        Self {
            length,
            ends: [start, end],
            zones: Vec::new(),
            loads: Vec::new(),
            parts: Vec::new(),
            reaction: 0.0,
        }
    }

    /// The zones have to come one after another and cover the whole of it.
    pub fn zone(&mut self, end: f64, tension: f64, weight: f64) {
        self.zones.push(Zone { end, tension, weight });
    }

    pub fn load(&mut self, at: f64, force: f64) {
        self.loads.push((at, force));
    }

    fn zone_at(&self, x: f64) -> Zone {
        let found = self.zones.iter().find(|zone| x <= zone.end + SAME);
        let last = Zone {
            end: self.length,
            tension: 1.0,
            weight: 0.0,
        };
        found.or(self.zones.last()).copied().unwrap_or(last)
    }

    pub fn solve(&mut self) {
        self.loads.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut nodes = vec![0.0];
        nodes.extend(self.zones.iter().map(|zone| zone.end));
        nodes.extend(self.loads.iter().map(|load| load.0));
        sort_apart(&mut nodes, SAME);
        // y(L) - y(0) is the sum over the parts of the integral of (R - W(x)) / H, W(x) being the load to the left of x
        let (mut coefficient, mut constant, mut carried) = (0.0, 0.0, 0.0);
        self.parts.clear();
        for ends in nodes.windows(2) {
            let (start, end) = (ends[0], ends[1]);
            for (at, force) in &self.loads {
                if (at - start).abs() < SAME {
                    carried += force;
                }
            }
            let zone = self.zone_at(0.5 * (start + end));
            let d = end - start;
            coefficient += d / zone.tension;
            constant += (-carried * d - 0.5 * zone.weight * d * d) / zone.tension;
            self.parts.push(Part {
                start,
                end,
                tension: zone.tension,
                weight: zone.weight,
                carried,
                height: 0.0,
            });
            carried += zone.weight * d;
        }
        // y goes up, and the rope goes down where R - W > 0
        self.reaction = ((self.ends[0] - self.ends[1]) - constant) / coefficient;
        let mut y = self.ends[0];
        for part in &mut self.parts {
            part.height = y;
            y -= part.drop(self.reaction, part.end);
        }
    }

    pub fn height(&self, x: f64) -> f64 {
        let x = clamp(x, 0.0, self.length);
        let part = self.parts.iter().find(|part| x <= part.end + SAME);
        part.map_or(self.ends[1], |part| part.height - part.drop(self.reaction, x))
    }

    fn nodes(&self) -> Vec<f64> {
        let ends = self.parts.iter().map(|part| part.end);
        [0.0].into_iter().chain(ends).collect()
    }
}

impl Part {
    fn drop(&self, reaction: f64, x: f64) -> f64 {
        let d = x - self.start;
        ((reaction - self.carried) * d - 0.5 * self.weight * d * d) / self.tension
    }
}

/// Sorts places and takes out those nearer than `apart` to the one kept before.
fn sort_apart(places: &mut Vec<f64>, apart: f64) {
    places.sort_by(f64::total_cmp);
    places.dedup_by(|next, kept| (*kept - *next).abs() < apart);
}

struct Solver<'a> {
    line: &'a LineType,
    input: &'a SpanInput,
    /// Where the droppers are, and what each of them carries, newtons.
    places: Vec<(f64, f64)>,
    /// Half the length of the stitch wire of each support.
    reach: [f64; 2],
    weight: f64,
}

impl Solver<'_> {
    fn on_start(&self, x: f64) -> bool {
        self.reach[0] > 0.0 && x < self.reach[0] - SAME
    }

    fn on_end(&self, x: f64) -> bool {
        self.reach[1] > 0.0 && x > self.input.length - self.reach[1] + SAME
    }

    fn place_hangers(&mut self) {
        let gaps = &self.input.gaps;
        let mut x = 0.0;
        let places: Vec<f64> = gaps[..gaps.len() - 1]
            .iter()
            .map(|gap| {
                x += gap;
                x
            })
            .collect();
        // each carries the contact wire to the middle of the gaps beside it, and itself
        let weight = self.line.contact.mass * self.line.contacts as f64 * GRAVITY;
        let count = places.len();
        self.places = (0..count)
            .map(|index| {
                let x = places[index];
                let left = if index == 0 {
                    0.0
                } else {
                    0.5 * (places[index - 1] + x)
                };
                let right = match places.get(index + 1) {
                    Some(next) => 0.5 * (x + next),
                    None => self.input.length,
                };
                (x, weight * (right - left) + self.line.hanger_mass * GRAVITY)
            })
            .collect();
    }

    fn find_reach(&mut self) {
        let typical = self.line.stitch_length(self.input.length);
        for end in 0..2 {
            let length = self.input.stitches[end].unwrap_or(typical);
            let there =
                self.input.stitched[end] && length < self.input.length && self.line.stitch_tension > 0.0;
            self.reach[end] = if there { 0.5 * length } else { 0.0 };
        }
    }

    fn messenger(&self) -> Result<Cable, SpanError> {
        let length = self.input.length;
        let mut cable = Cable::new(length, self.input.heights[0], self.input.heights[1]);
        let line = self.line;
        let full = line.messenger.mass * GRAVITY * line.messengers as f64;
        let [start, end] = self.reach;
        if start > 0.0 || end > 0.0 {
            // under the stitch wire the messenger has its tension less that of the stitch wire, and of two messengers only the
            // upper one is there
            let tension = line.messenger_tension - line.stitch_tension;
            if tension <= 0.0 {
                return Err(SpanError::Stitch);
            }
            let weight = if line.messengers > 1 {
                line.messenger.mass * GRAVITY
            } else {
                full
            };
            // what the end of each stitch wire hangs on the messenger
            let mut forces = [0.0; 2];
            for (x, load) in &self.places {
                if self.on_start(*x) {
                    forces[0] += load;
                }
                if self.on_end(*x) {
                    forces[1] += load;
                }
            }
            forces[0] += self.weight * start;
            forces[1] += self.weight * end;
            if start > 0.0 {
                cable.zone(start, tension, weight);
            }
            cable.zone(length - end, line.messenger_tension, full);
            if end > 0.0 {
                cable.zone(length, tension, weight);
            }
            if start > 0.0 {
                cable.load(start, forces[0]);
            }
            if end > 0.0 {
                cable.load(length - end, forces[1]);
            }
        } else {
            cable.zone(length, line.messenger_tension, full);
        }
        for (x, load) in &self.places {
            if !self.on_start(*x) && !self.on_end(*x) {
                cable.load(*x, *load);
            }
        }
        cable.solve();
        Ok(cable)
    }

    /// The droppers on a stitch wire, from its support on.
    fn stitch_loads(&self, end: usize) -> Vec<(f64, f64)> {
        let on = |x: f64| {
            if end == 0 {
                self.on_start(x)
            } else {
                self.on_end(x)
            }
        };
        let places = self.places.iter().filter(|(x, _)| on(*x));
        places
            .map(|(x, load)| (if end == 0 { *x } else { self.input.length - x }, *load))
            .collect()
    }

    /// The stitch wire from its support, where it is level as if the next span were a mirror of this one, to its clamp.
    fn stitch(&self, end: usize, messenger: &Cable) -> Vec<Point2> {
        let reach = self.reach[end];
        if reach <= 0.0 {
            return Vec::new();
        }
        let length = self.input.length;
        let mut loads = self.stitch_loads(end);
        loads.sort_by(|a, b| a.0.total_cmp(&b.0));
        let clamp = if end == 0 { reach } else { length - reach };
        let mut stations = vec![0.0, reach];
        stations.extend(loads.iter().map(|load| load.0));
        sort_apart(&mut stations, SAME);
        let mut heights = vec![messenger.height(clamp) - self.line.stitch_drop; stations.len()];
        for index in (1..stations.len()).rev() {
            let (s0, s1) = (stations[index - 1], stations[index]);
            let carried = loads.iter().filter(|load| load.0 <= s0 + SAME);
            let carried: f64 = carried.fold(0.0, |sum, load| sum + load.1);
            let rise =
                (0.5 * self.weight * (s1 * s1 - s0 * s0) + carried * (s1 - s0)) / self.line.stitch_tension;
            heights[index - 1] = heights[index] - rise;
        }
        along(end, length, stations.into_iter().zip(heights))
    }

    fn solve(mut self, step: f64) -> Result<Solved, SpanError> {
        self.place_hangers();
        self.find_reach();
        let messenger = self.messenger()?;
        let length = self.input.length;
        let stitch = [0, 1].map(|end| self.stitch(end, &messenger));
        let halves = [0, 1].map(|end| {
            let reach = self.reach[end];
            if reach <= 0.0 {
                return HalfStitch::default();
            }
            let clamp = if end == 0 { reach } else { length - reach };
            HalfStitch {
                reach,
                junction: messenger.height(clamp) - self.line.stitch_drop,
                loads: self.stitch_loads(end),
            }
        });
        let on_stitch = |points: &[Point2], x: f64| {
            let point = points.iter().find(|point| (point.x - x).abs() < 1e-6);
            point.map_or(0.0, |point| point.y) - self.line.stitch_hanger_drop
        };
        let hangers = self.places.iter().map(|(x, _)| {
            let (length, on) = if self.on_start(*x) {
                (on_stitch(&stitch[0], *x), true)
            } else if self.on_end(*x) {
                (on_stitch(&stitch[1], *x), true)
            } else {
                (messenger.height(*x) - self.line.stack, false)
            };
            Hanger {
                x: *x,
                length,
                on_stitch: on,
            }
        });
        let mut solved = Solved {
            length,
            hangers: hangers.collect(),
            stitch: stitch.clone(),
            halves,
            ..Solved::default()
        };
        let mut nodes = messenger.nodes();
        let step = step.max(0.1).max(length / MOST_POINTS);
        let mut x = step;
        while x < length {
            nodes.push(x);
            x += step;
        }
        sort_apart(&mut nodes, 1e-6);
        let [start, end] = self.input.heights;
        for x in nodes {
            let y = messenger.height(x);
            solved.messenger.push(Point2 { x, y });
            solved.sag = solved.sag.max(start + (end - start) * x / length - y);
        }
        Ok(solved)
    }
}

/// Points told from a support as points along the span.
fn along(end: usize, length: f64, points: impl DoubleEndedIterator<Item = (f64, f64)>) -> Vec<Point2> {
    if end == 0 {
        points.map(|(x, y)| Point2 { x, y }).collect()
    } else {
        points.rev().map(|(x, y)| Point2 { x: length - x, y }).collect()
    }
}

/// Works out a span with droppers, its messenger with a point every `step` metres. The stitch wires are worked out as if the span
/// beyond each support were a mirror of this one, see [`join_stitch`].
pub fn solve_span(line: &LineType, input: &SpanInput, step: f64) -> Result<Solved, SpanError> {
    if input.length <= 0.0 || !input.length.is_finite() {
        return Err(SpanError::Length);
    }
    if input.gaps.len() < 2 {
        return Err(SpanError::Hangers);
    }
    if (input.gaps.iter().sum::<f64>() - input.length).abs() > 0.01 {
        return Err(SpanError::Gaps);
    }
    if line.messenger_tension <= 0.0 {
        return Err(SpanError::Tension);
    }
    let solver = Solver {
        line,
        input,
        places: Vec::new(),
        reach: [0.0; 2],
        weight: line.stitch.mass * GRAVITY,
    };
    solver.solve(step)
}

/// Works out a span without droppers, that to an anchor: every wire hangs by itself.
pub fn solve_free_span(
    line: &LineType,
    length: f64,
    heights: [f64; 2],
    step: f64,
) -> Result<Solved, SpanError> {
    if length <= 0.0 || !length.is_finite() {
        return Err(SpanError::Length);
    }
    if line.messenger_tension <= 0.0 {
        return Err(SpanError::Tension);
    }
    let [start, end] = heights;
    let mut messenger = Cable::new(length, start, end);
    messenger.zone(
        length,
        line.messenger_tension,
        line.messenger.mass * GRAVITY * line.messengers as f64,
    );
    messenger.solve();
    let pieces = clamp((length / step.max(0.5)).ceil(), 1.0, MOST_POINTS) as u32;
    let places = || (0..=pieces).map(|piece| length * f64::from(piece) / f64::from(pieces));
    let mut solved = Solved {
        length,
        ..Solved::default()
    };
    for x in places() {
        let y = messenger.height(x);
        solved.messenger.push(Point2 { x, y });
        solved.sag = solved.sag.max(start + (end - start) * x / length - y);
    }
    if line.contact_tension > 0.0 {
        let mut contact = Cable::new(length, 0.0, 0.0);
        contact.zone(
            length,
            line.contact_tension,
            line.contact.mass * GRAVITY * line.contacts as f64,
        );
        contact.solve();
        solved.contact = places()
            .map(|x| Point2 {
                x,
                y: contact.height(x),
            })
            .collect();
    }
    Ok(solved)
}

/// Works out the stitch wire of a support (0 the first one, 1 the last one) as one rope from its clamp in this span to that in the
/// next one. Both spans get the same height at the support, so the halves meet.
pub fn join_stitch(line: &LineType, span: &mut Solved, end: usize, beyond: &HalfStitch) {
    let mine = &span.halves[end];
    if mine.reach <= 0.0 || beyond.reach <= 0.0 || line.stitch_tension <= 0.0 {
        return;
    }
    let total = mine.reach + beyond.reach;
    let mut rope = Cable::new(total, mine.junction, beyond.junction);
    rope.zone(total, line.stitch_tension, line.stitch.mass * GRAVITY);
    for (at, force) in &mine.loads {
        rope.load(mine.reach - at, *force);
    }
    for (at, force) in &beyond.loads {
        rope.load(mine.reach + at, *force);
    }
    rope.solve();
    let mut stations = vec![0.0, mine.reach];
    stations.extend(mine.loads.iter().map(|load| load.0));
    sort_apart(&mut stations, SAME);
    let places = stations.into_iter().map(|s| (s, rope.height(mine.reach - s)));
    let points = along(end, span.length, places);
    for hanger in span.hangers.iter_mut().filter(|hanger| hanger.on_stitch) {
        if let Some(point) = points.iter().find(|point| (point.x - hanger.x).abs() < 1e-6) {
            hanger.length = point.y - line.stitch_hanger_drop;
        }
    }
    span.stitch[end] = points;
}
