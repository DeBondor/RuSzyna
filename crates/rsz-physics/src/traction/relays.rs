// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (FuseOff, FuseOn, FuseFlagCheck, RelayReset, UniversalResetButton, IsMotorOverloadRelayHighThresholdOn), physics/components/drive.cpp (CheckVoltageRelays), physics/components/maincircuit.h (LineContactors, ProtectionRelays)
//! The relays of the main circuit: those by the voltage, the overload relay of the motors with its fuse, and what resets
//! them. The ground relay in the step is with the low voltage, in [`crate::electrics`], the pressure switch with the line
//! contactors, in [`crate::controllers::connectors`].

use rsz_vehicle_def::fiz::{EngineKind, SourceKind, Start, TrainKind};

use super::drive::line_contactors_position;
use crate::commands::relay::notify;
use crate::commands::{CommandResult, WireCommand};
use crate::controllers::{self, positions};
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::event::{Event, VehicleSound};
use crate::fleet::{Own, Turn};
use crate::state::VehicleState;
use crate::types::{Faults, Relays, Scope};

/// How much over the highest voltage of the definition the line breaker of an induction drive still holds \[V\].
const INDUCTION_OVERVOLTAGE: f64 = 200.0;

/// The line breaker opened by a voltage out of the range of the motors, and the line contactors of a diesel-electric
/// (`CheckVoltageRelays`).
pub(super) fn check_voltage_relays(turn: &mut Turn<'_, '_>) {
    match turn.definition().engine() {
        EngineKind::ElectricSeriesMotor => check_series_relays(turn),
        EngineKind::ElectricInductionMotor => check_induction_voltage(turn),
        EngineKind::DieselElectric => check_generator_contactors(turn),
        _ => {}
    }
}

/// The line breaker opens, of a multiple unit in the whole of it. Returns whether it was closed.
fn open_line_breaker(turn: &mut Turn<'_, '_>) -> bool {
    let unit = turn.definition().train_kind() == TrainKind::Emu;
    let scope = if unit { Scope::Unit } else { Scope::Local };
    electrics::main_switch(turn, false, scope) == Ok(true)
}

