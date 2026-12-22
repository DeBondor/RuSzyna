// SPDX-License-Identifier: MPL-2.0
//! The comparisons of the C++ standard library, whose results the physics depends on: unlike those of `f64`, they let a
//! NaN in the first argument through, keep the first of two equal values, and never panic.

/// `std::min(a, b)`.
pub(crate) fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `std::max(a, b)`.
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// `std::clamp(value, low, high)`.
pub(crate) fn clamp(value: f64, low: f64, high: f64) -> f64 {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// `std::lerp(a, b, t)` of libstdc++: exact at both ends, and monotonic.
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let x = a + t * (b - a);
    if (t > 1.0) == (b > a) {
        max(b, x)
    } else {
        min(b, x)
    }
}

/// The two stiffnesses in series.
pub(crate) fn in_series(first: f64, second: f64) -> f64 {
    first * second / (first + second)
}

/// The mass two masses move against each other with.
pub(crate) fn reduced_mass(first: f64, second: f64) -> f64 {
    first * second / (first + second)
}

#[cfg(test)]
pub(crate) mod testing {
    /// The comparison of doctest's `Approx`: relative to the larger of the values, and to 1.
    #[track_caller]
    pub fn approx_eps(actual: f64, expected: f64, epsilon: f64) {
        assert!(
            (actual - expected).abs() < epsilon * (1.0 + actual.abs().max(expected.abs())),
            "{actual} is not {expected} within {epsilon}"
        );
    }

    /// The same with the tolerance doctest has by default.
    #[track_caller]
    pub fn approx(actual: f64, expected: f64) {
        approx_eps(actual, expected, f64::from(f32::EPSILON) * 100.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_goes_through_the_first_argument_only() {
        assert!(min(f64::NAN, 1.0).is_nan() && max(f64::NAN, 1.0).is_nan());
        assert_eq!((min(1.0, f64::NAN), max(1.0, f64::NAN)), (1.0, 1.0));
        assert!(clamp(f64::NAN, 0.0, 1.0).is_nan());
        // bounds the wrong way round are the business of the caller, not a panic
        assert_eq!(clamp(0.5, 1.0, 0.0), 1.0);
    }

    #[test]
    fn lerp_is_exact_at_the_ends() {
        for (a, b) in [(0.3, 1.0), (1.0, 0.3), (-2.0, 7.0), (5.0, 5.0)] {
            assert_eq!((lerp(a, b, 0.0), lerp(a, b, 1.0)), (a, b));
        }
        assert_eq!(lerp(2.0, 4.0, 0.25), 2.5);
    }
}
