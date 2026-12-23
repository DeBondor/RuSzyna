// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audiorenderer.cpp (openal_source::sync_with)
//! What the place and the movement of a sound make of its volume, its pitch and its side. The laws are those of
//! OpenAL as the game set it up, since the volumes in the content were tuned with them.

use rsz_core::glam::{DVec3, Vec3};

/// m/s
pub const SPEED_OF_SOUND: f32 = 343.3;
/// The rolloff factor of every sound.
pub const ROLLOFF: f32 = 1.75;
/// The share of the range of a sound within which it is heard in full.
pub const REFERENCE_SHARE: f32 = 1.0 / 16.0;
/// Fastest movement which shifts the pitch, m/s; anything faster is a jump of the camera or of the vehicle.
pub const VELOCITY_LIMIT: f32 = 250.0 / 3.6;
/// A move this long between two updates is a jump, metres.
pub const JUMP: f64 = 100.0;
/// The farthest a sound is ever kept playing, metres.
pub const CUTOFF: f32 = 3000.0;
/// The farthest a sound is started from, metres.
pub const START_CUTOFF: f32 = 2750.0;
/// How far a sound beside the listener moves out of the middle: the ear away from it still hears it.
const WIDTH: f32 = 0.85;
/// Closer than this the side of a sound fades into the middle, metres.
const NEAR: f32 = 0.6;

/// The velocity, no faster than [`VELOCITY_LIMIT`].
pub fn limit_velocity(velocity: Vec3) -> Vec3 {
    velocity.clamp_length_max(VELOCITY_LIMIT)
}

/// The velocity which took something from one place to the other in `dt` seconds; a jump is no movement.
pub fn velocity_between(from: DVec3, to: DVec3, dt: f64) -> Vec3 {
    let way = to - from;
    if dt <= 0.0 || way.length_squared() > JUMP * JUMP || !way.is_finite() {
        return Vec3::ZERO;
    }
    limit_velocity((way / dt).as_vec3())
}

/// The inverse distance law, clamped: in full within the reference distance.
pub fn attenuation(distance: f32, reference: f32) -> f32 {
    if reference.is_nan() || reference <= 0.0 {
        return 1.0;
    }
    reference / (reference + ROLLOFF * (distance.max(reference) - reference))
}

