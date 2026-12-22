// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st44/maincircuit.h, physics/components/st44/selectiveexcitation.h, physics/components/st44/tractioncircuit.h
//! The selective excitation with a magnetic amplifier, as the ST44 has it.
//!
//! **Colleague A**: `st44/maincircuit.cpp`, `st44/selectiveexcitation.cpp`, `st44/tractioncircuit.cpp`.

use crate::types::state_macro::state;

/// The most motors of this circuit (`TractionCircuit::maxMotors`).
pub const MAX_MOTORS: usize = 12;

state! {
    /// The excitation (`SelectiveExcitation::State`).
    pub struct SelectiveExcitationState {
        /// The output of the amplifier.
        pub output: f64,
        /// The current of the field of the generator \[A\].
        pub field_current: f64,
        /// The voltage of the exciter \[V\].
        pub exciter_voltage: f64,
        /// The voltage of the stabilising transformer \[V\].
        pub stabilising: f64,
        /// The position of the core of the induction transducer, 0 to 1.
        pub core: f64 = 1.0,
    }

    /// The motors on the generator (`TractionCircuit::State`).
    pub struct TractionCircuitState {
        /// The current of each motor \[A\]; as many as the circuit has.
        pub currents: Vec<f64>,
        /// The temperature of each motor \[degrees C\].
        pub temperatures: Vec<f64>,
        /// The temperature of the generator \[degrees C\].
        pub generator_temperature: f64 = 20.0,
        /// The slip relay is on.
        pub slipping: bool,
        /// The voltage of the generator \[V\].
        pub voltage: f64,
        /// Its current \[A\].
        pub current: f64,
        /// Its electromotive force \[V\].
        pub emf: f64,
    }

    /// The whole circuit (`st44::MainCircuit`).
    pub struct SelectiveState {
        /// The excitation.
        pub excitation: SelectiveExcitationState,
        /// The motors.
        pub motors: TractionCircuitState,
        /// The stage of field shunting as the relays of the vehicle set it.
        pub stage: i32,
        /// The revolutions of the engine at the last step \[1/s\].
        pub revolutions: f64,
    }
}
