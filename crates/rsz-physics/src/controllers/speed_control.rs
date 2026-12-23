// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (CheckSpeedCtrl, SpeedCtrl*)
//! The speed control: it holds the speed the driver chose with the drive, the ED brake and, where it may, the air brake.

use rsz_vehicle_def::fiz::{Couplings, EimController, EngineKind};

use super::integrated::within;
use super::{rows, second};
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::{CommandError, CommandResult, WireCommand};
use crate::definition::VehicleDefinition;
use crate::fleet::{Own, Turn};
use crate::state::VehicleState;
use crate::traction::num::{clamp, max, min};

/// The speed control in the frame, into [`super::state::SpeedControlState::limit`] (`CheckSpeedCtrl`).
pub fn check_speed_ctrl(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let control = &definition.fiz.control;
    let kind = control.eim_controller;
    let pneumatic = state.air.brakes.distributor.electrodynamic_pressure();
    let main = state.controllers.main;
    let speed_control = &mut state.controllers.speed_control;
    if kind == EimController::Direct {
        // the controller chooses the power it may use
        speed_control.desired_power = max(state.controllers.integrated.demand, 0.0);
    }
    let mut most_power = speed_control.desired_power;
    if matches!(kind, EimController::Elf | EimController::List) {
        // it waits with the controller below its last positions
        let last = control.main_positions;
        if main < last.saturating_sub(2) {
            speed_control.standby = true;
        } else if main > last.saturating_sub(1) {
            speed_control.standby = false;
        }
        let braked =
            pneumatic > 0.4 || state.air.brake_pipe.pressure < definition.fiz.brakes.pipe_high_pressure - 0.2;
        if !speed_control.brake_intervention && braked {
            speed_control.standby = true;
        }
        if kind == EimController::List && rows::universal(definition, main).speed_up <= 0.0 {
            most_power = 0.0;
            speed_control.limit = 0.0;
        }
    }
    if speed_control.active {
        if speed_control.standby {
            speed_control.limit = 0.0;
            speed_control.integral = 0.0;
        } else {
            regulate(definition, state, dt, most_power);
        }
        // induction motors hold the train themselves
        state.controllers.speed_control.parking = state.body.speed == 0.0
            && state.controllers.integrated.demand <= 0.0
            && definition.engine() != EngineKind::ElectricInductionMotor;
        let braking_ends_it = control.speed_control.auto_off & 2 == 2 && pneumatic > 0.25;
        send_parking(turn);
        if braking_ends_it {
            switch(turn, false);
            turn.state_mut().controllers.speed_control.active = false;
        }
    } else {
        speed_control.limit = 1.0;
        speed_control.integral = 0.0;
        speed_control.parking = false;
        send_parking(turn);
    }
}

/// Tells the train whether the speed control holds it standing.
fn send_parking(turn: &mut Turn<'_, '_>) {
    let parking = turn.state().controllers.speed_control.parking;
    let direction = f64::from(turn.state().cab.active);
    send_ctrl_to_next(
        turn,
        WireCommand::SpeedControlParking,
        f64::from(u8::from(parking)),
        direction,
        Couplings::CONTROL,
    );
}

/// The regulator (`SpeedCtrlRegulator`): the power by the error of the speed and by its sum, up to `most_power`, and the calls
/// for the air brake where the drive can't slow the train down enough.
fn regulate(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64, most_power: f64) {
    let config = &definition.fiz.control.speed_control;
    let velocity = state.body.speed;
    let controllers = &mut state.controllers;
    let control = &mut controllers.speed_control;
    let demand = &mut controllers.integrated.demand;
    if control.manual_override && *demand > 0.0009 {
        *demand = 1.0;
    }
    let error = max(control.speed + config.offset, 0.0) - velocity;
    let gain = if error > 0.0 {
        config.gain_p_drive
    } else {
        config.gain_p_brake
    };
    let mut proportional = clamp(gain * error, -1.2, 1.0);
    // a retarder brakes well only at speed
    let retarder_rests =
        definition.engine() != EngineKind::DieselEngine || velocity < config.brake_intervention_velocity;
    if proportional < -1.0 {
        control.intervention_braking =
            proportional < -1.1 && retarder_rests && control.limit < -0.99 * control.desired_power;
        proportional = -1.0;
    }
    control.intervention_releasing = proportional > 0.0 || velocity == 0.0;
    if proportional.abs() < 0.999 {
        let gain = if control.integral >= 0.0 {
            config.gain_i_drive
        } else {
            config.gain_i_brake
        };
        control.integral = within(
            control.integral + gain * proportional * dt,
            -1.0 + proportional,
            1.0 - proportional,
        );
    } else {
        control.integral = 0.0;
    }
    let wanted = within(
        control.integral + proportional,
        -control.desired_power,
        most_power,
    );
    control.limit = within(
        wanted,
        control.limit - config.power_down_speed * dt,
        control.limit + config.power_up_speed * dt,
    );
    if velocity < config.full_power_velocity {
        control.limit = min(control.limit, config.initial_power);
    }
    if velocity < config.start_velocity && controllers.main < definition.fiz.control.main_positions {
        control.limit = 0.0;
        *demand = 0.0;
    }
}

