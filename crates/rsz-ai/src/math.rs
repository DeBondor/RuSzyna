// SPDX-License-Identifier: MPL-2.0
//! The few functions of the C++ library the driver uses, with its results.

/// `std::lerp`: exact at both ends and never past them.
pub fn lerp(from: f64, to: f64, share: f64) -> f64 {
    if (from <= 0.0 && to >= 0.0) || (from >= 0.0 && to <= 0.0) {
        return share * to + (1.0 - share) * from;
    }
    if share == 1.0 {
        return to;
    }
    let value = from + share * (to - from);
    if (share > 1.0) == (to > from) {
        if to < value { value } else { to }
    } else if to > value {
        value
    } else {
        to
    }
}

/// The value within the limits, the upper one counting more where they are the wrong way round (`safe_clamp`).
pub fn within(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_is_exact_at_its_ends() {
        for (from, to) in [(1.0, 3.0), (3.0, 1.0), (-1.0, 2.0), (-0.3, -0.1), (0.1, 0.1)] {
            assert_eq!(lerp(from, to, 0.0), from);
            assert_eq!(lerp(from, to, 1.0), to);
            let middle = lerp(from, to, 0.5);
            assert!((middle - 0.5 * (from + to)).abs() < 1e-15, "{from} {to}");
        }
    }

    #[test]
    fn the_upper_limit_counts_more() {
        assert_eq!(
            [
                within(5.0, 1.0, 3.0),
                within(0.0, 1.0, 3.0),
                within(2.0, 4.0, 3.0)
            ],
            [3.0, 1.0, 3.0]
        );
    }
}
