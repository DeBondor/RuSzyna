// SPDX-License-Identifier: MPL-2.0
//! Arithmetic in single precision, as the original has it.
//!
//! The comparisons are those of the C++ standard library, whose results the weather depends on: they let a NaN in the first
//! argument through and keep the first of two equal values. The elementary functions are those of [`rsz_core::math`],
//! rounded to single precision: the same bits on every machine, and nearly always the ones the C library gives.

use rsz_core::math;

/// `std::min(a, b)`.
pub(crate) fn min(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `std::max(a, b)`.
pub(crate) fn max(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// `std::clamp(value, low, high)`.
pub(crate) fn clamp(value: f32, low: f32, high: f32) -> f32 {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// `std::clamp(value, 0, 1)`.
pub(crate) fn unit(value: f32) -> f32 {
    clamp(value, 0.0, 1.0)
}

macro_rules! single {
    ($($name:ident),*) => {
        $(pub(crate) fn $name(x: f32) -> f32 { math::$name(f64::from(x)) as f32 })*
    };
}

single!(exp, ln, sin, cos, atan);

/// `std::pow(x, y)`.
pub(crate) fn pow(x: f32, y: f32) -> f32 {
    math::pow(f64::from(x), f64::from(y)) as f32
}

/// `glm::length` of a vector of two.
pub(crate) fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

#[cfg(test)]
pub(crate) mod testing {
    /// The comparison of doctest's `Approx` with a tolerance of its own.
    #[track_caller]
    pub fn approx_eps(actual: f64, expected: f64, epsilon: f64) {
        assert!(
            (actual - expected).abs() < epsilon * (1.0 + actual.abs().max(expected.abs())),
            "{actual} is not {expected} within {epsilon}"
        );
    }

    /// The same with the tolerance doctest has by default.
    #[track_caller]
    pub fn approx(actual: impl Into<f64>, expected: f64) {
        approx_eps(actual.into(), expected, f64::from(f32::EPSILON) * 100.0);
    }
}
