// SPDX-License-Identifier: MPL-2.0
//! Vectors, and a sine and cosine which give the same bits on every system, so that the output does too.

use std::f64::consts::{FRAC_PI_2, PI};
use std::ops::{Add, AddAssign, Mul, Neg, Sub};

/// A point or a direction. In the scenery `y` is up; in a model `x` is right, `y` forward and `z` up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Makes a [`V3`].
pub const fn v(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub fn dot(self, o: V3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: V3) -> V3 {
        v(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f64 {
        self.dot(self).sqrt()
    }

    /// The same direction with the length 1. A vector without a direction stays as it is.
    pub fn unit(self) -> V3 {
        let l = self.length();
        if l > 0.0 { self * (1.0 / l) } else { self }
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl AddAssign for V3 {
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}
impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        v(self.x * k, self.y * k, self.z * k)
    }
}
impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        self * -1.0
    }
}

/// The part of the angle within an eighth of a turn, and which quarter it was in.
fn quarter(x: f64) -> (f64, i64) {
    let k = (x / FRAC_PI_2).round();
    // the second constant is what the first lacks to the true value
    ((x - k * FRAC_PI_2) - k * 6.123_233_995_736_766e-17, k as i64)
}

fn sin_small(r: f64) -> f64 {
    let q = r * r;
    let mut term = r;
    let mut sum = r;
    for i in 1..10 {
        let i = f64::from(i);
        term *= -q / ((2.0 * i) * (2.0 * i + 1.0));
        sum += term;
    }
    sum
}

fn cos_small(r: f64) -> f64 {
    let q = r * r;
    let mut term = 1.0;
    let mut sum = 1.0;
    for i in 1..10 {
        let i = f64::from(i);
        term *= -q / ((2.0 * i - 1.0) * (2.0 * i));
        sum += term;
    }
    sum
}

/// The sine, from additions and multiplications only: those of the standard library differ between systems.
pub fn sin(x: f64) -> f64 {
    let (r, k) = quarter(x);
    match k.rem_euclid(4) {
        0 => sin_small(r),
        1 => cos_small(r),
        2 => -sin_small(r),
        _ => -cos_small(r),
    }
}

/// The cosine, see [`sin`].
pub fn cos(x: f64) -> f64 {
    let (r, k) = quarter(x);
    match k.rem_euclid(4) {
        0 => cos_small(r),
        1 => -sin_small(r),
        2 => -cos_small(r),
        _ => sin_small(r),
    }
}

/// Degrees to radians.
pub fn rad(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// Radians to degrees.
pub fn deg(radians: f64) -> f64 {
    radians * 180.0 / PI
}

/// From 0 at `a` to 1 at `b`, level at both ends.
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A number as the files hold it: at most `places` decimals, without the zeros at the end.
pub fn num(x: f64, places: usize) -> String {
    let mut s = format!("{x:.places$}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if s == "-0" { "0".into() } else { s }
}

/// Three numbers with a space between them.
pub fn nums(p: V3, places: usize) -> String {
    format!("{} {} {}", num(p.x, places), num(p.y, places), num(p.z, places))
}

/// Numbers which look random and are always the same (splitmix64).
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From 0 to just under 1.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    /// From 0 to `n - 1`.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.unit() * n as f64) as usize).min(n.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_and_cosine_are_right() {
        for i in -2000..2000 {
            let x = f64::from(i) * 0.0137;
            assert!((sin(x) - x.sin()).abs() < 1e-14, "sin {x}");
            assert!((cos(x) - x.cos()).abs() < 1e-14, "cos {x}");
        }
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(num(1.5, 3), "1.5");
        assert_eq!(num(-0.0001, 3), "0");
        assert_eq!(num(100.0, 3), "100");
        assert_eq!(num(100.0, 0), "100");
        assert_eq!(nums(v(1.0, -2.25, 0.0004), 3), "1 -2.25 0");
    }

    #[test]
    fn right_times_forward_is_up() {
        assert_eq!(v(1.0, 0.0, 0.0).cross(v(0.0, 1.0, 0.0)), v(0.0, 0.0, 1.0));
        assert!((v(3.0, 4.0, 0.0).unit().length() - 1.0).abs() < 1e-15);
        assert_eq!(V3::default().unit(), V3::default());
    }

    #[test]
    fn dice_repeat() {
        let (mut a, mut b) = (Dice::new(7), Dice::new(7));
        for _ in 0..100 {
            let x = a.unit();
            assert_eq!(x, b.unit());
            assert!((0.0..1.0).contains(&x));
            assert!(a.below(3) < 3);
            b.below(3);
        }
    }
}
