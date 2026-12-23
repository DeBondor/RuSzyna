// SPDX-License-Identifier: MPL-2.0
//! Small helpers of arithmetic: single precision through [`rsz_core::math`], so that every machine gets the same bits.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;

/// The exponential of a single precision number.
pub(crate) fn exp32(x: f32) -> f32 {
    math::exp(f64::from(x)) as f32
}

/// The square root of a single precision number.
pub(crate) fn sqrt32(x: f32) -> f32 {
    x.sqrt()
}

/// From `a` to `b` by a share (`std::lerp`).
pub(crate) fn lerp(a: f64, b: f64, share: f64) -> f64 {
    a + (b - a) * share
}

/// [`lerp`] in single precision.
pub(crate) fn lerp32(a: f32, b: f32, share: f32) -> f32 {
    a + (b - a) * share
}

/// Between the edges, 0 before the first and 1 after the second, with no corner at them.
pub(crate) fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A value kept in a range whose ends may be given the wrong way round or not be numbers: then the lower end.
pub(crate) fn keep(value: f64, low: f64, high: f64) -> f64 {
    if value > high {
        high.max(low)
    } else if value >= low {
        value
    } else {
        low
    }
}

/// 1 for a positive number, -1 for a negative one, 0 for none (`sign`).
pub(crate) fn sign(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// A vector seen from above: `x` and `z`.
pub(crate) fn plan(v: DVec3) -> DVec2 {
    DVec2::new(v.x, v.z)
}

/// A vector laid level, of unit length, or the other one if there is nothing left of it.
pub(crate) fn level_unit(v: DVec3, otherwise: DVec3) -> DVec3 {
    let flat = DVec3::new(v.x, 0.0, v.z);
    let size = flat.length();
    if size > 1e-9 { flat / size } else { otherwise }
}

/// A number kept within a round of so many units, from 0 up to it (`clamp_circular`).
pub(crate) fn circular(value: f64, round: f64) -> f64 {
    let rest = value % round;
    if rest < 0.0 { rest + round } else { rest }
}

/// Whether two values are the same as the tests of the original compare them (`doctest::Approx`).
#[cfg(test)]
pub(crate) fn near(value: f64, expected: f64) -> bool {
    near_eps(value, expected, f64::from(f32::EPSILON) * 100.0)
}

/// [`near`] with a tolerance.
#[cfg(test)]
pub(crate) fn near_eps(value: f64, expected: f64, epsilon: f64) -> bool {
    (value - expected).abs() < epsilon * (1.0 + value.abs().max(expected.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_kept_within_a_round() {
        assert_eq!(circular(370.0, 360.0), 10.0);
        assert_eq!(circular(-10.0, 360.0), 350.0);
        assert_eq!(circular(0.0, 360.0), 0.0);
    }

    #[test]
    fn a_value_which_is_no_number_is_kept_at_the_low_end() {
        assert_eq!(keep(f64::NAN, 1.0, 2.0), 1.0);
        assert_eq!(keep(5.0, 1.0, 2.0), 2.0);
        assert_eq!(keep(1.5, 1.0, 2.0), 1.5);
        assert_eq!(keep(-3.0, 1.0, 0.0), 1.0);
    }
}
