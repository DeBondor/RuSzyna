// SPDX-License-Identifier: MPL-2.0
//! Stands in for the crate `libm`: the same functions, of the C library mingw-w64 links. Only on `x86_64-pc-windows-gnu`, where
//! they are those of tools/cpp-reference.
//!
//! Some of them work in the x87, whose precision the start-up code of a program raises for its main thread only. So it is set
//! before each call, and every thread gets the numbers the original has.

mod c {
    // SAFETY: the declarations of math.h, which take and give numbers only
    unsafe extern "C" {
        pub safe fn exp(x: f64) -> f64;
        pub safe fn log(x: f64) -> f64;
        pub safe fn log10(x: f64) -> f64;
        pub safe fn log2(x: f64) -> f64;
        pub safe fn sin(x: f64) -> f64;
        pub safe fn cos(x: f64) -> f64;
        pub safe fn tan(x: f64) -> f64;
        pub safe fn asin(x: f64) -> f64;
        pub safe fn acos(x: f64) -> f64;
        pub safe fn atan(x: f64) -> f64;
        pub safe fn sinh(x: f64) -> f64;
        pub safe fn cosh(x: f64) -> f64;
        pub safe fn tanh(x: f64) -> f64;
        pub safe fn cbrt(x: f64) -> f64;
        pub safe fn pow(x: f64, y: f64) -> f64;
        pub safe fn atan2(y: f64, x: f64) -> f64;
        pub safe fn hypot(x: f64, y: f64) -> f64;
    }
}

/// The control word of the x87 for 64 bits of mantissa, as the start-up code sets it.
fn extend_precision() {
    let word: u16 = 0x37f;
    // SAFETY: only loads the control word, and Rust itself doesn't use the x87 on x86_64
    unsafe { core::arch::asm!("fldcw word ptr [{}]", in(reg) &raw const word) }
}

macro_rules! functions {
    ($($name:ident($($argument:ident),*);)*) => {
        $(pub fn $name($($argument: f64),*) -> f64 {
            extend_precision();
            c::$name($($argument),*)
        })*
    };
}

functions! {
    exp(x); log(x); log10(x); log2(x); sin(x); cos(x); tan(x); asin(x); acos(x); atan(x); sinh(x); cosh(x); tanh(x); cbrt(x);
    pow(x, y); atan2(y, x); hypot(x, y);
}