/// The fading of a sound beyond its range, to nothing over another three quarters of it.
pub fn range_factor(distance: f32, range: f32) -> f32 {
    let (distance, limit) = (distance * distance, range * range);
    if distance <= limit {
        return 1.0;
    }
    let fade = (range * 0.75).powi(2);
    if fade > 0.0 {
        (1.0 - (distance - limit) / fade).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// The shift of the pitch by the movement of the sound and of the listener, `factor` being its strength (1 as in nature).
pub fn doppler(to_source: Vec3, source: Vec3, listener: Vec3, factor: f32) -> f32 {
    let distance = to_source.length();
    if factor <= 0.0 || distance.is_nan() || distance <= 1e-6 {
        return 1.0;
    }
    let to_listener = -to_source / distance;
    // neither side reaches the speed of sound, whatever the factor
    let limit = 0.9 * SPEED_OF_SOUND;
    let listener = (listener.dot(to_listener) * factor).clamp(-limit, limit);
    let source = (source.dot(to_listener) * factor).clamp(-limit, limit);
    (SPEED_OF_SOUND - listener) / (SPEED_OF_SOUND - source)
}

/// A sound louder one way than the others, such as a horn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// Which way it is turned, in the frame of the vehicle carrying it (or of the world).
    pub direction: Vec3,
    /// Full angle within which it's heard in full, degrees.
    pub inner: f32,
    /// Full angle outside of which it's heard at `outer_gain`, degrees.
    pub outer: f32,
    /// The volume behind the source, 0-1.
    pub outer_gain: f32,
}

impl Cone {
    /// The volume towards the listener, `direction` being the one of the cone in the world.
    pub fn gain(&self, direction: Vec3, to_source: Vec3) -> f32 {
        let (Some(axis), Some(way)) = (direction.try_normalize(), (-to_source).try_normalize()) else {
            return 1.0;
        };
        // twice the angle off the axis, to set against the full angles of the cone
        let angle = 2.0 * axis.dot(way).clamp(-1.0, 1.0).acos().to_degrees();
        if angle <= self.inner {
            1.0
        } else if angle >= self.outer {
            self.outer_gain
        } else {
            let share = (angle - self.inner) / (self.outer - self.inner);
            1.0 + (self.outer_gain - 1.0) * share
        }
    }
}

/// The volumes of the left and the right channel for a sound at `to_source` from a listener whose right hand side is
/// `right`: equal power, -3 dB each for a sound straight ahead.
pub fn pan(to_source: Vec3, right: Vec3) -> [f32; 2] {
    let distance = to_source.length();
    let side = if distance > 1e-6 {
        to_source.dot(right) / distance * (distance / NEAR).min(1.0) * WIDTH
    } else {
        0.0
    };
    let angle = (side.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
    [angle.cos(), angle.sin()]
}

/// Where a sound is, seen by a listener with the given directions: to the right, up and ahead. It is 1 long, less within
/// [`NEAR`] of the head, where the side of the sound fades.
pub(crate) fn direction(to_source: Vec3, right: Vec3, forward: Vec3) -> [f32; 3] {
    let distance = to_source.length();
    let Some(ahead) = forward.try_normalize().filter(|_| distance > 1e-6) else {
        return [0.0; 3];
    };
    let way = to_source / distance * (distance / NEAR).min(1.0);
    [right, right.cross(ahead), ahead].map(|axis| way.dot(axis))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_takes_the_volume_as_openal_does() {
        assert_eq!(attenuation(6.0, 12.5), 1.0);
        assert_eq!(attenuation(12.5, 12.5), 1.0);
        assert!((attenuation(25.0, 12.5) - 1.0 / 2.75).abs() < 1e-6);
        assert!((attenuation(50.0, 12.5) - 1.0 / 6.25).abs() < 1e-6);
        assert_eq!(attenuation(50.0, 0.0), 1.0);
    }

    #[test]
    fn beyond_its_range_a_sound_fades_out() {
        assert_eq!(range_factor(50.0, 50.0), 1.0);
        assert_eq!(range_factor(62.5, 50.0), 0.0);
        assert_eq!(range_factor(70.0, -50.0), 0.0);
        let half = (2500.0_f32 + 0.5 * 37.5 * 37.5).sqrt();
        assert!((range_factor(half, 50.0) - 0.5).abs() < 1e-3);
        assert_eq!(range_factor(1.0, 0.0), 0.0);
    }

    #[test]
    fn doppler_as_the_formula_has_it() {
        let ahead = Vec3::new(0.0, 0.0, 100.0);
        let coming = Vec3::new(0.0, 0.0, -30.0);
        assert!((doppler(ahead, coming, Vec3::ZERO, 1.0) - 343.3 / 313.3).abs() < 1e-5);
        assert!((doppler(ahead, -coming, Vec3::ZERO, 1.0) - 343.3 / 373.3).abs() < 1e-5);
        assert!((doppler(ahead, Vec3::ZERO, -coming, 0.25) - (1.0 + 7.5 / 343.3)).abs() < 1e-5);
        // aboard the same train nothing is shifted
        assert!((doppler(ahead, coming, coming, 0.25) - 1.0).abs() < 1e-6);
        assert_eq!(doppler(Vec3::ZERO, coming, Vec3::ZERO, 1.0), 1.0);
        assert!(doppler(ahead, coming * 100.0, Vec3::ZERO, 1.0).is_finite());
    }

    #[test]
    fn velocities_are_limited_and_jumps_are_none() {
        let v = velocity_between(DVec3::ZERO, DVec3::new(2.0, 0.0, 0.0), 0.01);
        assert!((v.length() - VELOCITY_LIMIT).abs() < 1e-3);
        assert_eq!(velocity_between(DVec3::ZERO, DVec3::X * 101.0, 1.0), Vec3::ZERO);
        assert_eq!(velocity_between(DVec3::ZERO, DVec3::X, 0.0), Vec3::ZERO);
    }

    #[test]
    fn cones() {
        let horn = Cone {
            direction: Vec3::Z,
            inner: 60.0,
            outer: 180.0,
            outer_gain: 0.2,
        };
        assert_eq!(horn.gain(Vec3::Z, Vec3::new(0.0, 0.0, -10.0)), 1.0);
        assert_eq!(horn.gain(Vec3::Z, Vec3::new(0.0, 0.0, 10.0)), 0.2);
        // 60 degrees off the axis is halfway from 30 to 90
        let way = Vec3::new(60.0_f32.to_radians().sin(), 0.0, 60.0_f32.to_radians().cos());
        assert!((horn.gain(Vec3::Z, -way) - 0.6).abs() < 1e-3);
        assert_eq!(horn.gain(Vec3::ZERO, way), 1.0);
    }

    #[test]
    fn directions_seen_by_the_listener() {
        // looking along x: the right hand is at z
        let see = |x: f32, y: f32, z: f32| direction(Vec3::new(x, y, z), Vec3::Z, Vec3::X * 3.0);
        assert_eq!(see(9.0, 0.0, 0.0), [0.0, 0.0, 1.0]);
        assert_eq!(see(0.0, 0.0, 5.0), [1.0, 0.0, 0.0]);
        assert_eq!(see(0.0, 2.0, 0.0), [0.0, 1.0, 0.0]);
        assert_eq!(see(-NEAR / 2.0, 0.0, 0.0), [0.0, 0.0, -0.5]);
        assert_eq!(see(0.0, 0.0, 0.0), [0.0; 3]);
        assert_eq!(direction(Vec3::X, Vec3::Z, Vec3::ZERO), [0.0; 3]);
    }

    #[test]
    fn panning_keeps_the_power() {
        for angle in 0..36 {
            let a = (angle as f32 * 10.0).to_radians();
            let [l, r] = pan(Vec3::new(a.sin(), 0.0, a.cos()) * 20.0, Vec3::X);
            assert!((l * l + r * r - 1.0).abs() < 1e-5);
            assert!(l > 0.05 && r > 0.05);
            assert_eq!(r > l + 1e-4, a.sin() > 1e-3, "{angle}");
        }
        let [l, r] = pan(Vec3::ZERO, Vec3::X);
        assert!((l - r).abs() < 1e-6);
        let [l, r] = pan(Vec3::X * 0.001, Vec3::X);
        assert!((l - r).abs() < 0.01);
    }
}
