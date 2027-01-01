// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (MainsCheck, MainSwitch, MainSwitch_, MainSwitchCheck, MainCtrlLetsMainSwitchClose), physics/components/maincircuit.h (LineBreaker), physics/vehicle.h (EmergencyBrakeHoldsMainOff, MainSwitchRange)
//! The line breaker: its switch, what has to be right for it to close, and what opens it. The same switch starts and stops a
//! diesel engine.

use rsz_vehicle_def::fiz::{EngineKind, SourceKind, Start, TrainKind};

use super::sources::{genset_selected, traction_supply_min_voltage};
use super::train_line::trainset_high_voltage;
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::fleet::{Own, Turn};
use crate::numbers::max;
use crate::state::VehicleState;
use crate::traction;
use crate::traction::state::LineBreaker;
use crate::types::{Damage, Faults, Scope};

/// The voltage from which a circuit counts as supplied \[V\].
const SUPPLIED: f64 = 0.1;

/// Whether an emergency brake application holds the line breaker open, where the vehicle has such an interlock: the brake pipe
/// under the pressure taken for one, with the master controller on a position of power (`EmergencyBrakeHoldsMainOff`).
pub fn emergency_brake_holds_main_off(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    let pressure = definition.fiz.control.starts.emergency_brake_main_off;
    pressure > 0.0 && state.air.brake_pipe.pressure < pressure && !positions::is_no_power(definition, state)
}

/// The vehicles the switch of the line breaker or of the engine works: the whole train, or with `JointEngineStart=No` this one
/// alone (`MainSwitchRange`).
pub fn main_switch_scope(definition: &VehicleDefinition) -> Scope {
    if definition.fiz.engine.joint_start {
        Scope::Consist
    } else {
        Scope::Local
    }
}

/// The main circuit has got ready, for the line breaker to close (`IsInitialised`).
pub fn is_main_circuit_initialised(breaker: &LineBreaker) -> bool {
    breaker.init_countdown <= 0.0
}

/// With its supply the main circuit gets ready, without it it starts over. Returns whether it was ready before this step, when
/// the breaker may close by itself (`UpdateInitialisation`).
fn update_initialisation(breaker: &mut LineBreaker, time: f64, supplied: bool, dt: f64) -> bool {
    if !supplied {
        breaker.init_countdown = time;
        return false;
    }
    // ready is a time below 0: without a time to wait it takes a step too
    if breaker.init_countdown >= 0.0 {
        breaker.init_countdown -= dt;
        return false;
    }
    true
}

/// The line breaker with everything which opens it.
pub fn mains_check(turn: &mut Turn<'_, '_>, dt: f64) {
    let train = trainset_high_voltage(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    let electrics = &state.electrics;
    let own = if genset_selected(state) {
        // the selector on the generator set cuts the pantographs off
        electrics.genset.voltage
    } else {
        match definition.fiz.power.engine.kind {
            SourceKind::CurrentCollector => max(0.0, electrics.pantograph_circuit.supply_voltage),
            SourceKind::Accumulator => max(0.0, electrics.low_voltage.voltage_24v),
            _ => 0.0,
        }
    };
    let starts = &definition.fiz.control.starts;
    // a breaker which closes ahead of the pantographs gets ready on the low voltage
    let supplied = own.abs() > SUPPLIED
        || train > SUPPLIED
        || (starts.pantographs_require_line_breaker && electrics.low_voltage.is_available());
    let breaker = &mut state.traction.main.line_breaker;
    let ready = update_initialisation(breaker, starts.line_breaker_init_time, supplied, dt);
    if ready
        && starts.line_breaker != Start::Manual
        && !(breaker.closed || state.diesel.engine.startup_requested)
    {
        let _ = main_switch(turn, true, Scope::Consist);
    }

    if turn.state().traction.main.line_breaker.closed
        && emergency_brake_holds_main_off(turn.definition(), turn.state())
    {
        let unit = turn.definition().train_kind() == TrainKind::Emu;
        let scope = if unit { Scope::Unit } else { Scope::Local };
        let _ = main_switch(turn, false, scope);
    }
}

/// The breaker is closed, or the engine asked to start.
fn is_main_on(state: &VehicleState) -> bool {
    state.traction.main.line_breaker.closed || state.diesel.engine.startup_requested
}

/// [`crate::VehicleCommand::MainSwitch`].
pub fn main_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let before = is_main_on(turn.state());
    main_switch_local(turn, on);
    notify(turn, scope, WireCommand::MainSwitch, f64::from(u8::from(on)));
    Ok(is_main_on(turn.state()) != before)
}

