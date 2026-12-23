// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/cab.cpp
//! Who drives and from where: the reverser, the activation of the cabs, the vehicle hauled dead, the horns, the mirrors.

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings, EngineKind, HornSupply, TrainKind};

use crate::air::{self, levers};
use crate::commands::CommandResult;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::run::done;
use crate::commands::wire::WireCommand;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::doors;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::traction;
use crate::types::{CabActions, HAND_BRAKE_NOTCHES, Horns, Scope, Side};

/// The pressure of the main reservoir under which a pneumatic horn stays silent \[bar\] (`HornMinPressure`).
pub const HORN_MIN_PRESSURE: f64 = 2.0;

/// Sends a command of the control cable away from the active cab, as `SendCtrlToNext(command, value, CabActive)`.
fn send_from_cab(turn: &mut Turn<'_, '_>, command: WireCommand, value: i32) {
    let direction = f64::from(turn.state().cab.active);
    send_ctrl_to_next(turn, command, f64::from(value), direction, Couplings::CONTROL);
}

/// The reverser as the train sees it: that of the cab, turned round for the rear one.
fn renew_direction(state: &mut VehicleState) {
    state.controllers.direction_absolute = state.controllers.direction * state.cab.active;
}

/// The master controller is low enough for the reverser (`EIMDirectionChangeAllow`).
pub fn direction_change_allowed(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.controllers.main <= definition.fiz.control.max_direction_change_position
}

/// The reverser works: there is a controller, and a cab is active or the inactive ones don't lock it in neutral.
fn has_reverser(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    definition.fiz.control.main_positions > 0
        && (state.cab.active != 0 || !state.cab.inactive_actions.has(CabActions::NEUTRAL_DIRECTION))
}

/// An electric multiple unit of the old kind, whose reverser has the "high starting" after its forward position (EN57).
fn has_high_starting(definition: &VehicleDefinition) -> bool {
    definition.train_kind() == TrainKind::Emu && definition.engine() != EngineKind::ElectricInductionMotor
}

/// [`crate::VehicleCommand::DirectionForward`].
pub fn direction_forward(turn: &mut Turn<'_, '_>) -> CommandResult {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    if !direction_change_allowed(definition, state) {
        return Ok(false);
    }
    let direction = state.controllers.direction;
    if direction < 1 && has_reverser(definition, state) {
        state.controllers.direction += 1;
        renew_direction(state);
        send_from_cab(turn, WireCommand::Direction, direction + 1);
        return Ok(true);
    }
    if direction == 1 && positions::is_no_power(definition, state) && has_high_starting(definition) {
        return traction::min_current_switch(turn, true);
    }
    Ok(false)
}

/// [`crate::VehicleCommand::DirectionBackward`].
pub fn direction_backward(turn: &mut Turn<'_, '_>) -> CommandResult {
    let (definition, state) = (turn.definition(), turn.state());
    if !direction_change_allowed(definition, state) {
        return Ok(false);
    }
    // the high starting goes off first
    if state.controllers.direction == 1
        && state.controllers.main == 0
        && has_high_starting(definition)
        && done(traction::min_current_switch(turn, false))
    {
        return Ok(true);
    }
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    if state.controllers.direction <= -1 || !has_reverser(definition, state) {
        return Ok(false);
    }
    if definition.engine() == EngineKind::WheelsDriven {
        // the driver of a trolley turns round. The original doesn't stop at the rear cab
        state.cab.active -= 1;
    }
    state.controllers.direction -= 1;
    renew_direction(state);
    let direction = state.controllers.direction;
    send_from_cab(turn, WireCommand::Direction, direction);
    Ok(true)
}

/// [`crate::VehicleCommand::ChangeCab`]: the crew goes to the other cab or to the machine room, and leaves the desk behind in
/// its neutral positions.
pub fn change_cab(turn: &mut Turn<'_, '_>, direction: i32) -> CommandResult {
    let occupied = turn.state().cab.occupied.saturating_add(direction);
    if occupied.saturating_abs() >= 2 {
        return Ok(false);
    }
    turn.state_mut().cab.occupied = occupied;
    let cut_off = turn.state().air.brakes.handle.position(HandlePosition::CutOff);
    done(air::brake_level_set(turn, cut_off));
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let brakes = &definition.fiz.brakes;
    if brakes.handle_positions > 0 && brakes.system != BrakeSystem::Individual {
        state.air.brakes.pipe_limiter_pressure = state.air.brake_pipe.pressure;
        state.air.brakes.stabiliser_speed = 0.0;
    }
    state.controllers.main = positions::no_power(definition);
    state.controllers.second = 0;
    Ok(true)
}

/// [`crate::VehicleCommand::CabActivisation`].
pub fn cab_activisation(turn: &mut Turn<'_, '_>, enforce: bool) -> CommandResult {
    let state = turn.state_mut();
    // nobody drives from a vehicle prepared for hauling
    if state.cab.pullee_mode || !(enforce || state.cab.active == 0) {
        return Ok(false);
    }
    state.cab.active = state.cab.occupied;
    renew_direction(state);
    state.cab.master = true;
    state.security.protection.security.set_enabled(true);
    let direction = state.controllers.direction;
    let release_spring_brake = state.cab.inactive_actions.has(CabActions::SPRING_BRAKE_OFF);
    send_from_cab(turn, WireCommand::CabActivation, 1);
    send_from_cab(turn, WireCommand::Direction, direction);
    if release_spring_brake {
        done(air::spring_brake_activate(turn, false));
    }
    Ok(true)
}

/// Whether the crew sits in the cab the train is driven from (`IsCabMaster`).
pub fn is_cab_master(state: &VehicleState) -> bool {
    state.cab.active == state.cab.occupied && state.cab.master
}

