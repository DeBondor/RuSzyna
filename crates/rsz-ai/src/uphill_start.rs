// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/uphillstart.h
//! Starting uphill: the train brake holds the train until the power does. The state is here; what is still to be written, from
//! `vehicle/uphillstart.cpp`:
//!
//! ```text
//! pub struct Situation { standing, speed, train_speed, speed_up, speed_asked, brake_applied, pull, grade_force, released, charged }
//! pub enum TopUpAction { None, Wait, Step }
//! pub fn begins(now: &Situation) -> bool
//! pub fn rolls_back(now: &Situation) -> bool
//! pub fn power_holds(now: &Situation, hold_time: f64) -> bool
//! pub fn is_released(now: &Situation, release_time: f64) -> bool
//! pub fn may_add_power(releasing: bool, pull: f64, holding: f64) -> bool
//! pub fn top_up(state: &mut TopUp, brake: f64, holding: f64, handle: f64, held: f64, application_time: f64) -> TopUpAction
//! ```

use serde::{Deserialize, Serialize};

/// Where a start has got to (`Phase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// No start uphill.
    #[default]
    None,
    /// The train brake holds the train until the power does.
    Holding,
    /// The power holds it, and the train brake is let go.
    Releasing,
}

/// What was done to apply the train brake further in one start (`top_up`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TopUp {
    /// The brake force as the last step was given \[N\].
    pub last_force: Option<f64>,
    /// A step added next to nothing: no more of them.
    pub done: bool,
}

/// A start uphill (`Progress`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Where it has got to.
    pub phase: Phase,
    /// In this step the train brake is applied further, before the one of the locomotive comes off.
    pub topping_up: bool,
    /// What was done for it.
    pub top_up: TopUp,
    /// When the start began, or the train brake last held the train \[s\].
    pub start_time: f64,
    /// When the release began \[s\].
    pub release_time: f64,
    /// The pull of the train the way it goes \[N\].
    pub pull: f64,
    /// The force of the gradient on it \[N\].
    pub holding_force: f64,
}

impl Progress {
    /// A start is under way.
    pub fn is_active(&self) -> bool {
        self.phase != Phase::None
    }

    /// The train brake holds the train from now on.
    pub fn begin(&mut self, time: f64) {
        self.phase = Phase::Holding;
        self.top_up = TopUp::default();
        self.start_time = time;
    }

    /// The power holds it from now on.
    pub fn release(&mut self, time: f64) {
        self.phase = Phase::Releasing;
        self.release_time = time;
    }

    /// It is over.
    pub fn end(&mut self) {
        self.phase = Phase::None;
        self.topping_up = false;
    }
}
