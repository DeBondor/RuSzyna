// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (PantographsCheck, OperatePantographsValve, OperatePantographValve, DropAllPantographs)
//! The valves of the pantographs and their switches.

use rsz_core::End;
use rsz_vehicle_def::fiz::{Start, Valve};

use super::state::PantographValve;
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::definition::VehicleDefinition;
use crate::fleet::{Own, Turn};
use crate::types::{Operation, Scope};

/// How a valve is worked, and whether the low voltage it needs is there.
struct Drive {
    /// Without the low voltage the spring closes it.
    held: bool,
    automatic: bool,
    /// By hand, and there is the power to do it.
    by_hand: bool,
    powered: bool,
}

impl Drive {
    fn of(valve: &Valve, low_voltage: bool) -> Self {
        let powered = !valve.solenoid || low_voltage;
        Self {
            held: !valve.spring || powered,
            automatic: matches!(valve.start, Start::Automatic | Start::Mixed),
            by_hand: matches!(valve.start, Start::Manual | Start::Mixed) && powered,
            powered,
        }
    }
}

/// The pantographs go up and down with their valves.
pub fn pantographs_check(turn: &mut Turn<'_, '_>, _dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let starts = &definition.fiz.control.starts;
    let electrics = &mut state.electrics;
    let low_voltage = electrics.low_voltage.is_available();

    let drive = Drive::of(&starts.pantograph_ep_valve, low_voltage);
    let valve = &mut electrics.pantograph_air.valve;
    // the power changes its state, without it the valve only passes what it did
    valve.active = drive.held
        && !(drive.by_hand && valve.disabled)
        && (valve.active || (drive.powered && (drive.automatic || valve.enabled)));
    let air = valve.active;

    let drive = Drive::of(&starts.pantograph_valve, low_voltage);
    let all_down = electrics.pantograph_circuit.all_down;
    // fed through the closed line breaker where this comes first
    let fed = state.traction.main.line_breaker.closed || !starts.pantographs_require_line_breaker;
    let layout = definition
        .fiz
        .power
        .engine
        .collector()
        .map_or(0, |collector| collector.layout);
    for (bit, end) in [(1, End::Front), (2, End::Rear)] {
        let pantograph = &mut electrics.pantographs[end];
        let valve = &mut pantograph.valve;
        valve.active = drive.held
            && !(drive.by_hand && (valve.disabled || all_down))
            && fed
            && (valve.active || (drive.by_hand && valve.enabled) || (drive.automatic && drive.powered));
        pantograph.active = valve.active && air && layout & bit != 0;
    }
}

/// The vehicle takes its power through pantographs it has.
fn has_pantographs(definition: &VehicleDefinition) -> bool {
    let collector = definition.fiz.power.engine.collector();
    collector.is_some_and(|collector| collector.count > 0)
}

fn operate(valve: &mut PantographValve, operation: Operation) {
    match operation {
        Operation::None => (valve.enabled, valve.disabled) = (false, false),
        Operation::Enable => (valve.enabled, valve.disabled) = (true, false),
        Operation::Disable => (valve.enabled, valve.disabled) = (false, true),
        Operation::EnableOn => valve.enabled = true,
        Operation::EnableOff => valve.enabled = false,
        Operation::DisableOn => valve.disabled = true,
        Operation::DisableOff => valve.disabled = false,
    }
}

/// [`crate::VehicleCommand::OperatePantographsValve`]. Always done, as in the original.
pub fn operate_pantographs_valve(
    turn: &mut Turn<'_, '_>,
    operation: Operation,
    scope: Scope,
) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    if has_pantographs(definition) {
        operate(&mut state.electrics.pantograph_air.valve, operation);
    }
    let value = f64::from(operation.number());
    notify(turn, scope, WireCommand::PantographsValve, value);
    Ok(true)
}

/// [`crate::VehicleCommand::OperatePantographValve`]. Always done, as in the original.
pub fn operate_pantograph_valve(
    turn: &mut Turn<'_, '_>,
    end: End,
    operation: Operation,
    scope: Scope,
) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    if has_pantographs(definition) {
        operate(&mut state.electrics.pantographs[end].valve, operation);
    }
    // the operation, the end and the cab it was given in go along the train in eight bits
    let rear = if end == End::Front { 0 } else { 0x80 };
    let front_cab = if state.cab.active == -1 { 0 } else { 0x40 };
    let value = f64::from(rear + front_cab + operation.number());
    notify(turn, scope, WireCommand::PantographValve, value);
    Ok(true)
}

/// [`crate::VehicleCommand::DropAllPantographs`].
pub fn drop_all_pantographs(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let circuit = &mut turn.state_mut().electrics.pantograph_circuit;
    let before = std::mem::replace(&mut circuit.all_down, on);
    notify(
        turn,
        scope,
        WireCommand::PantographsAllDown,
        f64::from(u8::from(on)),
    );
    Ok(on != before)
}
