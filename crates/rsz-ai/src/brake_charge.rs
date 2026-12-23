// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakecharge.h
//! A standing train starts only with its brakes charged. The state is here; what is still to be written, from
//! `vehicle/brakecharge.cpp`:
//!
//! ```text
//! pub fn charged(state: &mut Charge, level: f64, reference: f64, time: f64, supplied: bool) -> bool
//! pub fn locomotive_brake_force(block_force: f64, weight: f64) -> f64
//! pub fn locomotive_brake_holds(brake_force: f64, grade_force: f64) -> bool
//! pub fn reference(head_pipe: f64, working: f64, train_brake_applied: bool) -> f64
//! pub fn holds_application(hold: bool, charged: bool, standing: bool, position: f64) -> bool
//! pub fn release_waits(charged: bool, standing: bool, train_brake_applied: bool) -> bool
//! ```

use serde::{Deserialize, Serialize};

/// How the charge of a standing train rose (`state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Charge {
    /// The highest one seen while it still rose \[bar\].
    pub best: Option<f64>,
    /// When it was seen \[s\].
    pub best_time: f64,
    /// It stopped rising before the train was charged.
    pub stalled: bool,
    /// The train was let go, and stays so until it is to stand again.
    pub going: bool,
}
