// SPDX-License-Identifier: MPL-2.0
//! The mathematical functions of the model, which give the same bits on every machine and in every thread.
//!
//! Those of `f64` don't: they come from the C library of the platform, and the one of `x86_64-pc-windows-gnu` rounds `pow`
//! and `exp` differently in the main thread and in the others. Two players, or a saved game played again, would part.

/// The functions of `f64` under other names, so that neither is taken for the other.
pub(crate) trait Math {
    /// `f64::powf`.
    fn to_power(self, exponent: f64) -> f64;
    /// `f64::exp`.
    fn exponential(self) -> f64;
    /// `f64::ln`.
    fn logarithm(self) -> f64;
    /// `f64::sin`.
    fn sine(self) -> f64;
    /// `f64::cos`.
    fn cosine(self) -> f64;
    /// `f64::asin`.
    fn arcsine(self) -> f64;
    /// `f64::cbrt`.
    fn cube_root(self) -> f64;
}

impl Math for f64 {
    fn to_power(self, exponent: f64) -> f64 {
        libm::pow(self, exponent)
    }

    fn exponential(self) -> f64 {
        libm::exp(self)
    }

    fn logarithm(self) -> f64 {
        libm::log(self)
    }

    fn sine(self) -> f64 {
        libm::sin(self)
    }

    fn cosine(self) -> f64 {
        libm::cos(self)
    }

    fn arcsine(self) -> f64 {
        libm::asin(self)
    }

    fn cube_root(self) -> f64 {
        libm::cbrt(self)
    }
}
