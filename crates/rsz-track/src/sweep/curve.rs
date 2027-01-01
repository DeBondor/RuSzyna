// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.cpp (sample_piece, gauge_along, rebuild_samples, frame_at)
//! The curve the copies follow, walked by the distance along it in the plan.

use rsz_core::glam::DVec3;
use rsz_scenery::Stretch;

use super::definition::SweepDefinition;
use super::gauge::{self, Gauge, RAIL_HEIGHT};
use super::neighbours::{Neighbours, turned};

/// Metres along the curve between the samples.
pub(super) const SPACING: f64 = 0.5;

/// A point of the curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sample {
    /// How far along the curve it is in the plan, metres.
    pub station: f64,
    pub position: DVec3,
    pub tangent: DVec3,
    /// Degrees.
    pub roll: f64,
    pub gauge: Gauge,
}

/// A point of the curve with the directions the copies are laid by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepFrame {
    /// In the world.
    pub position: DVec3,
    /// Along the curve.
    pub forward: DVec3,
    /// What the original calls its left: `(-forward.z, 0, forward.x)`.
    pub left: DVec3,
    /// Up.
    pub up: DVec3,
    /// The cant of the curve there, degrees.
    pub roll: f64,
    /// The structure gauge there.
    pub gauge: Gauge,
}

/// The direction in the plan, +z for none.
pub(super) fn in_plan(vector: DVec3) -> DVec3 {
    let flat = vector.with_y(0.0);
    let length = flat.length();
    if length > 1e-9 { flat / length } else { DVec3::Z }
}

pub(super) fn plan_distance(a: DVec3, b: DVec3) -> f64 {
    (b - a).with_y(0.0).length()
}

fn mix(a: DVec3, b: DVec3, share: f64) -> DVec3 {
    a * (1.0 - share) + b * share
}

fn unit_or(vector: DVec3, other: DVec3) -> DVec3 {
    let length = vector.length();
    if length > 1e-9 { vector / length } else { other }
}

/// The left of a direction.
pub(super) fn left_of(forward: DVec3) -> DVec3 {
    unit_or(DVec3::new(-forward.z, 0.0, forward.x), DVec3::NEG_X)
}

/// The four points of a path.
pub(super) struct Cubic([DVec3; 4]);

impl Cubic {
    pub fn new(piece: &Stretch) -> Self {
        let (start, end) = (piece.start, piece.end);
        if piece.control1 == DVec3::ZERO && piece.control2 == DVec3::ZERO {
            Self([start, mix(start, end, 1.0 / 3.0), mix(start, end, 2.0 / 3.0), end])
        } else {
            Self([start, start + piece.control1, end + piece.control2, end])
        }
    }

    pub fn point(&self, t: f64) -> DVec3 {
        let [a, b, c, d] = self.0;
        let u = 1.0 - t;
        a * (u * u * u) + b * (3.0 * u * u * t) + c * (3.0 * u * t * t) + d * (t * t * t)
    }

    pub fn direction(&self, t: f64) -> DVec3 {
        let [a, b, c, d] = self.0;
        let u = 1.0 - t;
        (b - a) * (3.0 * u * u) + (c - b) * (6.0 * u * t) + (d - c) * (3.0 * t * t)
    }
}

/// Adds the points of a piece after those there are.
pub(super) fn sample(piece: &Stretch, samples: &mut Vec<Sample>, station: &mut f64) {
    let curve = Cubic::new(piece);
    let count = ((plan_distance(piece.start, piece.end) / SPACING) as i32).clamp(4, 4000);
    for k in i32::from(!samples.is_empty())..=count {
        let t = f64::from(k) / f64::from(count);
        let position = curve.point(t);
        if let Some(last) = samples.last() {
            *station += plan_distance(last.position, position);
        }
        let [from, to] = piece.roll.map(f64::from);
        samples.push(Sample {
            station: *station,
            position,
            tangent: unit_or(curve.direction(t), DVec3::Z),
            roll: from + (to - from) * t,
            gauge: Gauge::default(),
        });
    }
}

/// The length of a piece in the plan, as the samples measure it.
pub(super) fn piece_length(piece: &Stretch) -> f64 {
    let (mut samples, mut station) = (Vec::new(), 0.0);
    sample(piece, &mut samples, &mut station);
    station
}

