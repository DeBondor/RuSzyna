// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/fieldinsects.cpp, shaders/vk14/insects.vert
//! Butterflies, flies and moths. They are only a picture: where each of them is follows from its place and the time.

mod meadow;
mod moths;
pub mod names;
#[cfg(test)]
mod tests;

pub use meadow::{Abundance, Cover, Meadow, MeadowSettings, Soil, Tuft};
pub use moths::{Lamp, MothSettings, Moths};

use rsz_core::glam::DVec3;

use crate::stance::{Instance, Kind, Stance, yaw_of};

/// The clock of the insects starts anew every so many seconds.
const CLOCK: f64 = 3600.0;

/// Mixes the bits of a number.
fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// The number as one of 0 .. 1.
fn unit(value: u32) -> f64 {
    f64::from(value >> 8) / 16_777_216.0
}

/// Numbers of a place, the same in every frame.
#[derive(Clone, Copy, Debug)]
struct Draw(u32);

impl Draw {
    fn unit(&mut self) -> f64 {
        self.0 = mix(self.0);
        unit(self.0)
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    fn angle(&mut self) -> f64 {
        self.unit() * std::f64::consts::TAU
    }

    /// One way round or the other.
    fn way(&mut self) -> f64 {
        if self.unit() < 0.5 { -1.0 } else { 1.0 }
    }
}

/// The speed of a turn, radians a second, as a whole number of turns an hour, so that nothing jumps when the clock starts anew.
fn cyclic(speed: f64) -> f64 {
    let turn = std::f64::consts::TAU / CLOCK;
    (speed / turn).round() * turn
}

/// A winged insect flying at `velocity`, with its wings raised by `angle` radians.
fn winged(kind: Kind, position: DVec3, velocity: DVec3, angle: f64, scale: f64) -> Instance {
    let forward = velocity.try_normalize().unwrap_or(DVec3::X);
    Instance {
        kind,
        position,
        yaw: yaw_of(forward),
        pitch: rsz_core::math::asin(forward.y.clamp(-1.0, 1.0)),
        roll: 0.0,
        scale: scale as f32,
        stance: Stance::Wings(angle as f32),
    }
}
