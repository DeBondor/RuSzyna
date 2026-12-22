// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/jointjolt.cpp
//! The jolt of an axle over a rail joint of a damaged track (a damage flag in the scenery, a derailer set by an event, a
//! track made on a derailment). A crude bump: down on the even axles, back up on the odd ones.
//!
//! The figures are those of the release 26.05.1, the order of the operations kept, so they come out the same to the bit.

use crate::num::{max, min};
use serde::{Deserialize, Serialize};

/// The strength of the jolt \[m/s2\]: the headroom `v_max - (velocity + 0.32 v_max)`, times 0.05 and a quarter of the damage
/// flag; both speeds in km/h, the velocity the modulus of the speed.
///
/// It has no lower limit: above 68% of the top speed the headroom, and with it the jolt, goes below zero and grows with the
/// speed. That is how the release had it, and a limit would change the ride on damaged track at speed.
pub fn strength(v_max: f64, velocity: f64, damage: i32) -> f64 {
    // the arguments of the clamp keep the order of the release, 0 in place of the value and the figure in place of the upper
    // limit, so the headroom comes out whatever its sign. the single precision figures are those of the release too
    let headroom = capped(0.0, v_max, v_max - (velocity + v_max * f64::from(0.32_f32)));
    headroom * f64::from(0.05_f32) * f64::from(damage as f32 * 0.25_f32)
}

/// `safe_clamp` of the original: the upper limit wins.
fn capped(value: f64, low: f64, high: f64) -> f64 {
    min(max(value, low), high)
}

/// What the jolt adds to the accelerations of the vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shake {
    /// m/s2.
    pub vertical: f64,
    /// Along and across alike, m/s2.
    pub horizontal: f64,
}

impl Shake {
    /// On a plain track: up and down only, at most 4. Capped from above only, as the strength is.
    pub fn on_plain_track(strength: f64) -> Self {
        Self {
            vertical: capped(0.0, 4.0, strength),
            horizontal: 0.0,
        }
    }

    /// On a switch: at most 2 up and down, and at most 1 sideways, to the one side on the odd axles (counted from 0) and to
    /// the other on the even ones.
    pub fn on_switch(strength: f64, axle: usize) -> Self {
        let side = if axle.is_multiple_of(2) { -1.0 } else { 1.0 };
        Self {
            vertical: capped(0.0, 2.0, strength),
            horizontal: capped(0.0, 1.0, strength) * side,
        }
    }
}

#[cfg(test)]
mod tests;
