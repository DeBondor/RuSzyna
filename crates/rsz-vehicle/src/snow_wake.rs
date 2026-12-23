// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/snowwake.cpp, vehicle/snowwake.h, vehicle/dynamic/weather.cpp
//! The snow a vehicle throws up as it goes through what lies on the track: how much, and where along the vehicle. The haze it
//! makes and its particles belong to the drawing.

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::num::smoothstep;

/// Between the places a vehicle stirs the air at along its length \[m\] (`Haze::SPACING`).
pub const SPACING: f64 = 2.5;

/// What the vehicle meets.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Conditions {
    /// Its speed \[m/s\].
    pub speed: f64,
    /// The snow before it \[m\].
    pub snow: f64,
    /// How much of the snow lying the wind can still carry, 0 to 1.
    pub loose: f32,
    /// How wet the snow is, 0 to 1.
    pub wetness: f32,
}

/// How much snow is thrown up, 0 to 1: none at a walking pace, on a few centimetres, or in wet snow, which packs instead of
/// flying.
pub fn strength(now: &Conditions) -> f32 {
    let depth = smoothstep(0.01, 0.10, now.snow as f32);
    let powder = (0.35 + 0.65 * now.loose.clamp(0.0, 1.0)) * (1.0 - 0.85 * now.wetness.clamp(0.0, 1.0));
    depth * powder * smoothstep(2.5, 10.0, now.speed.abs() as f32)
}

/// The snow a vehicle throws up \[m\]: what lies on the track before it, or half of what lies beside: on a track another
/// vehicle cleared, the air the train drags along still lifts that.
pub fn lifted(ahead: f64, beside: f64) -> f64 {
    ahead.max(0.0).max(0.5 * beside.max(0.0))
}

/// The share of the speed of the vehicle the snow gets: the air it drags along carries the cloud after it.
pub fn carried_share(speed: f64) -> f32 {
    0.6 * smoothstep(3.5, 22.0, speed.abs() as f32)
}

/// What the number of particles is multiplied by for the speed.
pub fn rate_scale(speed: f64) -> f32 {
    (speed.abs() as f32 / 8.0).clamp(0.5, 4.0)
}

/// What the speed the particles fly off at is multiplied by for that of the vehicle.
pub fn velocity_scale(speed: f64) -> f32 {
    0.6 + 0.1 * (speed.abs() as f32).min(40.0)
}

/// A vehicle stirring the snow in a frame (`snow_wake::Stir`, once for all its places).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wake {
    /// How much snow it throws up, 0 to 1.
    pub strength: f32,
    /// Its middle, at the heads of the rails.
    pub middle: DVec3,
    /// The way its front points.
    pub front: DVec3,
    /// Its speed towards its front \[m/s\].
    pub speed: f64,
    /// Its length, width and height \[m\].
    pub size: [f64; 3],
}

impl Wake {
    /// The places along the vehicle, on the track, at which it stirs the air: one at each end and enough between them that no
    /// slice of the haze is missed.
    pub fn places(&self) -> impl Iterator<Item = DVec3> + use<> {
        let length = self.size[0].clamp(1.0, 200.0);
        let steps = (length / SPACING).ceil().max(1.0) as u32;
        let Self { middle, front, .. } = *self;
        (0..=steps).map(move |step| middle + front * (length * (f64::from(step) / f64::from(steps) - 0.5)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near;

    fn powder(speed: f64, snow: f64) -> f32 {
        strength(&Conditions {
            speed,
            snow,
            loose: 1.0,
            wetness: 0.0,
        })
    }

    #[test]
    fn none_standing_none_without_snow_little_in_wet_snow() {
        assert_eq!(powder(0.0, 0.4), 0.0);
        assert_eq!(powder(30.0, 0.0), 0.0);
        assert!(
            strength(&Conditions {
                speed: 30.0,
                snow: 0.4,
                loose: 1.0,
                wetness: 1.0
            }) < 0.2
        );
    }

    #[test]
    fn full_in_deep_dry_powder_at_speed() {
        assert!((powder(30.0, 0.4) - 1.0).abs() < 1e-6);
        assert!(
            strength(&Conditions {
                speed: 30.0,
                snow: 0.4,
                loose: 0.0,
                wetness: 0.0
            }) < powder(30.0, 0.4)
        );
        assert_eq!(powder(-30.0, 0.4), powder(30.0, 0.4));
        assert!(rate_scale(30.0) > rate_scale(5.0) && velocity_scale(30.0) > velocity_scale(5.0));
        assert_eq!(carried_share(3.0), 0.0);
        assert!(carried_share(11.0) > 0.0);
        assert!((carried_share(30.0) - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_vehicle_on_a_cleared_track_lifts_the_snow_beside_it() {
        assert!(near(lifted(0.22, 0.22), 0.22) && near(lifted(0.0, 0.22), 0.11));
        assert!(powder(30.0, lifted(0.0, 0.22)) > 0.5);
        assert_eq!(lifted(0.0, 0.0), 0.0);
    }

    #[test]
    fn it_stirs_the_air_along_the_whole_vehicle() {
        let wake = Wake {
            size: [24.0, 3.0, 4.0],
            front: DVec3::Z,
            middle: DVec3::X,
            ..Wake::default()
        };
        let places: Vec<_> = wake.places().collect();
        assert_eq!(places.len(), 11);
        assert_eq!((places[0].z, places[10].z), (-12.0, 12.0));
        assert!(places.windows(2).all(|two| (two[1] - two[0]).length() <= SPACING));
        assert_eq!(
            Wake {
                size: [f64::MAX; 3],
                ..wake
            }
            .places()
            .count(),
            81
        );
    }
}
