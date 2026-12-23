// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/snowcover.h, environment/snowcover.cpp
//! What the weather gives the ground: the snow cover and the rails go by the same.

use rsz_core::glam::Vec2;
use rsz_core::math;

use crate::num::{length, max, unit};

/// The weather at the ground for a step of the snow and of the rails.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceWeather {
    /// The temperature of the air \[degrees C\].
    pub temperature: f32,
    /// How heavily the snow falls, 0..1.
    pub snowfall: f32,
    /// How heavily the rain falls, 0..1.
    pub rainfall: f32,
    /// The wind as it blows, gusts included: x to the west and z to the north of where it blows to \[m/s\].
    pub wind: Vec2,
    /// How thick the fog is, 0..1 (rime grows in it below zero).
    pub fog: f32,
    /// The relative humidity of the air, 0..1.
    pub humidity: f32,
    /// The wet-bulb temperature of the air \[degrees C\]: what the falling snow is like.
    pub wet_bulb: f32,
}

impl Default for SurfaceWeather {
    fn default() -> Self {
        Self {
            temperature: 0.0,
            snowfall: 0.0,
            rainfall: 0.0,
            wind: Vec2::ZERO,
            fog: 0.0,
            humidity: 0.85,
            wet_bulb: 0.0,
        }
    }
}

pub(crate) const HOUR: f64 = 3600.0;

pub(crate) fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = unit((value - edge0) / (edge1 - edge0));
    t * t * (3.0 - 2.0 * t)
}

/// The share `1 - e^-x`.
pub(crate) fn share(x: f64) -> f32 {
    (1.0 - math::exp(-x)) as f32
}

/// `value` moved towards `target` over a time constant of `time` seconds in a step of `dt`.
pub(crate) fn approach(value: f32, target: f32, dt: f64, time: f64) -> f32 {
    value + (target - value) * share(dt / if time < 1e-3 { 1e-3 } else { time })
}

pub(crate) fn speed(wind: Vec2) -> f32 {
    length(wind.x, wind.y)
}

/// The step of a surface whose time goes `scale` times as fast, `None` when there is none.
pub(crate) fn scaled(dt: f64, scale: f32) -> Option<f64> {
    let step = dt * f64::from(max(scale, 0.0));
    (dt > 0.0 && step > 0.0).then_some(step)
}
