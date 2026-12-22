// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (LoadAmount, LoadType, LoadStatus)
//! The load and its exchange at a stop.

use rsz_vehicle_def::fiz::AcceptedLoad;

use crate::types::LoadExchange;
use crate::types::state_macro::state;

state! {
    /// What the vehicle carries.
    pub struct LoadState {
        /// How much: tonnes, or pieces, by `LoadQuantity` of the definition (`LoadAmount`).
        pub amount: f32,
        /// What, one of the kinds the definition accepts; none for an empty name (`LoadType`).
        pub kind: Option<AcceptedLoad>,
        /// The most of it, in the same units; starts with that of the definition (`MaxLoad`).
        pub capacity: f32,
        /// The exchange under way (`LoadStatus`).
        pub exchange: LoadExchange,
        /// How long the exchange has lasted since its last step \[s\] (`LastLoadChangeTime`).
        pub since_change: f64,
    }
}
