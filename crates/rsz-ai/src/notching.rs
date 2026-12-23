// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ainotching.h
//! Notching up a diesel-electric by its ammeter. The state is here; what is still to be written:
//!
//! ```text
//! pub enum Step { Up, Hold, Down }
//! pub fn by_current(share: f64, rate: f64) -> Step
//! impl Ammeter { pub fn update(&mut self, share: f64, now: f64); pub fn advice(&self) -> Step }
//! ```

use serde::{Deserialize, Serialize};

/// The ammeter as he watches it (`ammeter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ammeter {
    /// The current by the setting of the relays: 1 where they trip.
    pub share: f64,
    /// How fast it changes \[1/s\].
    pub rate: f64,
    /// When he last looked \[s\].
    pub time: Option<f64>,
}
