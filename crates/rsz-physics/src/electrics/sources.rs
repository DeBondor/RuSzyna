// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (TractionSourceVoltage, TractionSupplyVoltage, TractionSupplyMinVoltage, TractionSupplyTripVoltage, selectSupplySystem, GensetTractionPowerLimit, EnginePowerSourceVoltage, MainCircuitPowered, CatenaryCurrent), physics/vehicle.h (GensetSelected, IsVehicleEIMBrakingFactor)
//! Where the traction and the main circuit take their voltage from, and what they draw from the wire.

use rsz_dynamics::induction_motor::pick_supply_system;
use rsz_vehicle_def::fiz::{self, SourceKind};

use super::train_line::trainset_high_voltage;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::numbers::max;
use crate::state::VehicleState;
use crate::types::TractionMode;

/// The traction selector of a dual-mode vehicle is on the generator set (`GensetSelected`).
pub fn genset_selected(state: &VehicleState) -> bool {
    state.electrics.traction_mode == TractionMode::Genset
}

/// The voltage of the source of the vehicle itself, the pantographs or the generator set, as the selector stands \[V\]
/// (`TractionSourceVoltage`).
pub fn traction_source_voltage(state: &VehicleState) -> f64 {
    if genset_selected(state) {
        state.electrics.genset.voltage
    } else {
        state.electrics.pantograph_circuit.supply_voltage
    }
}

/// The voltage the traction gets, from the source of the vehicle or through the train \[V\] (`TractionSupplyVoltage`).
pub fn traction_supply_voltage(turn: &Turn<'_, '_>) -> f64 {
    max(trainset_high_voltage(turn), traction_source_voltage(turn.state()))
}

/// The voltage under which the line breaker opens \[V\] (`TractionSupplyMinVoltage`).
pub fn traction_supply_min_voltage(turn: &Turn<'_, '_>) -> f64 {
    let power = &turn.definition().fiz.power;
    if genset_selected(turn.state()) {
        0.5 * power.genset.as_ref().map_or(0.0, |genset| genset.voltage)
    } else {
        collector_min_voltage(turn.definition(), turn.state())
    }
}

/// The lowest voltage of the pantographs \[V\], by the supply system the vehicle is set to.
pub fn collector_min_voltage(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    match definition.supply_system(state.traction.supply_system) {
        Some(system) => system.min_voltage,
        None => definition
            .fiz
            .power
            .engine
            .collector()
            .map_or(0.0, |collector| collector.min_voltage),
    }
}

/// The highest voltage of the pantographs \[V\], by the supply system the vehicle is set to.
pub fn collector_max_voltage(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    match definition.supply_system(state.traction.supply_system) {
        Some(system) => system.max_voltage,
        None => definition
            .fiz
            .power
            .engine
            .collector()
            .map_or(0.0, |collector| collector.max_voltage),
    }
}

/// The voltage over which the line breaker of an induction motor drive opens \[V\] (`TractionSupplyTripVoltage`).
pub fn traction_supply_trip_voltage(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    match definition.supply_system(state.traction.supply_system) {
        Some(system) => system.trip_voltage,
        None => fiz::trip_voltage(
            definition.fiz.power.trip_voltage,
            collector_max_voltage(definition, state),
        ),
    }
}

/// A vehicle for more than one supply system set to that of the voltage it gets, or to none on its generator set, while its
/// line breaker is open (`selectSupplySystem`).
pub fn select_supply_system(turn: &mut Turn<'_, '_>) {
    if turn.definition().supply_systems.is_empty() || turn.state().traction.main.line_breaker.closed {
        return;
    }
    if genset_selected(turn.state()) {
        turn.state_mut().traction.supply_system = 0;
        return;
    }
    let voltage = traction_supply_voltage(turn);
    let systems = &turn.definition().supply_systems;
    let picked = pick_supply_system(systems, voltage).and_then(|index| systems.get(index));
    if let Some(number) = picked.map(|system| system.number) {
        turn.state_mut().traction.supply_system = number;
    }
}

/// The most power the generator set leaves for the traction \[kW\] at the wheels; without it no limit
/// (`GensetTractionPowerLimit`).
pub fn genset_traction_power_limit(turn: &Turn<'_, '_>) -> f64 {
    if !genset_selected(turn.state()) {
        return f64::MAX;
    }
    turn.definition()
        .fiz
        .power
        .genset
        .as_ref()
        .map_or(0.0, |genset| turn.state().electrics.genset.traction_power(genset))
}

/// The voltage of the source of the engine \[V\] (`EnginePowerSourceVoltage`).
pub fn engine_source_voltage(turn: &Turn<'_, '_>) -> f64 {
    match turn.definition().fiz.power.engine.kind {
        SourceKind::CurrentCollector => traction_supply_voltage(turn),
        SourceKind::Accumulator => turn.state().electrics.low_voltage.voltage_24v,
        _ => 0.0,
    }
}

/// Whether the main circuit feeds what runs on it: the converter, a compressor, the heating, the blowers, the motors
/// (`MainCircuitPowered`).
pub fn main_circuit_powered(turn: &Turn<'_, '_>) -> bool {
    if !turn.state().traction.main.line_breaker.closed {
        return false;
    }
    if !turn
        .definition()
        .fiz
        .control
        .starts
        .pantographs_require_line_breaker
        || !turn.definition().has_collectors()
    {
        // the closed breaker says it all: it opens without the voltage, and an engine which runs is its own supply
        return true;
    }
    // closed ahead of the pantographs the breaker holds without the voltage
    engine_source_voltage(turn) >= traction_supply_min_voltage(turn)
}

/// -1 for an induction drive which gives current back, 0 for one braking on its resistors, otherwise 1
/// (`IsVehicleEIMBrakingFactor`).
pub fn induction_braking_factor(state: &VehicleState) -> f64 {
    if state.air.brakes.electrodynamic.on && state.traction.resistors_on {
        return 0.0;
    }
    let returns = state
        .traction
        .induction
        .as_ref()
        .is_some_and(|motor| motor.state.line_current < 0.0);
    if returns { -1.0 } else { 1.0 }
}

/// The current the vehicle draws from the wire if its pantographs touch it \[A\]: that of the traction and that of the heating.
/// On the generator set only a heating straight from the pantographs is left (`CatenaryCurrent`).
pub fn catenary_current(turn: &Turn<'_, '_>) -> f64 {
    let state = turn.state();
    let traction = &state.traction;
    if genset_selected(state) {
        let from_wire = turn.definition().fiz.power.heating.kind == SourceKind::CurrentCollector;
        return if from_wire { traction.line_current } else { 0.0 };
    }
    let on_resistors = state.air.brakes.electrodynamic.on && traction.resistors_on;
    let drawn = if on_resistors {
        0.0
    } else {
        traction.total_current.abs() * induction_braking_factor(state)
    };
    drawn + traction.line_current
}
