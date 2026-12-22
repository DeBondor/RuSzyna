// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/roadmotion.cpp
//! The light model of a road vehicle the AI drives with nobody in it, in place of the forces of the train model.
//!
//! Its speed changes along the road by what its driver asks for, within the limits of the vehicle, and by the slope and the
//! resistance of the rolling and the air. The driver decides once in a while, and the rule is applied in every step of the
//! physics in between: the speed comes up to what the driver allows and no further, whatever the time to the next decision.
//!
//! The limits come from the mass and the top speed of the vehicle definition alone: the engines of the road vehicles are
//! given one way in one definition and another in the next, some almost at random, and aren't used.

use crate::num::{clamp, lerp, max, min};
use serde::{Deserialize, Serialize};

/// The most a light vehicle speeds up with, up to [`LIGHT_MASS`]: a little more than the AI asks for at the most, m/s2.
pub const LIGHT_ACCELERATION: f64 = 2.5;
/// And a heavy one (a bus, a lorry), from [`HEAVY_MASS`] on: what a city bus gets away from a stop with, m/s2.
pub const HEAVY_ACCELERATION: f64 = 1.2;
/// The most the engine pushes a light vehicle with at a low speed, in the lowest gear: more than it speeds up with on the
/// flat, as it is what takes it up a hill of 40 %, m/s2.
pub const LIGHT_DRIVE: f64 = 4.0;
/// And a heavy one, up a hill of 20 %, m/s2.
pub const HEAVY_DRIVE: f64 = 2.0;
/// The power of the engine for a kilogram of a light vehicle, which holds the speeding up at higher speeds: a car of
/// 1000-1200 kg has 45-55 kW, W/kg.
pub const LIGHT_POWER: f64 = 45.0;
/// And of a heavy one: a city bus of 12 t has 150-200 kW, a loaded lorry less still, W/kg.
pub const HEAVY_POWER: f64 = 12.0;
/// The hardest braking of a light vehicle: a full stop on dry asphalt, m/s2.
pub const LIGHT_BRAKING: f64 = 8.0;
/// And of a heavy one, m/s2.
pub const HEAVY_BRAKING: f64 = 5.5;
/// The mass up to which a vehicle has the limits of a light one, kg.
pub const LIGHT_MASS: f64 = 2000.0;
/// The mass from which it has those of a heavy one, kg.
pub const HEAVY_MASS: f64 = 10000.0;
/// A vehicle the driver gives neither power nor the brakes to slows down by this more than by the slope and the resistance:
/// the engine, braking it, m/s2.
pub const COASTING: f64 = 0.15;
/// A vehicle the driver wants standing (no speed allowed) is braked to a stand with at least this, m/s2.
pub const STAND_BRAKING: f64 = 2.0;
/// Below this the power doesn't hold the speeding up any more, the grip of the tyres and the clutch do, m/s.
pub const POWER_SPEED: f64 = 1.0;

/// What a road vehicle can do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limits {
    /// The most it speeds up with, m/s2.
    pub acceleration: f64,
    /// The most its engine pushes it with at a low speed, m/s2.
    pub drive: f64,
    /// The power of its engine for a kilogram of it, W/kg.
    pub power: f64,
    /// The hardest it brakes with, m/s2.
    pub braking: f64,
    /// Its top speed, m/s.
    pub speed: f64,
}

impl Limits {
    /// The limits of a vehicle of the mass \[kg\] and the top speed \[km/h\].
    pub fn new(mass: f64, v_max: f64) -> Self {
        let heaviness = clamp((mass - LIGHT_MASS) / (HEAVY_MASS - LIGHT_MASS), 0.0, 1.0);
        Self {
            acceleration: lerp(LIGHT_ACCELERATION, HEAVY_ACCELERATION, heaviness),
            drive: lerp(LIGHT_DRIVE, HEAVY_DRIVE, heaviness),
            power: lerp(LIGHT_POWER, HEAVY_POWER, heaviness),
            braking: lerp(LIGHT_BRAKING, HEAVY_BRAKING, heaviness),
            speed: max(v_max, 0.0) / 3.6,
        }
    }

    /// The most the engine pushes the vehicle going at the speed \[m/s\] with: by its power at speed, by the lowest gear
    /// below, m/s2.
    pub fn traction(&self, speed: f64) -> f64 {
        min(self.drive, self.power / max(speed, POWER_SPEED))
    }
}

/// What the driver asks for, kept between its decisions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Demand {
    /// The most it may speed up to, along its way; 0 when it is to stand, m/s.
    pub speed: f64,
    /// What it asks for, the slope and the resistance in: speeding up when above 0, braking below, m/s2.
    pub acceleration: f64,
    /// Whether the driver gives power: it asks to speed up and nothing stops it from doing it now.
    pub power: bool,
}

/// What the driver of a road vehicle looks at when it decides whether to give power.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Driver {
    /// Its engine runs.
    pub engine: bool,
    /// It asks to speed up.
    pub asks: bool,
    /// It presses the buffers.
    pub pressing: bool,
    /// It is told to wait with setting off: the warning of the closing doors and the time after.
    pub waiting: bool,
    /// A door of the vehicle is open, or the permit to open one is on.
    pub doors: bool,
}

impl Driver {
    /// Whether the driver gives power: asked to speed up, with the doors closed and nothing to wait for. The speed doesn't
    /// count: [`acceleration`] takes it up to the speed allowed and holds it there, up a hill and down; a driver giving power
    /// only below it would let it coast between its decisions, and it would saw around that speed.
    pub fn gives_power(&self) -> bool {
        self.engine && self.asks && !self.pressing && !self.waiting && !self.doors
    }
}

/// The acceleration \[m/s2\] of the next step of `dt` \[s\] of a vehicle going at the speed \[m/s\] along its way (0 or more),
/// `outside` \[m/s2\] what the slope and the resistance of the rolling and the air give it along its way (below 0 uphill).
///
/// The engine and the brakes make up for them as far as they can: the speed it gets to stays within the speed allowed when it
/// speeds up, and doesn't go below 0 when it brakes or rolls; standing, it is held by its brakes, uphill or down.
pub fn acceleration(speed: f64, demand: &Demand, limits: &Limits, dt: f64, outside: f64) -> f64 {
    if dt <= 0.0 {
        return 0.0;
    }
    let speed = max(speed, 0.0);
    if speed == 0.0 && !demand.power {
        // held by the brakes
        return 0.0;
    }
    let mut acceleration = outside - COASTING;
    if demand.power && demand.acceleration > 0.0 {
        // the engine gives what makes up for the slope and the resistance and what the driver asks for on top, as far as it
        // can, and speeds it up no more than the vehicle does
        let drive = clamp(demand.acceleration - outside, 0.0, limits.traction(speed));
        acceleration = min(outside + drive, limits.acceleration);
        // up to the speed allowed and no further. past it the driver lets go of the power, and where the slope would speed it
        // up still, holds it with the brakes; it slows down to the speed allowed as it rolls, down a hill as on the flat
        let allowed = min(demand.speed, limits.speed);
        let reach = (allowed - speed) / dt;
        if acceleration > reach {
            acceleration = max(reach, min(outside, 0.0) - COASTING);
        }
    } else if demand.acceleration < 0.0 {
        // the brakes give what the slope and the resistance don't
        acceleration = min(max(demand.acceleration, outside - limits.braking), outside);
    }
    if demand.speed <= 0.0 && !demand.power {
        acceleration = min(acceleration, max(-STAND_BRAKING, outside - limits.braking));
    }
    // it stops, and doesn't go back
    max(acceleration, -speed / dt)
}

#[cfg(test)]
mod tests;