/// Works out how the gauge widens along the samples.
pub(super) fn gauge_along(samples: &mut [Sample]) {
    if samples.len() < 3 {
        return;
    }
    let chainage: Vec<f64> = samples.iter().map(|sample| sample.station).collect();
    let cant: Vec<f64> = (samples.iter())
        .map(|sample| 1.5 * sample.roll.to_radians().sin().abs())
        .collect();
    let curvature: Vec<f64> = (0..samples.len())
        .map(|index| {
            let before = &samples[index.saturating_sub(1)];
            let after = &samples[(index + 1).min(samples.len() - 1)];
            let (a, b) = (before.tangent.with_y(0.0), after.tangent.with_y(0.0));
            let span = after.station - before.station;
            if span > 1e-9 && a.length() > 1e-9 && b.length() > 1e-9 {
                (a.x * b.z - a.z * b.x).atan2(a.dot(b)) / span
            } else {
                0.0
            }
        })
        .collect();
    for (sample, gauge) in samples.iter_mut().zip(gauge::along(&chainage, &curvature, &cant)) {
        sample.gauge = gauge;
    }
}

/// A model laid along a curve, with the curve worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct Sweep {
    pub(super) definition: SweepDefinition,
    samples: Vec<Sample>,
    /// How far along the line the copies stand on each sample is, metres.
    distances: Vec<f64>,
    /// Tracks are raised on a cant: [`crate::Settings::raise_cant`].
    raise_cant: bool,
}

impl Sweep {
    /// Lays the curve. Where its gaps are to be filled is up to [`Neighbours::bridge`].
    pub fn new(definition: SweepDefinition, neighbours: &Neighbours, raise_cant: bool) -> Self {
        let mut sweep = Self {
            samples: Vec::new(),
            distances: Vec::new(),
            raise_cant,
            definition,
        };
        let pieces = &sweep.definition.pieces;
        let (mut before, mut after) = (Vec::new(), Vec::new());
        if let (true, Some(first), Some(last)) =
            (sweep.definition.is_set_back(), pieces.first(), pieces.last())
        {
            before = neighbours.beyond(&turned(first), pieces);
            after = neighbours.beyond(last, pieces);
        }
        let (mut samples, mut station) = (Vec::new(), 0.0);
        for piece in before.iter().rev() {
            sample(&turned(piece), &mut samples, &mut station);
        }
        let head = station;
        let first = samples.len().saturating_sub(1);
        for piece in pieces {
            sample(piece, &mut samples, &mut station);
        }
        let last = samples.len();
        for piece in &after {
            sample(piece, &mut samples, &mut station);
        }
        gauge_along(&mut samples);
        if sweep.definition.is_set_back() {
            neighbours.beside_switches(&sweep.definition, &mut samples);
        }
        // what is beyond the ends only leads the gauge in, the copies stay on the pieces
        samples.truncate(last);
        samples.drain(..first.min(last));
        for sample in &mut samples {
            sample.station -= head;
        }
        let mut previous = DVec3::ZERO;
        for sample in &samples {
            let aside = sweep.definition.lateral + sweep.setback(&sample.gauge);
            let point = sample.position + left_of(sample.tangent) * aside;
            let distance =
                (sweep.distances.last()).map_or(0.0, |last| last + plan_distance(previous, point).max(1e-6));
            sweep.distances.push(distance);
            previous = point;
        }
        sweep.samples = samples;
        sweep
    }

    /// What the scenery says of it.
    pub fn definition(&self) -> &SweepDefinition {
        &self.definition
    }

    /// The length of the curve in the plan, metres.
    pub fn length(&self) -> f64 {
        self.samples.last().map_or(0.0, |sample| sample.station)
    }

    /// Where the copies begin and end, metres along the curve.
    pub fn range(&self) -> [f64; 2] {
        let from = self.definition.from;
        let to = self.definition.to;
        [from, if to < 0.0 { self.length() } else { to.max(from) }]
    }

