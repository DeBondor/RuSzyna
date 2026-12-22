// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/groupedmotors/seriesmotorgroups.h, physics/components/groupedmotors/groupedcircuit.h
//! Series motors in groups on one generator: the part the circuits of three locomotives share.
//!
//! **Colleague A**: `seriesmotorgroups.cpp`, `groupedcircuit.cpp`, `groupedmaincircuit.cpp`, `measuredcurve.h`.

use super::MAX_MOTORS;
use crate::types::state_macro::state;

/// The most groups of motors (`SeriesMotorGroups::maxGroups`).
pub const MAX_GROUPS: usize = 4;

/// The temperature the windings start with \[degrees C\].
const START_TEMPERATURE: f64 = 20.0;

state! {
    /// The motors (`SeriesMotorGroups::State`).
    pub struct MotorGroupsState {
        /// The current of each group \[A\].
        pub currents: [f64; MAX_GROUPS],
        /// The temperature of the armature of each motor \[degrees C\].
        pub temperatures: [f64; MAX_MOTORS] = [START_TEMPERATURE; MAX_MOTORS],
        /// The overcurrent relay of each group tripped.
        pub tripped: [bool; MAX_GROUPS],
        /// The voltage of the generator in the last step \[V\].
        pub voltage: f64,
        /// The temperature of the field of each motor \[degrees C\].
        pub field_temperatures: [f64; MAX_MOTORS] = [START_TEMPERATURE; MAX_MOTORS],
        /// The current of the bridge between the groups \[A\].
        pub bridge_current: f64,
        /// How long the bridge has carried it \[s\].
        pub bridge_timer: f64,
    }

    /// What the last step gave (`SeriesMotorGroups::Result`).
    pub struct MotorGroupsResult {
        /// The current of the generator \[A\].
        pub current: f64,
        /// The voltage of the generator \[V\].
        pub voltage: f64,
        /// The moment of each motor \[N m\], in the direction it drives in.
        pub moments: [f64; MAX_MOTORS],
    }

    /// What takes the load off the engine (`GroupedCircuit::Protections`).
    pub struct IdleCauses {
        /// An overcurrent relay of a group.
        pub overcurrent: bool,
        /// The temperature of the water.
        pub water_temperature: bool,
        /// The temperature of the oil.
        pub oil_temperature: bool,
        /// The brake pipe emptied.
        pub pipe_pressure: bool,
        /// The vigilance device or the cab signal braking.
        pub security: bool,
    }

    /// The shared part of a circuit (`GroupedCircuit::SharedState`).
    pub struct GroupedState {
        /// The motors.
        pub groups: MotorGroupsState,
        /// What holds the engine without load.
        pub idle_causes: IdleCauses,
        /// The result of the last step.
        pub last: MotorGroupsResult,
        /// The power taken from the shaft of the engine \[W\].
        pub shaft_power: f64,
    }
}
