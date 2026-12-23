// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_span.cpp
//! How a conductor hangs in a span.
//!
//! Its stress at a temperature follows from that of its reference state by the change of state equation of overhead lines,
//! `s2 - E (g2 a)^2 / (24 s2^2) = s1 - E (g1 a)^2 / (24 s1^2) - alpha E (t2 - t1)`, and it hangs in a catenary of the parameter
//! `s / g`.

use rsz_core::math;

use super::Conductor;

/// The most half a span may be against the parameter of its catenary: steeper ones make no line, and no numbers.
const STEEPEST: f64 = 50.0;

/// The positive root of `s^3 - a s^2 - k = 0`, `k` not below zero: by Newton's method from past it.
pub(in crate::catenary) fn state_root(a: f64, k: f64) -> f64 {
    let mut stress = a.max(0.0) + math::cbrt(k);
    for _ in 0..100 {
        let value = stress * stress * (stress - a) - k;
        let slope = stress * (3.0 * stress - 2.0 * a);
        if slope <= 0.0 || slope.is_nan() {
            break;
        }
        let next = stress - value / slope;
        if (next - stress).abs() <= 1e-9 * stress {
            return next;
        }
        stress = next;
    }
    stress
}

/// The level stress of a conductor in a span of a length, metres, at a temperature, degrees, pascals. `load` scales its weight: more
/// than 1 with ice.
pub fn stress_at(wire: &Conductor, length: f64, temperature: f64, load: f64) -> f64 {
    if wire.loaded_area() <= 0.0 || wire.stress <= 0.0 || length <= 0.0 {
        return wire.stress;
    }
    let weight = |load: f64| wire.specific_weight(load) * length;
    let (then, now) = (weight(wire.reference_load), weight(load));
    let reference = wire.stress;
    let warmer = wire.expansion * wire.modulus * (temperature - wire.temperature);
    let a = reference - wire.modulus * then * then / (24.0 * reference * reference) - warmer;
    state_root(a, wire.modulus * now * now / 24.0)
}

/// The span a section of spans behaves as, which has one stress in all of them, metres: `sqrt(sum a^3 / sum a)`.
pub fn ruling_span(lengths: &[f64]) -> Option<f64> {
    if lengths.is_empty() || !lengths.iter().all(|length| length.is_finite() && *length > 0.0) {
        return None;
    }
    let cubes: f64 = lengths.iter().map(|length| length * length * length).sum();
    Some((cubes / lengths.iter().sum::<f64>()).sqrt())
}

/// The parameter of the catenary a conductor hangs in at a stress, metres.
pub fn catenary_parameter(wire: &Conductor, stress: f64, load: f64) -> f64 {
    stress / wire.specific_weight(load)
}

/// A point of a span: metres along it, and over the height of its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpanPoint {
    /// Along the span.
    pub along: f64,
    /// Over its start.
    pub up: f64,
}

/// The points of a conductor in a level length with its end so much higher than its start, metres. Empty for one which can't hang.
pub fn span_curve(length: f64, rise: f64, parameter: f64, samples: usize) -> Vec<SpanPoint> {
    let good = [length, rise, parameter].iter().all(|value| value.is_finite())
        && length > 0.0
        && parameter > 0.0
        && length / (2.0 * parameter) <= STEEPEST;
    if !good {
        return Vec::new();
    }
    let count = samples.clamp(2, 10_000);
    let half = math::sinh(length / (2.0 * parameter));
    // the lowest point may be past a support
    let vertex = 0.5 * length - parameter * asinh(rise / (2.0 * parameter * half));
    let start = math::cosh(vertex / parameter);
    let point = |index: usize| {
        let along = length * index as f64 / (count - 1) as f64;
        SpanPoint {
            along,
            up: parameter * (math::cosh((along - vertex) / parameter) - start),
        }
    };
    let mut points: Vec<SpanPoint> = (0..count).map(point).collect();
    points[count - 1].up = rise;
    if points.iter().any(|point| !point.up.is_finite()) {
        points.clear();
    }
    points
}

fn asinh(x: f64) -> f64 {
    let size = x.abs();
    // past that the square is out of range, and the 1 under the root doesn't count
    let value = if size > 1e150 {
        math::ln(size) + std::f64::consts::LN_2
    } else {
        math::ln(size + (size * size + 1.0).sqrt())
    };
    value.copysign(x)
}

/// How much lower than the straight line between its ends a conductor is in the middle, metres.
pub fn mid_sag(length: f64, rise: f64, parameter: f64) -> Option<f64> {
    let curve = span_curve(length, rise, parameter, 3);
    Some(0.5 * rise - curve.get(1)?.up)
}
