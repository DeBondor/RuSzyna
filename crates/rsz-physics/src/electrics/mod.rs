// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp, physics/components/lowvoltage.h, physics/components/pantographs.h
//! The battery, the converter, the pantographs, the generator set, the lights and the heating, and the power which goes
//! along the train. **Part B.**
//!
//! | module | what |
//! | --- | --- |
//! | [`battery`] | the battery, what drains and charges it, its switch |
//! | [`pantographs`], [`pantograph_air`] | the valves of the pantographs, their air, the small compressor, the pressure switch |
//! | [`main_switch`] | the line breaker: its switch and what lets it close |
//! | [`converter`] | the converter with its overload relay |
//! | [`sources`] | the voltages of the sources, the main circuit, the current from the wire |
//! | [`train_line`] | the voltages and the currents which go along the train |
//! | [`genset`] | the generator set of a dual-mode vehicle |
//! | [`heating`], [`lights`], [`energy`] | the heating of the train, the lights, the energy meter |
//!
//! A neighbour is read through [`crate::fleet::Turn::coupled`]: `ConnectedPowerCoupling` of the original is the coupler which
//! faces this vehicle ([`crate::fleet::Shown::coupler`]), and what goes through it to the next one is on its far end.

pub mod battery;
pub mod converter;
pub mod energy;
pub mod genset;
#[cfg(test)]
mod genset_tests;
pub mod heating;
pub mod lights;
#[cfg(test)]
mod line_tests;
pub mod main_switch;
pub mod pantograph_air;
pub mod pantographs;
pub mod sources;
pub mod state;
#[cfg(test)]
mod tests;
pub mod train_line;

use crate::definition::VehicleDefinition;
use state::{ElectricState, LowVoltage};

pub use battery::{battery_switch, low_voltage_power_check, update_battery_voltage};
pub use converter::{converter_check, converter_switch};
pub use energy::count_energy;
pub use genset::{genset_auxiliary_power, genset_check, genset_fuel, genset_switch};
pub use heating::{heating_check, heating_switch, heating_switch_local};
pub use lights::{
    compartment_lights_switch, compartment_lights_switch_off, lights_check, step_dimmer_position,
};
pub use main_switch::{main_switch, main_switch_local, mains_check};
pub use pantograph_air::update_pantograph_volume;
pub use pantographs::{
    drop_all_pantographs, operate_pantograph_valve, operate_pantographs_valve, pantographs_check,
};
pub use sources::{
    catenary_current, collector_max_voltage, collector_min_voltage, engine_source_voltage,
    genset_traction_power_limit, main_circuit_powered, select_supply_system, traction_supply_min_voltage,
    traction_supply_trip_voltage, traction_supply_voltage,
};
pub use train_line::{
    all_power_couplers_check, power_couplers_check, trainset_high_voltage, trainset_voltage,
};

/// The electric equipment of a vehicle as it is put down.
pub(crate) fn initial(definition: &VehicleDefinition) -> ElectricState {
    let fiz = &definition.fiz;
    let mut state = ElectricState::default();
    state.low_voltage.battery_voltage = fiz.power.battery_voltage;
    state.genset.fuel_level = fiz
        .power
        .genset
        .as_ref()
        .map_or(0.0, |genset| genset.fuel_capacity);
    if fiz.lights.preset_positions > 0 {
        state.lights.position = fiz.lights.default_preset;
    }
    // Behind a dimmer switch of its own (`ModernDimmer`) the vehicle starts at the first position; its cab sets the default
    // one when the driver comes in.
    if !fiz.control.switches.modern_dimmer {
        state.lights.dimmer = fiz.lights.default_dimmer;
    }
    state
}

/// The low voltage circuits after the step (`LowVoltageSupply::SetSupply`): the 24 V one by its voltage \[V\], the 110 V one as
/// given.
pub fn set_supply(low_voltage: &mut LowVoltage, volts_24: f64, available_110: bool) {
    low_voltage.voltage_24v = volts_24;
    low_voltage.power_24v = volts_24 > 0.0;
    low_voltage.power_110v = available_110;
}
