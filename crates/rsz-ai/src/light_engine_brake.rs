// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/lightenginebrake.h
//! Whether a light engine is braked with its independent brake, or as a train. The types are here; what is still to be written,
//! for `inc_brake` and `dec_brake` of [`crate::controls`]:
//!
//! ```text
//! pub fn stays_light(side: &Neighbour) -> bool
//! pub fn train_brake_acts(distributor: &Distributor, working: f64) -> bool   // within 0.5 bar of the working pressure, the margin of brake_charge
//! pub fn is_independent(blended: bool, train_brake_acts: bool) -> bool
//! ```

/// What is coupled to an end of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Neighbour {
    /// There is one.
    pub present: bool,
    /// Coupled by the control cable.
    pub control: bool,
    /// It has power.
    pub powered: bool,
}

/// What the distributor of a vehicle has to brake with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Distributor {
    /// The pressure in its control reservoir, or in the auxiliary one if it has none \[bar\].
    pub reservoir: f64,
    /// It has a control reservoir.
    pub control: bool,
    /// The brake is on, or in lap.
    pub applied: bool,
}
