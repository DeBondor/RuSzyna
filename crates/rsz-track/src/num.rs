// SPDX-License-Identifier: MPL-2.0
//! Arithmetic as the C++ standard library has it, where Rust's differs, and its functions of `float`.

use rsz_core::math;

/// `std::lerp`: exact at both ends and never past them.
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let x = a + t * (b - a);
    if (t > 1.0) == (b > a) {
        if b < x { x } else { b }
    } else if b > x {
        x
    } else {
        b
    }
}

/// `std::lerp` of `float`.
pub fn lerp32(a: f32, b: f32, t: f32) -> f32 {
    if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let x = a + t * (b - a);
    if (t > 1.0) == (b > a) {
        if b < x { x } else { b }
    } else if b > x {
        x
    } else {
        b
    }
}

/// `std::clamp`, which takes anything: `f64::clamp` panics when the bounds are out of order.
pub fn clamp<T: PartialOrd>(value: T, low: T, high: T) -> T {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// `glm::mix`.
pub fn mix(a: f64, b: f64, share: f64) -> f64 {
    a * (1.0 - share) + b * share
}

pub fn sin32(x: f32) -> f32 {
    math::sin(f64::from(x)) as f32
}

pub fn cos32(x: f32) -> f32 {
    math::cos(f64::from(x)) as f32
}

/// `sign` of the utilities: 0 for 0.
pub fn sign(x: f64) -> f64 {
    if x < 0.0 {
        -1.0
    } else if x > 0.0 {
        1.0
    } else {
        0.0
    }
}

/// `clamp_circular`: into 0..range.
pub fn wrap32(value: f32, range: f32) -> f32 {
    let value = value % range;
    if value < 0.0 { value + range } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolation_is_exact_at_the_ends() {
        for (a, b) in [(0.1, 0.7), (-0.3, 0.2), (5.0, -5.0), (0.7, 0.1), (3.0, 3.0)] {
            assert_eq!(lerp(a, b, 0.0), a);
            assert_eq!(lerp(a, b, 1.0), b);
            assert!((lerp(a, b, 0.25) - (a + 0.25 * (b - a))).abs() < 1e-15);
            assert_eq!(lerp32(a as f32, b as f32, 1.0), b as f32);
        }
    }

    #[test]
    fn wrapping_and_clamping() {
        assert_eq!(wrap32(-0.25, 1.0), 0.75);
        assert_eq!(wrap32(1.25, 1.0), 0.25);
        assert_eq!(clamp(3.0, 1.0, 2.0), 2.0);
        // out of order: the lower bound wins, nothing panics
        assert_eq!(clamp(1.0, 2.0, 0.5), 2.0);
        assert_eq!((sign(-3.0), sign(0.0), sign(2.0)), (-1.0, 0.0, 1.0));
    }
}