/// The line breaker of this vehicle, by itself or by the control cable (`MainSwitch_`). Nothing happens in a vehicle without a
/// master controller.
pub fn main_switch_local(turn: &mut Turn<'_, '_>, on: bool) {
    let before = turn.state().traction.main.line_breaker.closed;
    let engine = &mut turn.state_mut().diesel.engine;
    if !on && (engine.startup_requested || engine.ignition_requested) {
        // an engine being started runs only once the pressure of the oil is up: stopped before that it doesn't start, and the
        // pumps the start has put on go off (MaSzyna #1343)
        (engine.startup_requested, engine.ignition_requested) = (false, false);
        let diesel = &mut turn.state_mut().diesel;
        for pump in [&mut diesel.water_pump, &mut diesel.fuel_pump] {
            pump.active &= pump.enabled;
        }
        diesel.oil_pump.active &= diesel.oil_pump.enabled;
    }
    if before == on || turn.definition().fiz.control.main_positions == 0 {
        return;
    }
    if on && !main_switch_check(turn) {
        return;
    }
    let Own {
        definition, state, ..
    } = turn.own();
    let breaker = &mut state.traction.main.line_breaker;
    if on {
        if matches!(
            definition.engine(),
            EngineKind::DieselEngine | EngineKind::DieselElectric
        ) {
            state.diesel.engine.startup_requested = true;
        } else {
            breaker.closed = true;
        }
    } else {
        breaker.closed = false;
        // the pumps stop with it unless their own switches keep them on
        for pump in [&mut state.diesel.water_pump, &mut state.diesel.fuel_pump] {
            pump.active &= pump.enabled;
        }
    }
    if state.traction.main.line_breaker.closed != before {
        state.body.since_switching = 0.0;
    }
}

/// Whether the line breaker can be closed (`MainSwitchCheck`): the supply is there, the controllers are at 0, no relay holds it
/// open.
pub fn main_switch_check(turn: &mut Turn<'_, '_>) -> bool {
    let supply = if genset_selected(turn.state()) {
        // whatever the pantographs give
        let genset = &turn.state().electrics.genset;
        genset.active && genset.voltage >= traction_supply_min_voltage(turn)
    } else {
        traction::mains_power_available(turn)
    };
    let (definition, state) = (turn.definition(), turn.state());
    let starts = &definition.fiz.control.starts;
    let (main, relays) = (&state.traction.main, &state.traction.main.relays);
    supply
        && (state.controllers.second == 0 || definition.engine() == EngineKind::ElectricInductionMotor)
        && is_main_circuit_initialised(&main.line_breaker)
        && (!state.electrics.converter.overloaded || starts.converter_overload_with_line_breaker)
        && relays.ground_holds
        && (relays.undervoltage_holds || starts.pantographs_require_line_breaker)
        && relays.overvoltage_holds
        && state.body.since_switching > positions::delays(definition, state).up
        && controller_lets_close(definition, state)
        && !state.body.damage.has(Damage::DERAILED)
        && !state.body.faults.has(Faults::DIFFERENTIAL_RELAY)
        && !emergency_brake_holds_main_off(definition, state)
}

/// A camshaft has to stand at its position without power (`MainCtrlLetsMainSwitchClose`). The original has a flag for the
/// other vehicles too (`closesOnlyAtNoPower`), which nothing ever sets.
fn controller_lets_close(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    !definition.fiz.control.camshaft || positions::is_actual_no_power(definition, state)
}
