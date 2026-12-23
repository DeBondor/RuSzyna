// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakingcurve.h
//! The deceleration on the way down to a lower speed or to a stop. The types are here, the table of the brake is
//! [`crate::state::BrakeTable`]; what is still to be written, from `vehicle/brakingcurve.cpp`, for `adjust_speed_for_target` of
//! [`crate::speed`]:
//!
//! ```text
//! impl BrakeTable { pub fn full_braking(&self, speed: f64, max_speed: f64) -> f64; pub fn is_known(&self) -> bool }
//! pub fn shaped_demand(speed: f64, target: f64, distance: f64, gravity: f64, table: &BrakeTable, max_speed: f64) -> f64
//! pub fn is_brake_acting(train_brake: f64, independent_brake: f64) -> bool
//! pub fn demand(approach: &Approach, table: Option<(&BrakeTable, f64)>) -> f64
//! pub fn stops_where_it_is(speed: f64, room: f64, gravity: f64) -> bool
//! ```

/// Where the train is on its way down to a speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Approach {
    /// Its speed the way it goes \[km/h\].
    pub speed: f64,
    /// The speed to get down to \[km/h\].
    pub target: f64,
    /// To where it is to have it \[m\].
    pub distance: f64,
    /// It aims at a point so far short of that \[m\].
    pub offset: f64,
    /// The acceleration of the gradient, under 0 uphill \[m/s2\].
    pub gravity: f64,
    /// The acceleration of the train \[m/s2\].
    pub acceleration: f64,
    /// The brake it slows down with is applied.
    pub brake_applied: bool,
    /// How long it goes on speeding up as it does \[s\].
    pub speedup_horizon: f64,
    /// How long the brake takes to fill \[s\].
    pub fill_horizon: f64,
}
