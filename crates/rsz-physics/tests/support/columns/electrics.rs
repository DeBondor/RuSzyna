// SPDX-License-Identifier: MPL-2.0
//! The low voltage, the converter, the pantographs, the heating and the lights.

use rsz_core::End;

use super::{Column, columns, places};

pub const ALONE: &[Column] = columns! {
    "CompartmentLights.dimming" => |v| v.state.electrics.lights.compartment_dimming;
    "CompartmentLights.intensity" => |v| v.state.electrics.lights.compartment_intensity;
    "CompartmentLights.is_active" => |v| v.state.electrics.lights.compartments.active;
    "CompartmentLights.is_disabled" => |v| v.state.electrics.lights.compartments.disabled;
    "CompartmentLights.is_enabled" => |v| v.state.electrics.lights.compartments.enabled;
    "converter.allow" => |v| v.state.electrics.converter.allowed;
    "converter.allowLocal" => |v| v.state.electrics.converter.allowed_locally;
    "converter.overloaded" => |v| v.state.electrics.converter.overloaded;
    "converter.running" => |v| v.state.electrics.converter.running;
    "converter.startDelayTimer" => |v| v.state.electrics.converter.start_delay;
    "EnergyMeter.first" => |v| v.state.electrics.energy.drawn;
    "EnergyMeter.second" => |v| v.state.electrics.energy.returned;
    "Genset.fuel_level" => |v| v.state.electrics.genset.fuel_level;
    "HeatingPowerSource.EngineGenerator.revolutions" => |v| v.state.electrics.heating.generator_revolutions;
    "HeatingPowerSource.EngineGenerator.voltage" => |v| v.state.electrics.heating.generator_voltage;
    "lightsPos" => |v| v.state.electrics.lights.position;
    "lowVoltage.batteryOn" => |v| v.state.electrics.low_voltage.battery_on;
    "lowVoltage.batteryVoltage" => |v| v.state.electrics.low_voltage.battery_voltage;
    "lowVoltage.power110vAvailable" => |v| v.state.electrics.low_voltage.power_110v;
    "lowVoltage.power24vAvailable" => |v| v.state.electrics.low_voltage.power_24v;
    "lowVoltage.power24vVoltage" => |v| v.state.electrics.low_voltage.voltage_24v;
    "modernDimmerPosition" => |v| v.state.electrics.lights.dimmer;
    "pantographAir.compressorRunning" => |v| v.state.electrics.pantograph_air.compressor_running;
    "pantographAir.connectedToMainReservoir" => |v| v.state.electrics.pantograph_air.connected_to_main;
    "pantographAir.pressure" => |v| v.state.electrics.pantograph_air.pressure;
    "pantographAir.pressureLockActive" => |v| v.state.electrics.pantograph_air.pressure_lock;
    "pantographAir.pressureSwitchActive" => |v| v.state.electrics.pantograph_air.pressure_switch;
    "pantographAir.valve.is_active" => |v| v.state.electrics.pantograph_air.valve.active;
    "pantographAir.valve.is_disabled" => |v| v.state.electrics.pantograph_air.valve.disabled;
    "pantographAir.valve.is_enabled" => |v| v.state.electrics.pantograph_air.valve.enabled;
    "pantographAir.volume" => |v| v.state.electrics.pantograph_air.volume;
    "pantographCircuit.allDown" => |v| v.state.electrics.pantograph_circuit.all_down;
    "pantographCircuit.frontVoltage" => |v| v.state.electrics.pantograph_circuit.voltage[End::Front];
    "pantographCircuit.rearVoltage" => |v| v.state.electrics.pantograph_circuit.voltage[End::Rear];
    "pantographCircuit.supplyVoltage" => |v| v.state.electrics.pantograph_circuit.supply_voltage;
    "PowerCircuits.0.first" => |v| v.state.electrics.circuits.v24.voltage;
    "PowerCircuits.0.second" => |v| v.state.electrics.circuits.v24.current;
    "PowerCircuits.1.first" => |v| v.state.electrics.circuits.v110.voltage;
    "PowerCircuits.1.second" => |v| v.state.electrics.circuits.v110.current;
    "PowerCircuits.2.first" => |v| v.state.electrics.circuits.v3x400.voltage;
    "PowerCircuits.2.second" => |v| v.state.electrics.circuits.v3x400.current;
    "PowerCircuits.3.first" => |v| v.state.electrics.circuits.high.voltage;
    "PowerCircuits.3.second" => |v| v.state.electrics.circuits.high.current;
    "trainHeating.allow" => |v| v.state.electrics.heating.allowed;
    "trainHeating.on" => |v| v.state.electrics.heating.on;
};

/// Of both ends.
pub const ENDS: &[Column] = places! { [End::Front, End::Rear]
    "pantographs." ".is_active" => |v, end| v.state.electrics.pantographs[end].active;
    "pantographs." ".valve.is_active" => |v, end| v.state.electrics.pantographs[end].valve.active;
    "pantographs." ".valve.is_disabled" => |v, end| v.state.electrics.pantographs[end].valve.disabled;
    "pantographs." ".valve.is_enabled" => |v, end| v.state.electrics.pantographs[end].valve.enabled;
    "pantographs." ".voltage" => |v, end| v.state.electrics.pantographs[end].voltage;
};
