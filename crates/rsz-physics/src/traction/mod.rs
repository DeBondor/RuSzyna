// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp, physics/components/drive.cpp
//! The main circuit and the traction motors. **Part A.**
//!
//! | module | what it does |
//! | --- | --- |
//! | [`drive`] | the force of the step for each kind of engine, its voltage, its power, its ventilators |
//! | [`series`] | series motors with their resistors, their electrodynamic brake and their failures |
//! | [`induction`] | induction motors with their inverters, their speed control and their electrodynamic brake |
//! | [`circuits`] | the main circuits of a diesel-electric by their own parts, of the SM41, SP32, ST43 and ST44 |
//! | [`cut`] | the speeds the traction of induction motors is cut off over, and their shunting mode |
//! | [`field_shunting`] | the relays of field shunting of a diesel-electric |
//! | [`relays`] | the relays of the main circuit and their resets |
//! | [`switches`] | the thresholds of the relays, the source, the lever of the electrodynamic brake, motors taken out |
//! | [`blowers`] | the blowers of the motors |
//! | [`gauges`] | what the ammeters, the tachometers and the lamps of a cab show |
//!
//! The revolutions of the diesel engines and the forces of their transmissions are in [`crate::diesel`]; the drive calls them
//! there. The motors themselves, apart from the vehicle, are in `rsz_dynamics` (`series_motor`, `induction_motor`).

pub mod blowers;
pub mod circuits;
pub mod cut;
pub mod drive;
pub mod field_shunting;
pub mod gauges;
pub mod induction;
pub mod relays;
pub mod series;
pub mod state;
pub mod switches;
#[cfg(test)]
mod tests;
mod train_power;

use rsz_dynamics::induction_motor::InductionMotor;

use crate::definition::VehicleDefinition;
use circuits::CircuitState;
use state::TractionState;

pub use blowers::{
    motor_blower_power_available, motor_blowers_check, motor_blowers_switch, motor_blowers_switch_off,
};
pub use drive::{mains_power_available, traction_force, update_engine, update_engine_voltage};
pub use field_shunting::shunt_field_relays_check;
pub use relays::{fuse_off, fuse_on, overload_relay_high_threshold, relay_reset, universal_reset_button};
pub use series::current;
pub use switches::{
    current_switch, cut_off_engine, dec_dynamic_brake_level, dynamic_brake_level_set, dynamic_brake_ratio,
    dynamic_brake_switch, emergency_motors_switch, generator_position, inc_dynamic_brake_level,
    max_current_switch, min_current_switch, set_line_current_limit, switch_inverter, traction_mode_switch,
};

/// The motors and the main circuit of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition) -> TractionState {
    let series = &definition.fiz.series;
    let mut state = TractionState {
        min_current: series.min_current_low,
        max_current: series.max_current_low,
        induction: definition.induction.as_ref().map(InductionMotor::new),
        circuit: definition
            .fiz
            .diesel_electric
            .circuit
            .as_ref()
            .map(CircuitState::new),
        ..TractionState::default()
    };
    state.tuhex.sum = series.tuhex.sum;
    state
}