/// Whether the speed control has a switch of its own (`IsSpeedCtrlSeparate`): the vehicle has no second controller, or one
/// which shunts the field of its motors.
pub fn is_separate(definition: &VehicleDefinition) -> bool {
    let control = &definition.fiz.control;
    control.speed_control.present
        && (control.second_positions == 0
            || matches!(
                definition.engine(),
                EngineKind::ElectricSeriesMotor | EngineKind::DieselElectric
            ))
}

/// Whether the driver has the speed control on (`IsSpeedCtrlEngaged`).
pub fn is_engaged(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    if is_separate(definition) {
        state.controllers.speed_control.active
    } else {
        state.controllers.second > 0
    }
}

/// Switches the speed control (`SpeedCtrlSwitch`): the second controller, where that does it, or a switch of its own.
pub(super) fn switch(turn: &mut Turn<'_, '_>, on: bool) -> bool {
    if !is_separate(turn.definition()) {
        return if on {
            second::increase(turn, 1)
        } else {
            second::decrease(turn, 2)
        };
    }
    let state = turn.state_mut();
    let control = &mut state.controllers.speed_control;
    let was_active = control.active;
    if on {
        if state.cab.active == 0 || was_active {
            return false;
        }
        control.speed = second::whole_speed(state.body.speed);
        control.active = true;
        return true;
    }
    control.speed = 0.0;
    control.active = false;
    if was_active && control.manual_override {
        state.controllers.integrated.demand = 0.0;
    }
    was_active
}

/// Whether the buttons of the speed control do anything now.
fn works(turn: &Turn<'_, '_>) -> bool {
    turn.definition().fiz.control.speed_control.present && is_engaged(turn.definition(), turn.state())
}

/// The speed control switched on at the speed the train has, or off (`SpeedCtrlSwitch`).
pub fn speed_ctrl_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    Ok(switch(turn, on))
}

/// The speed of a button, from 0 on (`SpeedCtrlButton`).
pub fn speed_ctrl_button(turn: &mut Turn<'_, '_>, button: usize) -> CommandResult {
    let buttons = &turn.definition().fiz.control.speed_control.buttons;
    let Some(speed) = buttons.get(button).copied() else {
        return Err(CommandError::OutOfRange("button of the speed control".into()));
    };
    Ok(set_speed(turn, |_, _| speed))
}

/// The speed up to the next step (`SpeedCtrlInc`).
pub fn speed_ctrl_inc(turn: &mut Turn<'_, '_>) -> CommandResult {
    let config = &turn.definition().fiz.control.speed_control;
    let highest = config.max_velocity;
    Ok(set_speed(turn, |speed, step| {
        min(((speed / step).floor() + 1.0) * step, highest)
    }))
}

/// The speed down to the next step (`SpeedCtrlDec`).
pub fn speed_ctrl_dec(turn: &mut Turn<'_, '_>) -> CommandResult {
    let config = &turn.definition().fiz.control.speed_control;
    let lowest = config.min_velocity;
    Ok(set_speed(turn, |speed, step| {
        max(((speed / step).ceil() - 1.0) * step, lowest)
    }))
}

/// Chooses a speed by the one before and by the step of the definition, while the speed control is on.
fn set_speed(turn: &mut Turn<'_, '_>, choose: impl FnOnce(f64, f64) -> f64) -> bool {
    if !works(turn) {
        return false;
    }
    let step = turn.definition().fiz.control.speed_control.velocity_step;
    let speed = &mut turn.state_mut().controllers.speed_control.speed;
    let before = *speed;
    *speed = choose(before, step);
    *speed != before
}

/// The most power it may use up by a step (`SpeedCtrlPowerInc`).
pub fn speed_ctrl_power_inc(turn: &mut Turn<'_, '_>) -> CommandResult {
    if !works(turn) {
        return Ok(false);
    }
    let Own {
        definition, state, ..
    } = turn.own();
    let config = &definition.fiz.control.speed_control;
    let power = &mut state.controllers.speed_control.desired_power;
    if *power == config.max_power {
        return Ok(false);
    }
    *power = min(*power + config.power_step, config.max_power);
    Ok(true)
}

/// The most power it may use down by a step (`SpeedCtrlPowerDec`).
pub fn speed_ctrl_power_dec(turn: &mut Turn<'_, '_>) -> CommandResult {
    if !works(turn) {
        return Ok(false);
    }
    let Own {
        definition, state, ..
    } = turn.own();
    let config = &definition.fiz.control.speed_control;
    let power = &mut state.controllers.speed_control.desired_power;
    if *power == config.min_power {
        return Ok(false);
    }
    *power = max(*power - config.power_step, config.min_power);
    Ok(true)
}
