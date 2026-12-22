// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/collision.cpp
//! A vehicle pushed off the track by the force pressing its end.
//!
//! The force acts at an angle to the vehicle, the more in a curve and the deeper the end is crushed, which gives a lateral
//! force on its wheels; acting off the height of the centre of the vehicle it lifts its leading wheels. Y / Q over
//! Nadal's limit while the wheels roll on over the window of EN 14363 and the flange climbs the rail (the light wagon
//! between heavy ones goes first, in a curve sooner than on a straight track: EN 15566 takes 250 kN of the pair of buffers
//! in a curve of 150 m as the safe push).
//!
//! A wheel which doesn't roll doesn't climb: Nadal's limit is that of a wheel rolling under its angle of attack, the creep
//! of the flange contact turning the friction upwards; standing, the friction holds the flange down. So a train pushing at
//! a stand, or the short peak of the springs of a hit, never pushes a wheel off. A push that takes the whole load off the
//! leading wheels lifts them off the rail, rolling or not: that holding for a short time is enough.

use crate::derailment::{SATURATED_ATTACK, Stretch, TREAD_FRICTION, WINDOW, coupling_angle};
use crate::num::{max, min};
use rsz_core::GRAVITY;
use serde::{Deserialize, Serialize};

/// The angle of the force at the end of a vehicle to it on a straight track: the play of the wheelsets and of the bogies,
/// the buffer heads off the middle, rad.
pub const STRAIGHT_ANGLE: f64 = 0.006;
/// The crushed end no longer keeps the ends in line: the angle grows by this share of the crush to the half length.
pub const CRUSH_ANGLE: f64 = 0.1;
/// The height the force acts at off the height it's carried at, the buffers of the pair not at the same height, m.
pub const ECCENTRICITY: f64 = 0.10;
/// The distance the wheels have to roll with Y / Q over the limit for the flange to climb the rail: the window of the
/// criteria of derailment, m.
pub const CLIMB_DISTANCE: f64 = WINDOW;
/// The time the push has to hold the leading wheels off the rail, without any load on them, to lift them over the rail, s.
pub const LIFT_TIME: f64 = 0.05;

/// The vehicle pressed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PushedVehicle {
    /// With the load, without the rotating masses, kg.
    pub mass: f64,
    pub axles: u32,
    /// Over the buffers, m.
    pub length: f64,
    /// The distance of the bogie pivots, of the axles without bogies, m.
    pub pivots: f64,
    /// The wheelbase of a bogie, of the vehicle without bogies, m.
    pub axle_base: f64,
}

impl Default for PushedVehicle {
    fn default() -> Self {
        Self {
            mass: 0.0,
            axles: 4,
            length: 0.0,
            pivots: 0.0,
            axle_base: 0.0,
        }
    }
}

/// The end pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PushedEnd {
    /// Pressing the end in, N.
    pub force: f64,
    /// Of the vehicle at that end, m.
    pub other_length: f64,
    /// Of the end, m.
    pub crush: f64,
}

/// The forces of the leading wheel at the end pressed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PushedWheel {
    /// Lateral, N.
    pub y: f64,
    /// Vertical, none or less when the push lifts the wheel off the rail, N.
    pub q: f64,
}

impl PushedWheel {
    /// Y / Q; very high for a wheel without load.
    pub fn ratio(&self) -> f64 {
        if self.q > 0.0 {
            self.y / self.q
        } else if self.y > 0.0 {
            1e9
        } else {
            0.0
        }
    }

    /// The push took the whole load off the wheel.
    pub fn lifted(&self) -> bool {
        self.q <= 0.0 && self.y > 0.0
    }
}

/// The forces of the leading wheel at the end pressed in by the force, in a curve of the radius \[m\], 0 for straight.
pub fn pushed_forces(vehicle: &PushedVehicle, end: &PushedEnd, radius: f64) -> PushedWheel {
    if vehicle.mass <= 0.0 || end.force <= 0.0 {
        return PushedWheel::default();
    }
    let axles = f64::from(vehicle.axles.max(1));
    // the axles of the half of the vehicle at the end: its bogie, or its axle
    let half = max(axles / 2.0, 1.0);
    let wheel_load = vehicle.mass * GRAVITY / (2.0 * axles);
    let half_length = max(0.5 * vehicle.length, 1.0);
    let angle = STRAIGHT_ANGLE
        + coupling_angle(vehicle.length, end.other_length, radius)
        + CRUSH_ANGLE * max(end.crush, 0.0) / half_length;
    // in a curve the leading axle meets the rail at an angle, the creep force of its inner wheel at most the friction
    let mut guiding = 0.0;
    if radius.abs() > 1e-3 {
        let attack = vehicle.axle_base / (2.0 * radius.abs());
        guiding = TREAD_FRICTION * wheel_load * min(1.0, attack / SATURATED_ATTACK);
    }
    // the force off the height it's carried at pitches the vehicle: the bogie at the end pressed in takes the load off
    let pivots = if vehicle.pivots > 0.0 {
        vehicle.pivots
    } else {
        half_length
    };
    PushedWheel {
        y: end.force * angle / half + guiding,
        q: wheel_load - end.force * ECCENTRICITY / (2.0 * half * pivots),
    }
}

/// Y / Q of that wheel.
pub fn pushed_ratio(vehicle: &PushedVehicle, end: &PushedEnd, radius: f64) -> f64 {
    pushed_forces(vehicle, end, radius).ratio()
}

/// The push off the track step by step: how far the wheels rolled with Y / Q over the limit without a break, and how long
/// the push held the leading wheels lifted off the rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PushedMonitor {
    climbing: Stretch,
    lifted: f64,
}

impl PushedMonitor {
    /// True once the flange climbed the rail, given whether Y / Q held over the limit in the step and the distance the
    /// wheels rolled while it held \[m\], and whether the push lifted the wheels and for how long in the step \[s\].
    pub fn update(&mut self, climbs: bool, distance: f64, lifted: bool, duration: f64) -> bool {
        let climbed = self.climbing.update(climbs, distance, CLIMB_DISTANCE);
        if !lifted {
            self.lifted = 0.0;
            return climbed;
        }
        self.lifted += max(duration, 0.0);
        climbed || self.lifted >= LIFT_TIME - 1e-9
    }

    /// How far the wheels rolled over the limit, m.
    pub fn distance(&self) -> f64 {
        self.climbing.distance()
    }

    /// How long the wheels are lifted, s.
    pub fn time(&self) -> f64 {
        self.lifted
    }

    /// The vehicle set on the rails anew.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
