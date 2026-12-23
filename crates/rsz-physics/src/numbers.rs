// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/internal.h (square), physics/components/traction.cpp (TableInterpolation), utilities/utilities.h (safe_clamp)
//! The arithmetic of the C++ library the physics depends on, to the bit: unlike the methods of `f64` it lets a NaN in the
//! first argument through, keeps the first of two equal values, and never panics.

/// `std::min(a, b)`.
pub(crate) fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `std::max(a, b)`.
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// `std::clamp(value, low, high)`; with the ends the wrong way round it gives the low one for a value under it.
pub(crate) fn clamp(value: f64, low: f64, high: f64) -> f64 {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// `safe_clamp(value, low, high)`: with the ends the wrong way round the high one wins.
pub(crate) fn safe_clamp(value: f64, low: f64, high: f64) -> f64 {
    min(max(value, low), high)
}

/// `square(value)`.
pub(crate) fn square(value: f64) -> f64 {
    value * value
}

/// `std::lerp(from, to, share)`: exact at both ends, and monotonic.
pub(crate) fn lerp(from: f64, to: f64, share: f64) -> f64 {
    if (from <= 0.0 && to >= 0.0) || (from >= 0.0 && to <= 0.0) {
        return share * to + (1.0 - share) * from;
    }
    if share == 1.0 {
        return to;
    }
    let between = from + share * (to - from);
    if (share > 1.0) == (to > from) {
        max(to, between)
    } else {
        min(to, between)
    }
}

/// [`lerp`] of `float`: the pressure of the oil is reckoned in them.
pub(crate) fn lerp32(from: f32, to: f32, share: f32) -> f32 {
    if (from <= 0.0 && to >= 0.0) || (from >= 0.0 && to <= 0.0) {
        return share * to + (1.0 - share) * from;
    }
    if share == 1.0 {
        return to;
    }
    let between = from + share * (to - from);
    if (share > 1.0) == (to > from) {
        if to < between { between } else { to }
    } else if between < to {
        between
    } else {
        to
    }
}

/// The value of a table at an argument, along the straight line of the two points around it (`TableInterpolation`). Past
/// its ends the line of the last two points goes on, which the converters and the engines of the files count on.
pub(crate) fn interpolate(points: &[(f64, f64)], at: f64) -> f64 {
    let (low, high) = match points {
        [] => return 0.0,
        [(_, only)] => return *only,
        [first, .., last] => {
            // the first point not under the argument, and the one before it
            let next = points.partition_point(|(argument, _)| *argument < at);
            match (
                next.checked_sub(1).and_then(|before| points.get(before)),
                points.get(next),
            ) {
                (Some(before), Some(after)) => (before, after),
                (None, _) => (first, points.get(1).unwrap_or(last)),
                (Some(_), None) => (
                    points
                        .len()
                        .checked_sub(2)
                        .and_then(|before| points.get(before))
                        .unwrap_or(first),
                    last,
                ),
            }
        }
    };
    let ratio = (high.1 - low.1) / (high.0 - low.0);
    low.1 + (at - low.0) * ratio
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
    fn a_table_goes_on_past_its_ends() {
        let table = [(0.0, 10.0), (1.0, 20.0), (3.0, 0.0)];
        for (at, value) in [
            (0.0, 10.0),
            (0.5, 15.0),
            (1.0, 20.0),
            (2.0, 10.0),
            (4.0, -10.0),
            (-1.0, 0.0),
        ] {
            assert_eq!(interpolate(&table, at), value, "at {at}");
        }
        assert_eq!(interpolate(&[], 3.0), 0.0);
        assert_eq!(interpolate(&[(5.0, 7.0)], 3.0), 7.0);
    }

    #[test]
    fn the_ends_the_wrong_way_round_are_no_panic() {
        assert_eq!(clamp(0.0, 2.0, 1.0), 2.0);
        assert_eq!(safe_clamp(0.0, 2.0, 1.0), 1.0);
        assert!(clamp(f64::NAN, 0.0, 1.0).is_nan());
        assert_eq!(max(0.0, f64::NAN), 0.0);
        assert_eq!(min(0.0, f64::NAN), 0.0);
    }

    #[test]
    fn both_ways_between_two_numbers_are_exact_at_the_ends() {
        for (from, to) in [(0.1, 0.7), (0.7, 0.1), (-0.3, 0.9), (0.4, 0.4)] {
            assert_eq!(lerp(from, to, 0.0), from);
            assert_eq!(lerp(from, to, 1.0), to);
            assert_eq!(lerp32(from as f32, to as f32, 1.0), to as f32);
            assert!((lerp(from, to, 0.5) - 0.5 * (from + to)).abs() < 1e-15);
            assert!((lerp32(from as f32, to as f32, 0.5) - 0.5 * (from + to) as f32).abs() < 1e-7);
        }
    }
}
