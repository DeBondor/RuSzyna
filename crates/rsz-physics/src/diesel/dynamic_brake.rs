// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (dieselelectric_dynamic_brake_demand, dieselelectric_dynamic_brake_limit, update_dieselelectric_dynamic_brake, apply_dieselelectric_dynamic_brake)
//! The dynamic brake of a diesel-electric (`EDBrake=`): its motors work as generators into resistors.

use rsz_vehicle_def::fiz::{DieselDynamicBrake, DynamicBrakeControl};

use super::electric::{motor_current, set_force};
use super::numbers::{clamp, min};
use crate::controllers::positions;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::traction;

/// How hard the driver asks it to brake, 0 to 1 (`dieselelectric_dynamic_brake_demand`).
fn demand(turn: &mut Turn<'_, '_>, control: DynamicBrakeControl) -> f64 {
    match control {
        DynamicBrakeControl::Controller => {
            clamp(-turn.state().controllers.integrated.effective, 0.0, 1.0)
        }
        DynamicBrakeControl::Lever => traction::dynamic_brake_ratio(turn),
        DynamicBrakeControl::None => 0.0,
    }
}

/// Its force at full effort at the speed \[N\]: the most the motors take, above the speed where the power of the resistors
/// takes over, that power; between `EDBrakeV1` and `EDBrakeV0` it fades to nothing. A brake of direct current motors, whose
/// force grows with the speed, fades from 0 to the speed of its whole force; one of an inverter only at the stop
/// (`dieselelectric_dynamic_brake_limit`).
fn limit(brake: &DieselDynamicBrake, state: &VehicleState) -> f64 {
    let velocity = state.body.velocity.abs();
    let speed = state.body.speed;
    let mut limit = brake.max_force;
    if brake.max_power > 0.0 && velocity > 0.0 {
        limit = min(limit, brake.max_power / velocity);
    }
    if brake.fade_high > brake.fade_low {
        limit *= clamp(
            (speed - brake.fade_low) / (brake.fade_high - brake.fade_low),
            0.0,
            1.0,
        );
    } else if speed < brake.fade_low {
        limit = 0.0;
    }
    limit
}

/// The dynamic brake follows its demand, before the force of the drive (`update_dieselelectric_dynamic_brake`). The motors
/// brake while the engine runs, which excites them or keeps the control of the inverters going, with the direction set, the
/// overload relay closed, no power asked for and the wheels rolling; else there is no brake at once.
pub fn update_dynamic_brake(turn: &mut Turn<'_, '_>, dt: f64) {
    let (definition, state) = (turn.definition(), turn.state());
    let brake = definition.fiz.diesel_electric.dynamic_brake.clone();
    let no_power = if brake.control == DynamicBrakeControl::Controller {
        state.controllers.integrated.effective <= 0.0
    } else {
        positions::is_no_power(definition, state)
    };
    let ready = state.traction.main.line_breaker.closed
        && state.controllers.direction != 0
        && !state.traction.fuse_blown
        && !state.body.wheels.slipping
        && no_power;
    let mut level = 0.0;
    if ready {
        level = turn.state().diesel.dynamic_brake.level;
        level += clamp(
            demand(turn, brake.control) - level,
            -brake.rate * dt,
            brake.rate * dt,
        );
    }
    let state = turn.state_mut();
    let force = level * limit(&brake, state);
    state.diesel.dynamic_brake.level = level;
    state.diesel.dynamic_brake.force = force;
    state.air.brakes.electrodynamic.on = force > 0.0;
    if brake.blending {
        // the train brake of the locomotive lets off by the share of the force of the dynamic one (LSt, EStED)
        let share = if brake.max_force > 0.0 {
            force / brake.max_force
        } else {
            0.0
        };
        state.air.brakes.distributor.set_electrodynamic(share);
    }
}

/// Its force against the motion, in place of that of the drive (`apply_dieselelectric_dynamic_brake`): the ammeter shows
/// the current of the motors, the main generator gives nothing. Near the stop it is no more than what stops the vehicle
/// within the step: the whole force would turn round each time the speed crosses zero.
pub fn apply_dynamic_brake(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let velocity = state.body.velocity;
    let mut force = state.diesel.dynamic_brake.force;
    if dt > 0.0 {
        force = min(force, state.body.mass.total * velocity.abs() / dt);
    }
    let force = if velocity > 0.0 {
        -force
    } else if velocity < 0.0 {
        force
    } else {
        0.0
    };
    set_force(definition, state, force);
    state.traction.motor_current = motor_current(definition, state, state.traction.motor_moment);
    state.traction.engine_voltage = 0.0;
    state.traction.engine_power = 0.0;
}
