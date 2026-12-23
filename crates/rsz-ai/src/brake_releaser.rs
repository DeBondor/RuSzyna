// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakereleaser.h
//! When he works the releaser of his locomotive: to set off sooner, to fill an empty brake pipe, to press the buffers. The types
//! are here; what is still to be written, from `vehicle/brakereleaser.cpp`, for `control_tractive_and_braking_force` of
//! [`crate::force`]:
//!
//! ```text
//! pub fn decide(now: &Situation) -> Decision
//! ```

/// What it depends on (`conditions`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Situation {
    /// The acceleration he wants \[m/s2\]; over [`crate::state::NO_ACCELERATION`] he wants to speed up.
    pub acceleration: f64,
    /// The pressure in the brake pipe \[bar\].
    pub pipe_pressure: f64,
    /// In the cylinders of the locomotive \[bar\].
    pub cylinder_pressure: f64,
    /// In the control reservoir of its distributor \[bar\].
    pub control_pressure: f64,
    /// Its speed \[km/h\].
    pub speed: f64,
    /// It starts uphill, and the train brake is held on purpose.
    pub uphill_start: bool,
    /// He presses the buffers ([`crate::state::DrivingFlags::press`]).
    pub pressing: bool,
    /// He pushes towards the vehicle to be uncoupled.
    pub compressing_buffers: bool,
    /// The train charges its brakes before its first start, with the handle where the pipe can be unlocked.
    pub charging_standing: bool,
}

/// What he does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// The releaser goes on, else off.
    pub actuate: bool,
    /// The handle goes to the position which unlocks the pipe.
    pub fill_pipe: bool,
}
