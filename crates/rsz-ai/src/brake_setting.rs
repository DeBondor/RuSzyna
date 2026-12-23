// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakesetting.h
//! The brake setting (G, P, R, Mg) of every vehicle of a train, by the rules of the brake instruction Cw-1. The types are here;
//! what is still to be written, from `vehicle/brakesetting.cpp`, for `auto_rewident` and `reinspect_brakes` of
//! [`crate::consist`]:
//!
//! ```text
//! pub const WAGONS_ON_G: usize = 5;                                   // next to the locomotive in a FreightGp train
//! impl TrainSetting { pub fn by_rules(train: &[Vehicle]) -> Self; pub fn is_passenger(self) -> bool }
//! pub fn choose(train: &[Vehicle], runs_as_train: bool) -> Vec<Choice>
//! pub fn choose_as_before(train: &[Vehicle]) -> Vec<Choice>           // `ai.brakesetting.cw1 no`, Settings::brakes_by_the_rules
//! pub fn runs_as_train(orders: Orders) -> bool
//! pub fn inspects_train(orders: Orders, coupled: bool) -> bool        // Driver::check_vehicles has it written out
//! pub fn at_standstill(speed: f64) -> bool
//! pub fn describe(definition: &VehicleDefinition, state: &VehicleState, driven: bool, working: bool) -> Vehicle
//! pub fn works(driven: bool, crew_drives: bool, multiple_control: bool) -> bool
//! pub fn apply(scene: &mut Scene, vehicle: VehicleId, choice: Choice, standstill: bool) -> bool  // one was left for later
//! ```

use rsz_brakes::BrakeDelays;
use serde::{Deserialize, Serialize};

/// What the rules ask of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vehicle {
    /// The settings it has.
    pub delays: BrakeDelays,
    /// A locomotive or a powered unit, and no wagon.
    pub powered: bool,
    /// Its length \[m\].
    pub length: f64,
    /// Its mass with the load \[kg\].
    pub mass: f64,
    /// Its brake is cut out for a reason of its own: damage, the scenery, a person.
    pub cut_out: bool,
    /// The train is driven from it: its brake is never cut out.
    pub driven: bool,
    /// A powered one hauled dead: it counts into the length and the mass of the train.
    pub hauled: bool,
}

/// The kind of a train by its brakes (`train_setting`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrainSetting {
    /// No wagons: R where there is one, else P.
    LightEngine,
    /// A passenger train on R, the vehicles with Mg on R+Mg.
    PassengerR,
    /// A passenger train on P.
    PassengerP,
    /// A goods train on P: the locomotives on G, the wagons on P.
    FreightP,
    /// The locomotives and the first five wagons on G, the rest on P.
    FreightGp,
    /// All on G.
    FreightG,
}

/// What is done with a vehicle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Choice {
    /// It stays as it is.
    Keep,
    /// It gets this setting.
    Set(BrakeDelays),
    /// Its brake is cut out.
    CutOut,
}
