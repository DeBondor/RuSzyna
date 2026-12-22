// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sm41/dieselcircuit.h, physics/components/sm41/exciterregulation.h, physics/components/sm41/fieldshuntsequence.h
//! The generator with an exciter and a regulator of carbon piles, as the SM41 has it.
//!
//! **Colleague A**: `sm41/dieselcircuit.cpp`, `sm41/exciterregulation.cpp`, `sm41/fieldshuntsequence.h`, `sm41/maincircuit.cpp`.

use super::compound::CompoundGeneratorState;
use super::grouped::GroupedState;
use crate::types::state_macro::state;

state! {
    /// The exciter and its regulator (`ExciterRegulation::State`).
    pub struct ExciterRegulationState {
        /// The stroke of the core of the regulator, 0 to 1.
        pub stroke: f64,
        /// The excitation.
        pub excitation: f64,
        /// The current of the shunt field \[A\].
        pub shunt_current: f64,
        /// The voltage fed back to the regulator \[V\].
        pub feedback_voltage: f64,
        /// The voltage of the exciter \[V\].
        pub voltage: f64,
        /// The current of the branch of the shunt field \[A\].
        pub shunt_branch_current: f64,
    }

    /// The contactors shunting the fields one after another (`FieldShuntSequence::State`).
    pub struct FieldShuntState {
        /// The relay picked up.
        pub picked_up: bool,
        /// The sequence runs.
        pub running: bool,
        /// The contactors closed.
        pub closed: [bool; 2],
        /// The time of the sequence \[s\].
        pub timer: f64,
        /// The time to the next contactor \[s\].
        pub next_timer: f64,
        /// The heat of the thermal relay.
        pub heat: f64,
        /// The thermal relay tripped.
        pub tripped: bool,
    }

    /// The whole circuit (`sm41::DieselElectricCircuit::State`).
    pub struct ExciterState {
        /// The generator.
        pub generator: CompoundGeneratorState,
        /// The exciter.
        pub excitation: ExciterRegulationState,
        /// The shunting of the fields.
        pub shunting: FieldShuntState,
        /// A slip latched the relay.
        pub slip_latched: bool,
        /// The motors.
        pub shared: GroupedState,
    }
}
