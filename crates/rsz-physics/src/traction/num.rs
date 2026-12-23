// SPDX-License-Identifier: MPL-2.0
//! The comparisons of the C++ standard library, whose results the circuits depend on: unlike those of `f64`, they let a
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

/// The value of a curve given point by point, linear between its points and past its ends (`CurveValue`). 0 for a curve of
/// less than two points: the reader of the definition doesn't let one into a circuit.
pub(crate) fn curve_value(points: &[(f64, f64)], x: f64) -> f64 {
    piece(points, x).map_or(0.0, |(from, to)| {
        let slope = (to.1 - from.1) / (to.0 - from.0);
        from.1 + slope * (x - from.0)
    })
}

/// The slope of such a curve at x (`CurveSlope`).
pub(crate) fn curve_slope(points: &[(f64, f64)], x: f64) -> f64 {
    piece(points, x).map_or(0.0, |(from, to)| (to.1 - from.1) / (to.0 - from.0))
}

type Point = (f64, f64);

fn piece(points: &[Point], x: f64) -> Option<(Point, Point)> {
    let mut upper = 1;
    while upper + 1 < points.len() && points[upper].0 < x {
        upper += 1;
    }
    Some((*points.get(upper - 1)?, *points.get(upper)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_goes_through_the_first_argument_only() {
        assert!(min(f64::NAN, 1.0).is_nan() && max(f64::NAN, 1.0).is_nan());
        assert_eq!((min(1.0, f64::NAN), max(1.0, f64::NAN)), (1.0, 1.0));
        assert_eq!(clamp(0.5, 1.0, 0.0), 1.0);
    }

    #[test]
    fn a_curve_goes_on_past_its_ends() {
        let curve = [(0.0, 1.0), (10.0, 21.0), (20.0, 31.0)];
        for (x, value, slope) in [
            (-1.0, -1.0, 2.0),
            (5.0, 11.0, 2.0),
            (10.0, 21.0, 2.0),
            (15.0, 26.0, 1.0),
            (30.0, 41.0, 1.0),
        ] {
            assert_eq!(
                (curve_value(&curve, x), curve_slope(&curve, x)),
                (value, slope),
                "at {x}"
            );
        }
        assert_eq!((curve_value(&curve[..1], 3.0), curve_slope(&[], 3.0)), (0.0, 0.0));
    }

    #[test]
    fn lerp_is_exact_at_the_ends() {
        for (a, b) in [(0.3, 1.0), (1.0, 0.3), (-2.0, 7.0), (5.0, 5.0)] {
            assert_eq!((lerp(a, b, 0.0), lerp(a, b, 1.0)), (a, b));
        }
        assert_eq!(lerp(2.0, 4.0, 0.25), 2.5);
    }
}
