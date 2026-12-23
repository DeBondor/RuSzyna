// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/aipower.h
//! A driver who stands with his pantographs up and no voltage tells of it once. The state is here; what is still to be written,
//! from `vehicle/aipower.cpp`, goes out as [`crate::told::Told::PowerStall`]:
//!
//! ```text
//! pub struct Situation { collector, power, standing, pantographs_up, wire }
//! pub enum Stall { None, Waiting, NoWire, NoVoltage }
//! pub fn check(situation: &Situation) -> Stall
//! impl Reporter { pub fn update(&mut self, stall: Stall, now: f64) -> Option<Stall> }
//! ```

use serde::{Deserialize, Serialize};

/// What he told (`reporter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reporter {
    /// Since when he stands so \[s\].
    pub since: Option<f64>,
    /// He has told of it.
    pub reported: bool,
}
