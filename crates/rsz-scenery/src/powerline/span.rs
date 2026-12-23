// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_span.cpp, world/powerline_line.cpp
//! How a conductor hangs.
//!
//! Its stress at a temperature follows from the state the maker gives by the equation of state of overhead lines; it then hangs in
//! a catenary.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use serde::{Deserialize, Serialize};

use crate::Vertex;

const GRAVITY: f64 = 9.80665;
/// Two points nearer than that, as seen from above, are on one pole.
const SHORTEST: f64 = 0.1;
/// Beyond that a rope would hang many times lower than its span is long.
const STEEPEST: f64 = 50.0;
/// The most points of a span.
const MOST_POINTS: usize = 10_000;

/// A conductor, in SI units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conductor {
    /// What it is called.
    pub code: String,
    /// The diameter of the whole rope, metres.
    pub diameter: f64,
    /// Kilograms for each metre.
    pub mass: f64,
    /// Its cores.
    pub cores: u32,
    /// The cross-section of a core, square metres.
    pub section: f64,
    /// The modulus of elasticity, pascals.
    pub modulus: f64,
    /// How much longer it gets for each degree.
    pub expansion: f64,
    /// The stress it is strung with, pascals.
    pub stress: f64,
    /// At this temperature, degrees Celsius.
    pub temperature: f64,
    /// And with this load, as a multiple of its own weight: more than 1 with ice.
    pub load: f64,
}

impl Default for Conductor {
    fn default() -> Self {
        Self {
            code: String::new(),
            diameter: 0.0,
            mass: 0.0,
            cores: 1,
            section: 0.0,
            modulus: 0.0,
            expansion: 0.0,
            stress: 0.0,
            temperature: 0.0,
            load: 1.0,
        }
    }
}

/// The distance as seen from above.
pub(super) fn level(from: DVec3, to: DVec3) -> f64 {
    DVec2::new(to.x - from.x, to.z - from.z).length()
}

/// The length of the span a tension section behaves as.
pub(super) fn ruling(lengths: &[f64]) -> Option<f64> {
    let lengths = lengths.iter().filter(|length| **length >= SHORTEST);
    let sums = lengths.fold((0.0, 0.0), |(cubes, sum), length| {
        (cubes + length * length * length, sum + length)
    });
    (sums.1 > 0.0).then(|| (sums.0 / sums.1).sqrt())
}