    /// The box around the curve, in the world. What is laid may stand some way beside it.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let points = self
            .samples
            .iter()
            .map(|sample| (sample.position, sample.position));
        points.reduce(|(low, high), (point, _)| (low.min(point), high.max(point)))
    }

    pub(super) fn has_curve(&self) -> bool {
        self.samples.len() > 1
    }

    /// From the values of one table to those of another, going on past the ends as far.
    fn between(&self, at: f64, from: impl Fn(usize) -> f64, to: impl Fn(usize) -> f64) -> f64 {
        let count = self.samples.len();
        if count < 2 {
            return at;
        }
        for (end, past) in [(0, at <= from(0)), (count - 1, at >= from(count - 1))] {
            if past {
                return to(end) + at - from(end);
            }
        }
        // both tables rise
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = low.midpoint(high);
            if from(middle) <= at {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let after = low.clamp(1, count - 1);
        let before = after - 1;
        let span = from(after) - from(before);
        let share = if span > 1e-12 {
            (at - from(before)) / span
        } else {
            0.0
        };
        to(before) + (to(after) - to(before)) * share
    }

    /// How far along the line the copies stand on a point of the curve is.
    pub(super) fn distance_at(&self, station: f64) -> f64 {
        self.between(station, |at| self.samples[at].station, |at| self.distances[at])
    }

    /// The other way round.
    pub(super) fn station_at(&self, distance: f64) -> f64 {
        self.between(distance, |at| self.distances[at], |at| self.samples[at].station)
    }

    /// The height of the edge of what is laid over the heads of the rails.
    fn edge_height(&self) -> f64 {
        (self.definition.height - RAIL_HEIGHT).max(0.0)
    }

    /// How much farther from the curve the copies are for the gauge, metres to its left.
    pub(super) fn setback(&self, gauge: &Gauge) -> f64 {
        if !self.definition.is_set_back() {
            return 0.0;
        }
        let widening = widened(gauge, self.definition.side(), self.edge_height());
        if self.definition.lateral >= 0.0 {
            widening
        } else {
            -widening
        }
    }

    /// How high the head of the rail on the side of the offset is over the points of the track, less the height of the rail.
    fn rail_head(&self, roll: f64, lateral: f64) -> f64 {
        let sine = roll.to_radians().sin();
        let raise = if self.raise_cant { 0.75 * sine.abs() } else { 0.0 };
        if lateral == 0.0 {
            raise
        } else {
            raise - lateral.signum() * 0.75 * sine
        }
    }

    /// How high the copies stand over the points of the curve, less the height of the rail, metres.
    pub(super) fn rise(&self, at: &SweepFrame) -> f64 {
        let own = &self.definition;
        if own.tilt {
            return self.rail_head(at.roll, 0.0);
        }
        if !own.platform {
            return self.rail_head(at.roll, own.lateral);
        }
        // PKP PLK ST-T2 table 3: H = Hi + D/2 -+ D (XB + dbS) / 1500 over the lower rail, with the cant D of the gauge, which changes
        // ahead of the ramp as the platform has to. Taken as the turn of the edge with the plane of the rail heads
        let cant = at.gauge.cant[own.side()];
        let lower = self.rail_head(at.roll, 0.0) - 0.75 * at.roll.to_radians().sin().abs();
        let edge = self.edge_height();
        let slope = (cant / 1.5).clamp(-0.5, 0.5);
        let level = (1.0 - slope * slope).sqrt();
        let across = own.lateral.abs() + self.setback(&at.gauge).abs();
        lower + 0.5 * cant.abs() - (across - edge * slope) * slope / level + edge * (level - 1.0)
    }

    /// The point so far along the curve. Beyond the ends it goes on straight.
    pub fn frame_at(&self, station: f64) -> SweepFrame {
        let (Some(first), Some(last)) = (self.samples.first(), self.samples.last()) else {
            return SweepFrame {
                position: DVec3::ZERO,
                forward: DVec3::Z,
                left: DVec3::NEG_X,
                up: DVec3::Y,
                roll: 0.0,
                gauge: Gauge::default(),
            };
        };
        let found = self.samples.partition_point(|sample| sample.station <= station);
        let after = &self.samples[found.min(self.samples.len() - 1)];
        let before = &self.samples[found.min(self.samples.len() - 1).saturating_sub(1)];
        let span = after.station - before.station;
        let share = if span > 1e-9 {
            ((station - before.station) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let position = if station < first.station {
            first.position + first.tangent * (station - first.station)
        } else if station > last.station {
            last.position + last.tangent * (station - last.station)
        } else {
            mix(before.position, after.position, share)
        };
        let forward = unit_or(mix(before.tangent, after.tangent, share), DVec3::Z);
        let mut left = left_of(forward);
        let mut up = left.cross(forward).normalize_or(DVec3::Y);
        let between = |a: f64, b: f64| a + (b - a) * share;
        let roll = between(before.roll, after.roll);
        let pair = |a: [f64; 2], b: [f64; 2]| [between(a[0], b[0]), between(a[1], b[1])];
        if self.definition.tilt {
            let (sin, cos) = roll.to_radians().sin_cos();
            (left, up) = (left * cos - up * sin, up * cos + left * sin);
        }
        SweepFrame {
            position,
            forward,
            left,
            up,
            roll,
            gauge: Gauge {
                widening: pair(before.gauge.widening, after.gauge.widening),
                cant: pair(before.gauge.cant, after.gauge.cant),
            },
        }
    }
}

/// How much wider the gauge is on a side at the height of the edge, with the cant.
pub(super) fn widened(gauge: &Gauge, side: usize, edge_height: f64) -> f64 {
    gauge.widening[side] + gauge.cant[side].max(0.0) * edge_height / 1.5
}
