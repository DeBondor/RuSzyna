// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sp32/dieselcircuit.h, physics/components/sp32/fieldvoltagerelays.h
//! The alternator with a rectifier, as the SP32 has it.
//!
//! **Colleague A**: `sp32/dieselcircuit.cpp`, `sp32/fieldregulator.cpp`, `sp32/fieldvoltagerelays.h`,
//! `sp32/rectifiedalternator.h`, `sp32/maincircuit.cpp`.

use super::grouped::GroupedState;
use crate::types::state_macro::state;

state! {
    /// The relays shunting the fields by the voltage (`FieldVoltageRelays::State`).
    pub struct FieldVoltageState {
        /// The stage they are at.
        pub stage: i32,
        /// How long ago it changed \[s\].
        pub since_change: f64,
        /// How long the voltage has been low \[s\].
        pub low_time: f64,
    }

    /// The whole circuit (`sp32::DieselElectricCircuit::State`).
    pub struct AlternatorState {
        /// The position of the regulator of the field, 0 to 1.
        pub regulator: f64,
        /// The relays shunting the fields.
        pub voltage_relays: FieldVoltageState,
        /// The motors.
        pub shared: GroupedState,
    }
}