fn check_series_relays(turn: &mut Turn<'_, '_>) {
    let train = electrics::trainset_high_voltage(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    let voltage = train.max(state.electrics.pantograph_circuit.supply_voltage);
    let ahead_of_pantographs = definition.fiz.control.starts.pantographs_require_line_breaker;
    // Where the line breaker holds without a voltage, closed ahead of the pantographs, the undervoltage relay opens the line
    // contactors instead. It picks up again only with the master controller back where a start begins, as the breaker it
    // stands in for wouldn't close on a running position either: at zero, or on the first position, where the line contactors
    // close on any start, and where a driver waits for them.
    let may_pick_up = !ahead_of_pantographs
        || state.traction.main.relays.undervoltage_holds
        || positions::power_position(definition, state) <= 1;
    let relays = &mut state.traction.main.relays;
    (relays.undervoltage_holds, relays.overvoltage_holds) = match definition.fiz.power.engine.collector() {
        Some(collector) if definition.fiz.power.engine.kind == SourceKind::CurrentCollector => (
            voltage >= collector.min_voltage && may_pick_up,
            voltage <= collector.max_voltage || !collector.overvoltage_relay,
        ),
        _ => (true, true),
    };
    let trips = (!relays.undervoltage_holds && !ahead_of_pantographs) || !relays.overvoltage_holds;
    if state.traction.main.line_breaker.closed && trips && open_line_breaker(turn) {
        turn.emit(Event::OutOfTheOrdinary);
    }
}

/// The source is that the traction selector of a dual-mode vehicle chose.
fn check_induction_voltage(turn: &mut Turn<'_, '_>) {
    if !turn.state().traction.main.line_breaker.closed {
        return;
    }
    let voltage = electrics::traction_supply_voltage(turn);
    let least = electrics::traction_supply_min_voltage(turn);
    let fiz = &turn.definition().fiz;
    let most = fiz
        .power
        .engine
        .collector()
        .map_or(0.0, |collector| collector.max_voltage);
    let too_low = voltage < least && !fiz.control.starts.pantographs_require_line_breaker;
    if too_low || voltage > most + INDUCTION_OVERVOLTAGE {
        open_line_breaker(turn);
    }
}

/// The line contactors of a diesel-electric. They close only on the position which closes them, and stay closed over it; the
/// overspeed relay holding its cut keeps them open.
fn check_generator_contactors(turn: &mut Turn<'_, '_>) {
    let Own {
        definition, state, ..
    } = turn.own();
    let closing = line_contactors_position(definition, state);
    let position = positions::power_position(definition, state);
    let main = &mut state.traction.main;
    if main.line_breaker.closed
        && !main.contactors.closed
        && position == closing
        && !state.traction.excitation.overspeed_tripped
    {
        main.contactors.closed = true;
    }
    let released = controllers::motor_connectors_check(turn);
    if !released || position < closing {
        turn.state_mut().traction.main.contactors.closed = false;
    }
}

/// The overload relay trips (`FuseOff`).
pub fn fuse_off(turn: &mut Turn<'_, '_>) {
    let traction = &mut turn.state_mut().traction;
    if traction.fuse_blown {
        return;
    }
    traction.fuse_blown = true;
    turn.emit(Event::OutOfTheOrdinary);
    turn.emit(Event::Sound {
        sound: VehicleSound::Relay,
        loud: true,
    });
}

/// [`crate::VehicleCommand::FuseOn`].
pub fn fuse_on(turn: &mut Turn<'_, '_>, scope: Scope) -> CommandResult {
    relay_reset(turn, Relays::MAIN_GROUND.with(Relays::MOTOR_OVERLOAD), scope)
}

/// [`crate::VehicleCommand::UniversalResetButton`]: a button which resets the relays its definition gives it.
pub fn universal_reset_button(turn: &mut Turn<'_, '_>, button: usize, scope: Scope) -> CommandResult {
    if !turn.state().electrics.low_voltage.is_available() {
        return Ok(false);
    }
    let buttons = &turn.definition().fiz.control.switches.reset_buttons;
    let relays = buttons.get(button).copied().unwrap_or_default();
    if relays == 0 {
        return Ok(false);
    }
    // the bits past the eighth name no relay
    relay_reset(turn, Relays((relays & 0xff) as u8), scope)
}

/// Whether the controllers stand where the relays of the main circuit may be reset: at zero, the reverser set, and no fault
/// in the way.
fn may_reset_main_circuit(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    matches!(
        definition.engine(),
        EngineKind::ElectricSeriesMotor | EngineKind::DieselElectric
    ) && positions::is_no_power(definition, state)
        && state.controllers.second == 0
        && state.controllers.direction != 0
        && !state.body.faults.has(Faults::DIFFERENTIAL_RELAY)
}

/// [`crate::VehicleCommand::RelayReset`].
pub fn relay_reset(turn: &mut Turn<'_, '_>, relays: Relays, scope: Scope) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let powered = state.electrics.low_voltage.is_available();
    let main_circuit = may_reset_main_circuit(definition, state);
    let starts = &definition.fiz.control.starts;
    let mut reset = false;
    if relays.has(Relays::MAIN_GROUND)
        && main_circuit
        && matches!(starts.ground_relay, Start::Manual | Start::Mixed)
    {
        let holds = &mut state.traction.main.relays.ground_holds;
        reset |= !*holds && powered;
        *holds |= powered;
    }
    if relays.has(Relays::MOTOR_OVERLOAD) && main_circuit {
        let blown = &mut state.traction.fuse_blown;
        reset |= *blown && powered;
        *blown &= !powered;
    }
    if relays.has(Relays::CONVERTER_PRIMARY)
        && starts.converter_overload_relay == Start::Manual
        && !state.electrics.converter.allowed
    {
        reset |= state.electrics.converter.reset_overload_relay(powered);
    }
    if reset {
        turn.emit(Event::Sound {
            sound: VehicleSound::Relay,
            loud: true,
        });
    }
    notify(turn, scope, WireCommand::RelayReset, f64::from(relays.0));
    Ok(reset)
}

/// Whether the overload relay is set to its high threshold (`IsMotorOverloadRelayHighThresholdOn`).
pub fn overload_relay_high_threshold(turn: &mut Turn<'_, '_>) -> bool {
    let series = &turn.definition().fiz.series;
    series.max_current_high > series.max_current_low
        && turn.state().traction.max_current > series.max_current_low
}

#[cfg(test)]
mod tests;
