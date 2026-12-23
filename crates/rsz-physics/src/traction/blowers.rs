// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (MotorBlowersCheck, MotorBlowerPowerIsAvailable, MotorBlowersSwitch, MotorBlowersSwitchOff)
//! The blowers of the traction motors, one of the front and one of the rear bogie.

use rsz_core::End;
use rsz_vehicle_def::fiz::{MotorBlowers, Start};

use super::state::MotorBlower;
use crate::commands::relay::notify;
use crate::commands::{CommandResult, WireCommand};
use crate::electrics;
use crate::fleet::{Own, Turn};
use crate::types::Scope;

/// The blowers in the step (`MotorBlowersCheck`).
pub fn motor_blowers_check(turn: &mut Turn<'_, '_>, dt: f64) {
    let powered = End::BOTH.map(|end| motor_blower_power_available(turn, end));
    let Own {
        definition, state, ..
    } = turn.own();
    let config = &definition.fiz.engine.motor_blowers;
    let by_hand = definition.fiz.control.starts.motor_blowers == Start::Manual;
    let (speed, current) = (state.body.speed, state.traction.motor_current.abs());
    let start = speed >= f64::from(config.min_start_velocity) && current > 0.5;
    let stop = speed < 0.5 && current < 0.5;
    let engine = state.traction.revolutions;
    for (end, powered) in End::BOTH.into_iter().zip(powered) {
        let blower = &mut state.traction.blowers[end];
        let disabled = is_disabled(config, blower, start, stop, dt);
        // the timer stands at 0 for one without a speed to start at too, so that it starts at once
        let starts = blower.stop_timer == 0.0 && (!by_hand || blower.enabled);
        blower.active = powered && !disabled && (blower.active || starts);
        spin(config, blower, engine, dt);
    }
}

/// Whether the blower is to be off. One which starts by the speed runs on for a while after the vehicle stopped without a
/// current in its motors.
fn is_disabled(config: &MotorBlowers, blower: &mut MotorBlower, start: bool, stop: bool, dt: f64) -> bool {
    if config.min_start_velocity < 0.0 {
        return blower.disabled;
    }
    if stop {
        blower.stop_timer += dt as f32;
        return blower.disabled || blower.stop_timer > config.sustain_time;
    }
    if start {
        blower.stop_timer = 0.0;
        return blower.disabled;
    }
    blower.disabled || !blower.active
}

/// The revolutions of the blower follow those it works at: a share of those of the engine, or fixed ones, given under 0.
fn spin(config: &MotorBlowers, blower: &mut MotorBlower, engine: f64, dt: f64) {
    let working = if config.speed > 0.0 {
        config.speed * engine as f32 * 60.0
    } else {
        -config.speed
    };
    let target = if blower.active { working } else { 0.0 };
    if (blower.revolutions - target).abs() < 0.01 {
        blower.revolutions = target;
        return;
    }
    if target > 0.0 {
        // by a twentieth of the fixed revolutions a second at the most, or by 50, and twice as fast down
        let step = (-config.speed * 0.05).max(50.0);
        let change = f64::from((target - blower.revolutions).clamp(-2.0 * step, step)) * dt;
        blower.revolutions += change as f32;
    } else {
        blower.revolutions *= (1.0 - dt).max(0.0) as f32;
    }
}

/// Whether the blower of the motors at an end has its power (`MotorBlowerPowerIsAvailable`).
pub fn motor_blower_power_available(turn: &mut Turn<'_, '_>, _end: End) -> bool {
    match turn.definition().fiz.control.starts.motor_blowers {
        Start::Battery => turn.state().electrics.low_voltage.power_24v,
        Start::Converter => turn.state().electrics.low_voltage.power_110v,
        _ => electrics::main_circuit_powered(turn),
    }
}

/// Whether the blowers have switches: automatic ones leave these alone.
fn is_switched(turn: &Turn<'_, '_>) -> bool {
    matches!(
        turn.definition().fiz.control.starts.motor_blowers,
        Start::Manual | Start::Mixed
    )
}

/// [`crate::VehicleCommand::MotorBlowersSwitch`].
pub fn motor_blowers_switch(turn: &mut Turn<'_, '_>, on: bool, end: End, scope: Scope) -> CommandResult {
    if !is_switched(turn) {
        return Ok(false);
    }
    let switch = &mut turn.state_mut().traction.blowers[end].enabled;
    let before = std::mem::replace(switch, on);
    let command = match end {
        End::Front => WireCommand::MotorBlowersFrontSwitch,
        End::Rear => WireCommand::MotorBlowersRearSwitch,
    };
    notify(turn, scope, command, f64::from(u8::from(on)));
    Ok(on != before)
}

/// [`crate::VehicleCommand::MotorBlowersSwitchOff`].
pub fn motor_blowers_switch_off(turn: &mut Turn<'_, '_>, on: bool, end: End, scope: Scope) -> CommandResult {
    if !is_switched(turn) {
        return Ok(false);
    }
    let switch = &mut turn.state_mut().traction.blowers[end].disabled;
    let before = std::mem::replace(switch, on);
    let command = match end {
        End::Front => WireCommand::MotorBlowersFrontSwitchOff,
        End::Rear => WireCommand::MotorBlowersRearSwitchOff,
    };
    notify(turn, scope, command, f64::from(u8::from(on)));
    Ok(on != before)
}

#[cfg(test)]
mod tests;
