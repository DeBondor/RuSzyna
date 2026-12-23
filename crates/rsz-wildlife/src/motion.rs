// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp, world/animals.cpp, world/sparrows.cpp
//! Small geometry the animals share. Headings are level and of length 1.

use rsz_core::glam::DVec3;
use rsz_core::math;

/// The left of a level heading.
pub(crate) fn left_of(heading: DVec3) -> DVec3 {
    DVec3::new(heading.z, 0.0, -heading.x)
}

/// The heading turned by `angle` degrees to the left.
pub(crate) fn turned(heading: DVec3, angle: f64) -> DVec3 {
    let angle = angle.to_radians();
    (heading * math::cos(angle) + left_of(heading) * math::sin(angle)).normalize_or(DVec3::Z)
}

/// The angle from `heading` to `other`, degrees (-180, 180], more than 0 to the left.
pub(crate) fn angle_to(heading: DVec3, other: DVec3) -> f64 {
    math::atan2(other.dot(left_of(heading)), other.dot(heading)).to_degrees()
}

/// The vector without its height, of length 1.
pub(crate) fn level(vector: DVec3) -> DVec3 {
    let flat = DVec3::new(vector.x, 0.0, vector.z);
    let length = flat.length();
    if length > 1e-6 { flat / length } else { DVec3::X }
}

pub(crate) fn lerp(from: f64, to: f64, share: f64) -> f64 {
    from + (to - from) * share
}

/// 0 up to `from`, 1 past `to`, smooth between.
pub(crate) fn smoothstep(from: f64, to: f64, value: f64) -> f64 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The smoother step of the fifth degree, of 0 .. 1.
pub(crate) fn smoothstep5(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * x * (x * (6.0 * x - 15.0) + 10.0)
}

/// The integral of `smoothstep(a, b, t)` from minus infinity to `t`.
pub(crate) fn ramp_integral(t: f64, a: f64, b: f64) -> f64 {
    if t <= a {
        return 0.0;
    }
    if t >= b {
        return (b - a) * 0.5 + (t - b);
    }
    let x = (t - a) / (b - a);
    (b - a) * (x * x * x - 0.5 * x * x * x * x)
}

/// The part after the point.
pub(crate) fn fraction(value: f64) -> f64 {
    value - value.floor()
}

/// A slope between two heights `run` metres apart, degrees, at most `most`.
pub(crate) fn slope(rise: f64, run: f64, most: f64) -> f64 {
    math::atan2(rise, run).to_degrees().clamp(-most, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_is_positive() {
        // looking along z the left is x, as in the frame of a vehicle
        assert_eq!(left_of(DVec3::Z), DVec3::X);
        assert!((turned(DVec3::Z, 90.0) - DVec3::X).length() < 1e-12);
        assert!((angle_to(DVec3::Z, DVec3::X) - 90.0).abs() < 1e-9);
        assert!((angle_to(turned(DVec3::X, 30.0), turned(DVec3::X, -20.0)) + 50.0).abs() < 1e-9);
    }

    #[test]
    fn the_integral_of_the_ramp_is_that_of_the_step() {
        let step = 1e-4;
        let mut sum = 0.0;
        for i in 0..20_000 {
            let t = f64::from(i) * step;
            assert!((ramp_integral(t, 0.4, 1.1) - sum).abs() < 1e-4, "{t}");
            sum += smoothstep(0.4, 1.1, t + step * 0.5) * step;
        }
    }
}
