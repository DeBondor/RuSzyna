// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st43/dieselcircuit.h, physics/components/st43/compoundgenerator.h, physics/components/st43/fieldweakeningrelays.h
//! The compound generator with a regulator of its field, as the ST43 has it.
//!
//! **Colleague A**: `st43/dieselcircuit.cpp`, `st43/compoundgenerator.cpp`, `st43/fieldregulator.cpp`,
//! `st43/fieldweakeningrelays.h`, `st43/maincircuit.cpp`.

use super::grouped::GroupedState;
use crate::types::state_macro::state;

state! {
    /// The generator (`CompoundGenerator::State`).
    pub struct CompoundGeneratorState {
        /// The current of the separate field \[A\].
        pub field_current: f64,
        /// The current of the shunt field \[A\].
        pub shunt_current: f64,
        /// The temperature of the windings \[degrees C\].
        pub temperature: f64 = 20.0,
    }

    /// The relays weakening the fields (`FieldWeakeningRelays::State`).
    pub struct FieldWeakeningState {
        /// The stage they are at.
        pub stage: i32,
        /// How long the next change has waited \[s\].
        pub timer: f64,
        /// The first drop out is still ahead.
        pub first_drop: bool = true,
        /// Held at the stage.
        pub held: bool,
    }

    /// The whole circuit (`st43::DieselElectricCircuit::State`).
    pub struct CompoundState {
        /// The generator.
        pub generator: CompoundGeneratorState,
        /// The position of the regulator of the field, 0 to 1.
        pub regulator: f64,
        /// The relays weakening the fields.
        pub weakening: FieldWeakeningState,
        /// The motors.
        pub shared: GroupedState,
    }
}
