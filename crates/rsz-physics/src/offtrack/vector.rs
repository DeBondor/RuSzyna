// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/derailmotion.cpp
//! Directions in the plan, and the small functions of the C++ library the motion is written with.

use glam::DVec3;
use rsz_core::math;

/// `std::max(a, b)`.
pub(super) fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// `std::min(a, b)`.
pub(super) fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `std::clamp(value, low, high)`.
pub(super) fn clamp(value: f64, low: f64, high: f64) -> f64 {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// `std::lerp(from, to, share)`, to the bit.
pub(super) fn lerp(from: f64, to: f64, share: f64) -> f64 {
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

/// The sign of a number, 0 for none.
pub(super) fn sign_of(value: f64) -> f64 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// A direction level, of unit length; the other one for one standing up.
pub(super) fn level(vector: DVec3, otherwise: DVec3) -> DVec3 {
    let flat = DVec3::new(vector.x, 0.0, vector.z);
    let length = flat.length();
    if length > 1e-9 { flat / length } else { otherwise }
}

/// To the left of a level heading: up across the front.
pub(super) fn left_of(front: DVec3) -> DVec3 {
    DVec3::new(front.z, 0.0, -front.x)
}

/// The vector turned about an axis by an angle \[rad\], right-handed.
pub(super) fn turned(vector: DVec3, axis: DVec3, angle: f64) -> DVec3 {
    let (c, s) = (math::cos(angle), math::sin(angle));
    vector * c + axis.cross(vector) * s + axis * (axis.dot(vector) * (1.0 - c))
}

/// The angle \[rad\] from one level direction to another, to the left positive.
pub(super) fn angle_between(from: DVec3, to: DVec3) -> f64 {
    math::atan2(to.dot(left_of(from)), to.dot(from))
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn left_is_to_the_left_of_the_front() {
        assert_eq!(left_of(DVec3::Z), DVec3::X);
        assert!((angle_between(DVec3::Z, DVec3::X) - FRAC_PI_2).abs() < 1e-15);
        let turned = turned(DVec3::Z, DVec3::Y, FRAC_PI_2);
        assert!((turned - DVec3::X).length() < 1e-15);
    }

    #[test]
    fn a_vertical_vector_has_no_direction_in_the_plan() {
        assert_eq!(level(DVec3::Y, DVec3::Z), DVec3::Z);
        assert_eq!(
            level(DVec3::new(3.0, 7.0, 4.0), DVec3::Z),
            DVec3::new(0.6, 0.0, 0.8)
        );
    }

    #[test]
    fn lerp_ends_where_it_should() {
        assert_eq!(lerp(0.45, 0.7, 1.0), 0.7);
        assert_eq!(lerp(0.45, 0.7, 0.0), 0.45);
        assert_eq!(lerp(-2.0, 2.0, 0.25), -1.0);
    }
}
