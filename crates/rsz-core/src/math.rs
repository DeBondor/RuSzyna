// SPDX-License-Identifier: MPL-2.0

//! Elementary functions which give the same bits on every machine and in every thread.
//!
//! The standard library hands these to the C library of the system. On `x86_64-pc-windows-gnu` its `pow` and `exp` even
//! differ in the last bits between the main thread and the others, and another system has another library altogether.
//! A simulation must agree between a server and its clients, and between a session and its replay, so its code calls these.
//! Basic arithmetic and `sqrt` are exact by the standard and need no replacement.

macro_rules! unary {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        $($(#[$doc])* #[inline] #[must_use] pub fn $name(x: f64) -> f64 { libm::$name(x) })*
    };
}

unary! {
    /// e to the power of `x`.
    exp,
    /// The logarithm of base 10.
    log10,
    /// The logarithm of base 2.
    log2,
    /// The sine of an angle in radians.
    sin,
    /// The cosine of an angle in radians.
    cos,
    /// The tangent of an angle in radians.
    tan,
    /// The arc sine, in radians.
    asin,
    /// The arc cosine, in radians.
    acos,
    /// The arc tangent, in radians.
    atan,
    /// The hyperbolic sine.
    sinh,
    /// The hyperbolic cosine.
    cosh,
    /// The hyperbolic tangent.
    tanh,
    /// The cube root.
    cbrt,
}

/// The natural logarithm.
#[inline]
#[must_use]
pub fn ln(x: f64) -> f64 {
    libm::log(x)
}

/// `x` to the power of `y`.
#[inline]
#[must_use]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// The angle of the point (`x`, `y`) in radians, from -pi to pi.
#[inline]
#[must_use]
pub fn atan2(y: f64, x: f64) -> f64 {
    libm::atan2(y, x)
}

/// The length of the hypotenuse, without overflow on the way.
#[inline]
#[must_use]
pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A checksum of the bits of every function over a range of arguments.
    fn checksum() -> u64 {
        let functions = [
            exp, ln, log10, log2, sin, cos, tan, asin, acos, atan, sinh, cosh, tanh, cbrt,
        ];
        let mut sum = 0_u64;
        let mut add = |v: f64| sum = sum.rotate_left(7).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ v.to_bits();
        for i in 1..2000 {
            let x = f64::from(i) * 0.000_49;
            functions.iter().for_each(|f| add(f(x)));
            add(pow(x * 13.0, 0.37 + x));
            add(atan2(x - 0.5, 0.3));
            add(hypot(x, 2.0));
        }
        sum
    }

    #[test]
    fn every_thread_and_every_system_gets_the_same_bits() {
        let here = checksum();
        let there = std::thread::spawn(checksum).join().unwrap();
        assert_eq!(here, there);
        assert_eq!(here, EXPECTED, "the checksum is {here:#x}");
    }

    const EXPECTED: u64 = 0xd433_1be7_d3a8_1837;

    #[test]
    fn they_agree_with_the_standard_library() {
        for i in 1..500 {
            let x = f64::from(i) * 0.031;
            assert!((pow(x, 1.7) / x.powf(1.7) - 1.0).abs() < 1e-14);
            assert!((exp(x) / x.exp() - 1.0).abs() < 1e-14);
            assert!((ln(x) - x.ln()).abs() < 1e-14);
        }
    }

    /// Vehicles and poles are turned by the quaternions of glam, which has to take its sines from the same place.
    #[test]
    fn glam_turns_by_the_same_sines() {
        use glam::{DQuat, Quat};
        for step in -20_000..20_000 {
            let angle = f64::from(step) * 0.000_37;
            let turn = DQuat::from_rotation_y(angle);
            let half = angle * 0.5;
            assert_eq!(turn.y.to_bits(), sin(half).to_bits(), "the sine of {half}");
            assert_eq!(turn.w.to_bits(), cos(half).to_bits(), "the cosine of {half}");
            let half = angle as f32 * 0.5;
            let turn = Quat::from_rotation_y(angle as f32);
            assert_eq!(turn.y.to_bits(), libm::sinf(half).to_bits(), "the sine of {half}");
        }
    }
}
