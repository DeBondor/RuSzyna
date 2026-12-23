// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (WaterPumpCheck, WaterHeaterCheck, FuelPumpCheck, OilPumpCheck and the switches)
//! The pumps of a diesel engine and the heater of its water: what runs them, and their switches in the cab.

use rsz_vehicle_def::fiz::Start;

use super::numbers::lerp32;
use super::rows::engine_rpm_ratio;
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::Scope;

/// The least pressure of the oil of a definition which gives none \[MPa\].
const LEAST_OIL_PRESSURE: f32 = 0.15;

/// The 24 V or the 110 V circuits have their voltage.
fn powered(state: &VehicleState) -> bool {
    let supply = &state.electrics.low_voltage;
    supply.power_24v || supply.power_110v
}

/// Whether a pump of the start is asked to run: the manual one by its switch, the automatic one by the engine, the one
/// with the automatic fallback by either (`pumpDemanded`).
fn demanded(start: Start, by_hand: bool, by_engine: bool) -> bool {
    match start {
        Start::Manual => by_hand,
        Start::Automatic => by_engine,
        Start::Mixed => by_hand || by_engine,
        _ => false,
    }
}

/// The water pump in the step (`WaterPumpCheck`).
pub(super) fn check_water_pump(definition: &VehicleDefinition, state: &mut VehicleState) {
    let powered = powered(state);
    let diesel = &mut state.diesel;
    let pump = &mut diesel.water_pump;
    // the breaker counts with the start by the battery too, as the SM42 has it
    pump.active = powered
        && diesel.water_pump_breaker
        && !pump.disabled
        && (pump.active || pump.enabled || definition.fiz.control.starts.water_pump == Start::Battery);
}

/// The water heater in the step (`WaterHeaterCheck`). It burns out working while no water flows.
pub(super) fn check_water_heater(definition: &VehicleDefinition, state: &mut VehicleState) {
    let powered = powered(state);
    let limits = &definition.fiz.diesel;
    let diesel = &mut state.diesel;
    let water = diesel.heat.gauge;
    let heater = &mut diesel.water_heater;
    heater.active = !heater.damaged
        && powered
        && heater.enabled
        && heater.breaker
        && (heater.active || limits.heater_min_temperature < 0.0 || water < limits.heater_min_temperature);
    heater.damaged = heater.damaged || (heater.active && !diesel.water_pump.active);
    if limits.heater_max_temperature > 0.0 && water > limits.heater_max_temperature {
        heater.active = false;
    }
}

/// The fuel pump in the step (`FuelPumpCheck`).
pub(super) fn check_fuel_pump(definition: &VehicleDefinition, state: &mut VehicleState) {
    let powered = powered(state);
    let running = state.traction.main.line_breaker.closed;
    let asked = state.diesel.engine.startup_requested || running;
    let pump = &mut state.diesel.fuel_pump;
    pump.active = powered
        && !pump.disabled
        && (pump.active
            || demanded(
                definition.fiz.control.starts.fuel_pump,
                pump.enabled,
                asked,
            ));
}

/// The oil pump in the step, and the pressure of the oil, which the running engine makes by itself (`OilPumpCheck`).
pub(super) fn check_oil_pump(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let powered = powered(state);
    let running = state.traction.main.line_breaker.closed;
    let revolutions = state.traction.revolutions;
    let share = engine_rpm_ratio(definition, state) as f32;
    let asked = state.diesel.engine.startup_requested;
    let engine = &definition.fiz.diesel;
    let pump = &mut state.diesel.oil_pump;
    pump.active = powered
        && !running
        && !pump.disabled
        && (pump.active || demanded(definition.fiz.control.starts.oil_pump, pump.enabled, asked));
    let least = if engine.min_oil_pressure > 0.0 {
        engine.min_oil_pressure
    } else {
        LEAST_OIL_PRESSURE
    };
    pump.pressure_target = if revolutions > 0.1 {
        lerp32(least, engine.max_oil_pressure, share) * pump.amount
    } else if pump.active {
        // slight pressure margin to give time to switch off the pump and start the engine
        (least + 0.1).min(engine.max_oil_pressure)
    } else {
        0.0
    };
    let rate = if revolutions > 5.0 { 0.05 } else { 0.035 };
    if pump.pressure < pump.pressure_target {
        pump.pressure = pump
            .pressure_target
            .min((f64::from(pump.pressure) + rate * dt) as f32);
    }
    if pump.pressure > pump.pressure_target {
        pump.pressure = pump
            .pressure_target
            .max((f64::from(pump.pressure) - rate * 0.5 * dt) as f32);
    }
    pump.pressure = pump.pressure.clamp(0.0, 1.5);
}