/// The positive root of s^3 - a s^2 - k = 0, by the method of Newton from above.
fn stress_root(a: f64, k: f64) -> f64 {
    let mut stress = a.max(0.0) + math::cbrt(k);
    for _ in 0..100 {
        let value = stress * stress * (stress - a) - k;
        let slope = stress * (3.0 * stress - 2.0 * a);
        if slope <= 0.0 {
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

impl Conductor {
    pub(super) fn is_whole(&self) -> bool {
        let numbers = [
            self.diameter,
            self.mass,
            self.section,
            self.modulus,
            self.expansion,
            self.stress,
            self.load,
        ];
        self.cores > 0 && numbers.iter().all(|number| *number > 0.0)
    }

    /// The weight of a metre over the cross-section which carries it.
    fn specific_weight(&self, load: f64) -> f64 {
        self.mass * GRAVITY * load / (self.section * f64::from(self.cores))
    }

    /// The horizontal stress in a span of this length at a temperature, pascals. `load` is a multiple of its own weight, 1
    /// without ice.
    pub fn stress_at(&self, length: f64, temperature: f64, load: f64) -> f64 {
        if self.section <= 0.0 || self.cores == 0 || self.stress <= 0.0 || length <= 0.0 {
            return self.stress;
        }
        let then = self.specific_weight(self.load) * length;
        let now = self.specific_weight(load) * length;
        let a = self.stress
            - self.modulus * then * then / (24.0 * self.stress * self.stress)
            - self.expansion * self.modulus * (temperature - self.temperature);
        stress_root(a, self.modulus * now * now / 24.0)
    }

    /// The parameter of the catenary it hangs in at a stress, metres: the horizontal pull over the weight of a metre.
    pub fn parameter(&self, stress: f64) -> f64 {
        stress / self.specific_weight(1.0)
    }

    pub(super) fn hang(&self, from: DVec3, to: DVec3, stress: f64, count: usize) -> Vec<DVec3> {
        let length = level(from, to);
        if length < SHORTEST {
            return Vec::new();
        }
        let way = DVec2::new(to.x - from.x, to.z - from.z) / length;
        span_curve(length, to.y - from.y, self.parameter(stress), count)
            .into_iter()
            .map(|point| {
                DVec3::new(
                    from.x + way.x * point.x,
                    from.y + point.y,
                    from.z + way.y * point.x,
                )
            })
            .collect()
    }
}

/// A catenary between two supports: how far along the span and how high above the first support, for so many points. The second
/// support is `rise` higher. Empty for a span which doesn't hang.
pub fn span_curve(length: f64, rise: f64, parameter: f64, count: usize) -> Vec<DVec2> {
    let hangs = [length, rise, parameter].iter().all(|number| number.is_finite())
        && length > 0.0
        && parameter > 0.0
        && length / (2.0 * parameter) <= STEEPEST;
    if !hangs {
        return Vec::new();
    }
    let count = count.clamp(2, MOST_POINTS);
    // the lowest point may lie past a support
    let slant = rise / (2.0 * parameter * math::sinh(length / (2.0 * parameter)));
    let vertex = 0.5 * length - parameter * asinh(slant);
    let start = math::cosh(vertex / parameter);
    let mut points: Vec<DVec2> = (0..count)
        .map(|index| {
            let along = length * index as f64 / (count - 1) as f64;
            DVec2::new(
                along,
                parameter * (math::cosh((along - vertex) / parameter) - start),
            )
        })
        .collect();
    if let Some(last) = points.last_mut() {
        last.y = rise;
    }
    if points.iter().all(|point| point.is_finite()) {
        points
    } else {
        Vec::new()
    }
}

fn asinh(x: f64) -> f64 {
    let size = x.abs();
    // exact for small values too, where the sum under the logarithm would lose them
    let grown = size + size * size / (1.0 + (1.0 + size * size).sqrt());
    let value = if grown < 1e-4 {
        grown - grown * grown / 2.0 + grown * grown * grown / 3.0
    } else {
        math::ln(1.0 + grown)
    };
    value.copysign(x)
}

/// The surface of a hanging conductor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tube {
    /// What the vertices are relative to, in the world: the first point.
    pub origin: DVec3,
    /// Three for each triangle, counterclockwise as seen from outside. The texture goes round the conductor once, and along it
    /// in metres.
    pub vertices: Vec<Vertex>,
}

/// Makes a tube along the points of a span, with so many sides, three at least.
pub fn tube(points: &[DVec3], diameter: f64, sides: usize) -> Tube {
    let (Some(&origin), Some(&end)) = (points.first(), points.last()) else {
        return Tube::default();
    };
    let sides = sides.clamp(3, 64);
    if points.len() < 2 || diameter <= 0.0 {
        return Tube::default();
    }
    let length = level(origin, end);
    let last = points.len() - 1;
    let ring = |index: usize| -> Vec<Vertex> {
        let tangent =
            (points[(index + 1).min(last)] - points[index.saturating_sub(1)]).normalize_or(DVec3::X);
        let side = tangent.cross(DVec3::Y).normalize_or(DVec3::X);
        let rise = side.cross(tangent).normalize_or(DVec3::Y);
        (0..=sides)
            .map(|corner| {
                let around = corner as f64 / sides as f64;
                let angle = std::f64::consts::TAU * around;
                let normal = side * math::cos(angle) + rise * math::sin(angle);
                Vertex {
                    position: (points[index] - origin + normal * (0.5 * diameter))
                        .as_vec3()
                        .to_array(),
                    normal: normal.as_vec3().to_array(),
                    uv: [around as f32, (length * index as f64 / last as f64) as f32],
                }
            })
            .collect()
    };
    let mut vertices = Vec::with_capacity(last * sides * 6);
    let mut before = ring(0);
    for index in 1..=last {
        let next = ring(index);
        for corner in 0..sides {
            let [a, b] = [before[corner], before[corner + 1]];
            let [c, d] = [next[corner], next[corner + 1]];
            vertices.extend([a, c, d, a, d, b]);
        }
        before = next;
    }
    Tube { origin, vertices }
}