/// [`crate::VehicleCommand::CabDeactivisation`].
pub fn cab_deactivisation(turn: &mut Turn<'_, '_>, enforce: bool) -> CommandResult {
    if !(enforce || is_cab_master(turn.state())) {
        return Ok(false);
    }
    let actions = turn.state().cab.inactive_actions;
    if actions.has(CabActions::SPRING_BRAKE_ON) {
        done(air::spring_brake_activate(turn, true));
    }
    if actions.has(CabActions::PANTOGRAPHS_UP) {
        turn.state_mut().cab.inactive_pantographs_check = true;
    }
    if actions.has(CabActions::DOOR_PERMIT) {
        done(doors::permit_doors(turn, Side::Right, true, Scope::Consist));
        done(doors::permit_doors(turn, Side::Left, true, Scope::Consist));
    }
    if actions.has(CabActions::NEUTRAL_DIRECTION) {
        turn.state_mut().controllers.direction = 0;
        send_from_cab(turn, WireCommand::Direction, 0);
    }
    let state = turn.state_mut();
    state.cab.active = 0;
    renew_direction(state);
    state.cab.master = false;
    // the signal of departure doesn't sound from an inactive cab
    state.cab.departure_signal = false;
    state.security.protection.security.set_enabled(false);
    // no cab is active any more: away from the crew
    let occupied = f64::from(state.cab.occupied);
    send_ctrl_to_next(
        turn,
        WireCommand::CabActivation,
        0.0,
        occupied,
        Couplings::CONTROL,
    );
    Ok(true)
}

/// [`crate::VehicleCommand::CabActivisationAuto`].
pub fn cab_activisation_auto(turn: &mut Turn<'_, '_>, enforce: bool) -> CommandResult {
    if turn.state().cab.automatic_activation {
        cab_activisation(turn, enforce)
    } else {
        Ok(false)
    }
}

/// [`crate::VehicleCommand::CabDeactivisationAuto`].
pub fn cab_deactivisation_auto(turn: &mut Turn<'_, '_>, enforce: bool) -> CommandResult {
    if turn.state().cab.automatic_activation {
        cab_deactivisation(turn, enforce)
    } else {
        Ok(false)
    }
}

/// [`crate::VehicleCommand::PulleeModeSwitch`]: prepares the vehicle for being hauled dead in a train, or puts it back in
/// service. While in the mode the vehicle
///
/// - vents the brake pipe for nothing of its own, only when the train parts,
/// - gets no force from its spring brake, whatever air its cylinder has,
/// - has its driver's valve cut out and its independent brake released, whatever the handles show; the distributor stays on the
///   brake pipe, so it brakes and releases with the train,
/// - keeps its battery off and takes no cab.
///
/// Entering it also lets go of the hand brake and of the switch of the spring brake. A vehicle driven from can't enter it.
pub fn pullee_mode_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let cab = &mut turn.state_mut().cab;
    if cab.pullee_mode == on || (on && cab.active != 0) {
        return Ok(false);
    }
    cab.pullee_mode = on;
    if on {
        levers::dec_manual_brake_level(turn, HAND_BRAKE_NOTCHES);
        let state = turn.state_mut();
        state.air.brakes.spring.activate = false;
        state.security.protection.security.set_enabled(false);
        state.electrics.low_voltage.battery_on = false;
    }
    Ok(true)
}

/// The horns which have the air or the voltage to sound, of those asked for (`SoundingHorns`). The lever stays where the driver
/// put it, only the horn is silent.
pub fn horns_supplied(definition: &VehicleDefinition, state: &VehicleState, asked: Horns) -> Horns {
    let supplied = |supply: HornSupply| {
        if supply == HornSupply::Electric {
            let voltage = &state.electrics.low_voltage;
            return voltage.power_24v || voltage.power_110v;
        }
        if definition.fiz.air.main_reservoir_volume > 0.0 {
            return state.air.supply.main_reservoir_pressure >= HORN_MIN_PRESSURE;
        }
        // a vehicle without a main reservoir of its own takes the air from the main pipe, one without either (a road vehicle,
        // say) has no air to check
        let has_main_pipe = End::BOTH
            .into_iter()
            .any(|end| definition.fiz.couplers[end].allowed.has(Couplings::MAIN_HOSE));
        !has_main_pipe || state.air.main_pipe.pressure >= HORN_MIN_PRESSURE
    };
    let control = &definition.fiz.control;
    let mut horns = Horns::NONE;
    for (horn, supply) in [
        (Horns::LOW, control.horn),
        (Horns::HIGH, control.horn),
        (Horns::THIRD, control.horn3),
    ] {
        if asked.has(horn) && supplied(supply) {
            horns.insert(horn);
        }
    }
    horns
}

/// The horns which sound now: those of the lever, and with the emergency brake pulled in a moving vehicle those its definition
/// has for it, as far as they have the air or the voltage they need.
pub fn sounding_horns(turn: &mut Turn<'_, '_>) -> Horns {
    let (definition, state) = (turn.definition(), turn.state());
    let mut asked = state.cab.horns;
    if state.body.speed > 0.5 && state.air.brakes.alarm_chain {
        asked.insert(state.cab.emergency_horns);
    }
    horns_supplied(definition, state, asked)
}

/// Whether the mirrors of the cab fold, or stay folded: over the speed of the definition, in an inactive cab where the
/// definition says so, or switched off (`MirrorsFold`).
pub fn mirrors_fold(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    state.body.speed > definition.fiz.mirrors.close_velocity
        || (state.cab.active == 0 && state.cab.inactive_actions.has(CabActions::MIRRORS))
        || state.cab.mirrors_forbidden
}