/// Sets a switch, sends its command along the train, and tells whether the switch moved. Which switch it is, `switch` says.
fn throw(
    turn: &mut Turn<'_, '_>,
    on: bool,
    scope: Scope,
    command: WireCommand,
    switch: impl Fn(&mut VehicleState) -> &mut bool,
) -> CommandResult {
    let before = std::mem::replace(switch(turn.state_mut()), on);
    notify(turn, scope, command, if on { 1.0 } else { 0.0 });
    // the state after the command went round, as the original compares it
    Ok(*switch(turn.state_mut()) != before)
}

/// [`crate::VehicleCommand::FuelPumpSwitch`]. An automatic pump ignores its switches.
pub fn fuel_pump_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.fuel_pump == Start::Automatic {
        return Ok(false);
    }
    throw(turn, on, scope, WireCommand::FuelPumpSwitch, |state| {
        &mut state.diesel.fuel_pump.enabled
    })
}

/// [`crate::VehicleCommand::FuelPumpSwitchOff`].
pub fn fuel_pump_switch_off(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.fuel_pump == Start::Automatic {
        return Ok(false);
    }
    throw(turn, on, scope, WireCommand::FuelPumpSwitchOff, |state| {
        &mut state.diesel.fuel_pump.disabled
    })
}

/// [`crate::VehicleCommand::OilPumpSwitch`]. An automatic pump ignores its switches.
pub fn oil_pump_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.oil_pump == Start::Automatic {
        return Ok(false);
    }
    throw(turn, on, scope, WireCommand::OilPumpSwitch, |state| {
        &mut state.diesel.oil_pump.enabled
    })
}

/// [`crate::VehicleCommand::OilPumpSwitchOff`].
pub fn oil_pump_switch_off(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.oil_pump == Start::Automatic {
        return Ok(false);
    }
    throw(turn, on, scope, WireCommand::OilPumpSwitchOff, |state| {
        &mut state.diesel.oil_pump.disabled
    })
}

/// [`crate::VehicleCommand::WaterPumpBreakerSwitch`].
pub fn water_pump_breaker_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    throw(
        turn,
        on,
        scope,
        WireCommand::WaterPumpBreakerSwitch,
        |state| &mut state.diesel.water_pump_breaker,
    )
}

/// [`crate::VehicleCommand::WaterPumpSwitch`]. A pump started by the battery ignores its switches.
pub fn water_pump_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.water_pump == Start::Battery {
        return Ok(false);
    }
    throw(turn, on, scope, WireCommand::WaterPumpSwitch, |state| {
        &mut state.diesel.water_pump.enabled
    })
}

/// [`crate::VehicleCommand::WaterPumpSwitchOff`].
pub fn water_pump_switch_off(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if turn.definition().fiz.control.starts.water_pump == Start::Battery {
        return Ok(false);
    }
    throw(turn, on, scope, WireCommand::WaterPumpSwitchOff, |state| {
        &mut state.diesel.water_pump.disabled
    })
}

/// [`crate::VehicleCommand::WaterHeaterBreakerSwitch`].
pub fn water_heater_breaker_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    throw(
        turn,
        on,
        scope,
        WireCommand::WaterHeaterBreakerSwitch,
        |state| &mut state.diesel.water_heater.breaker,
    )
}

/// [`crate::VehicleCommand::WaterHeaterSwitch`].
pub fn water_heater_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    throw(turn, on, scope, WireCommand::WaterHeaterSwitch, |state| {
        &mut state.diesel.water_heater.enabled
    })
}

/// [`crate::VehicleCommand::WaterCircuitsLinkSwitch`]. There is nothing to join with a single circuit.
pub fn water_circuits_link_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    if !turn.definition().fiz.diesel.heat.auxiliary_circuit {
        return Ok(false);
    }
    throw(
        turn,
        on,
        scope,
        WireCommand::WaterCircuitsLinkSwitch,
        |state| &mut state.diesel.water_circuits_link,
    )
}
