// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (IncScndCtrl, DecScndCtrl, AutoRelaySwitch)
//! The second controller, which shunts the field of the motors or switches the speed control, and the switch of the
//! automatic start.

use rsz_vehicle_def::fiz::{AutoRelay, Couplings, EimController, EngineKind, TrainKind};

use super::field_shunting::{self, FieldShunting};
use super::main::send_both;
use super::positions;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::{CommandResult, WireCommand};
use crate::fleet::{Own, Turn};
use crate::traction;

/// The second controller up by a notch; 2 or more is up to its last position (`IncScndCtrl`). Tells whether it moved.
pub fn inc_scnd_ctrl(turn: &mut Turn<'_, '_>, speed: i32) -> CommandResult {
    Ok(increase(turn, speed))
}

/// The second controller down by a notch; 2 or more is down to 0 (`DecScndCtrl`). Tells whether it moved.
pub fn dec_scnd_ctrl(turn: &mut Turn<'_, '_>, speed: i32) -> CommandResult {
    Ok(decrease(turn, speed))
}

/// The automatic start switched on or off, of a vehicle which has the switch for it (`AutoRelaySwitch`).
pub fn auto_relay_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let optional = turn.definition().fiz.control.auto_relay == AutoRelay::Optional;
    if !optional || turn.state().controllers.auto_relay == on {
        return Ok(false);
    }
    turn.state_mut().controllers.auto_relay = on;
    let direction = f64::from(turn.state().cab.active);
    send_ctrl_to_next(
        turn,
        WireCommand::AutoRelaySwitch,
        f64::from(u8::from(on)),
        direction,
        Couplings::CONTROL,
    );
    Ok(true)
}

/// The speed as a whole number of km/h (`Round`).
pub(super) fn whole_speed(speed: f64) -> f64 {
    (speed + 0.5).trunc()
}

pub(super) fn increase(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    let definition = turn.definition();
    let state = turn.state();
    let control = &definition.fiz.control;
    let second = state.controllers.second;
    let et42 = definition.train_kind() == TrainKind::Et42;
    let braking = state.air.brakes.electrodynamic.on;
    let cab = state.cab.active != 0;
    let no_power = positions::is_no_power(definition, state);
    let high_threshold = state.traction.max_current == definition.fiz.series.max_current_high;
    let mut moved = false;
    if braking && et42 && cab && no_power && second == 0 {
        moved = traction::dynamic_brake_switch(turn, false) == Ok(true);
    } else if control.second_positions > 0
        && cab
        && !(et42 && (high_threshold || (braking && positions::power_position(definition, state) > 0)))
        && second < control.second_positions
        && !control.coupled
        && !positions::is_second_locked(definition, state)
        && !(definition.engine() == EngineKind::DieselElectric
            && (no_power
                || field_shunting::of_diesel_electric(definition, state) != FieldShunting::Manual
                || state.controllers.shunt_mode
                || !state.traction.main.line_breaker.closed
                || !field_shunting::button_closes(definition, state)))
    {
        let last = control.second_positions;
        let second = &mut turn.state_mut().controllers.second;
        *second = match speed {
            1 => *second + 1,
            2.. => last,
            _ => *second,
        };
        send_both(turn);
        moved = true;
    }
    if !moved {
        return false;
    }

    let Own {
        definition, state, ..
    } = turn.own();
    let control = &definition.fiz.control;
    let delays = positions::delays(definition, state);
    let contactors = &mut state.traction.main.contactors;
    if contactors.since_switch > delays.up {
        contactors.since_switch = 0.0;
    }
    let velocity = state.body.speed;
    let controllers = &mut state.controllers;
    if definition.engine() == EngineKind::ElectricInductionMotor
        && control.second_positions == 1
        && controllers.main > 0
    {
        controllers.speed_control.speed = velocity;
        if control.eim_controller == EimController::Direct && control.speed_control.auto_off & 1 == 1 {
            // the position it holds, which it lets go of once the controller leaves it
            controllers.main_actual = controllers.main;
        }
        controllers.speed_control.active = true;
    }
    if control.speed_control.present
        && controllers.second == 1
        && definition.engine() == EngineKind::DieselEngine
    {
        controllers.speed_control.speed = whole_speed(velocity);
        controllers.speed_control.active = true;
    }
    true
}

pub(super) fn decrease(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    let definition = turn.definition();
    let state = turn.state();
    let control = &definition.fiz.control;
    let second = state.controllers.second;
    let cab = state.cab.active != 0;
    let mut moved = false;
    if positions::is_no_power(definition, state)
        && cab
        && definition.train_kind() == TrainKind::Et42
        && second == 0
        && !state.air.brakes.electrodynamic.on
        && speed == 1
    {
        // the driver of the program calls with 2, or with the controller past 0
        moved = traction::dynamic_brake_switch(turn, true) == Ok(true);
    } else if control.second_positions > 0
        && cab
        && second > 0
        && !control.coupled
        && (definition.engine() != EngineKind::DieselElectric || !state.controllers.auto_relay)
        && !positions::is_second_locked(definition, state)
    {
        let second = &mut turn.state_mut().controllers.second;
        *second = match speed {
            1 => *second - 1,
            2.. => 0,
            _ => *second,
        };
        send_both(turn);
        moved = true;
    }
    if !moved {
        return false;
    }

    let Own {
        definition, state, ..
    } = turn.own();
    let control = &definition.fiz.control;
    let delays = positions::delays(definition, state);
    let contactors = &mut state.traction.main.contactors;
    if contactors.since_switch > delays.down {
        contactors.since_switch = 0.0;
    }
    let controllers = &mut state.controllers;
    let induction =
        definition.engine() == EngineKind::ElectricInductionMotor && control.second_positions == 1;
    let diesel = control.speed_control.present
        && controllers.second == 0
        && definition.engine() == EngineKind::DieselEngine;
    if induction || diesel {
        controllers.speed_control.speed = 0.0;
        controllers.speed_control.active = false;
        if controllers.speed_control.manual_override {
            controllers.integrated.demand = 0.0;
        }
    }
    true
}
