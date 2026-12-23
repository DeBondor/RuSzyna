// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (Current, UpdateSeriesMotorDynamicBrakeFlag, SeriesMotorCurrent, SeriesMotorDrivingCurrent, MotorFailuresCheck, SeriesMotorTractionForce, SeriesMotorDynamicBrake, Momentum, MomentumF)
//! Series wound motors started through resistors: the current of the motors as they are connected by the camshaft, their
//! moment, their failures, and the electrodynamic brake which works them as generators.

use rsz_vehicle_def::fiz::{DynamicBrakeKind, TrainKind};

use super::relays::fuse_off;
use crate::controllers::positions;
use crate::controllers::rows::{motor, resistors};
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::event::Event;
use crate::fleet::{Own, Turn};
use crate::numbers::{max, min};
use crate::state::VehicleState;
use crate::types::{Damage, Scope, chance, sign};

/// The resistance over which the motors count as running on the resistors \[ohm\].
const ON_RESISTORS: f64 = 0.01;
/// The shunting stage which counts as none at all: the motors taken off (255 in the original).
const NO_STAGE: i32 = 255;

/// Whether the low setting of the starting relay of a multiple unit keeps its motors in series, with their field shunted
/// (`ScndS`).
fn shunts_in_series(definition: &VehicleDefinition, state: &VehicleState) -> bool {
    definition.train_kind() == TrainKind::Emu
        && state.traction.min_current == definition.fiz.series.min_current_low
        && definition.fiz.control.shunt_in_series
}

/// The stage of field shunting now: that of the second controller, or of the position of the camshaft where it has a say
/// (`ScndInMain`).
fn shunt_stage(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    let row = resistors(definition, state.controllers.main_actual);
    if definition.fiz.control.second_in_main && row.shunt_stage != NO_STAGE {
        row.shunt_stage
    } else {
        state.controllers.second_actual
    }
}

/// The current of a series motor \[A\] at its revolutions \[1/s\] and the voltage of the circuit \[V\], as the camshaft and the
/// second controller connect the motors, into [`crate::traction::state::TractionState::motor_current`] (`Current`). With it
/// go the electrodynamic brake switched on and off, the power, and what too high a current or a speed breaks.
pub fn current(turn: &mut Turn<'_, '_>, revolutions: f64, voltage: f64) -> f64 {
    let powered = electrics::main_circuit_powered(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    update_dynamic_brake_flag(definition, state);

    let dynamic = &definition.fiz.brakes.dynamic;
    let braking = state.air.brakes.electrodynamic.on;
    let row = resistors(definition, state.controllers.main_actual);
    state.traction.resistors_on =
        row.resistance > ON_RESISTORS || (braking && dynamic.kind == DynamicBrakeKind::Automatic);

    let mut branches = 1.0;
    if definition.train_kind() == TrainKind::Et22
        && state.controllers.waits_on_first
        && state.controllers.main_actual > 1
    {
        // the camshaft of an ET22 between two connections: one branch is left out
        branches = 1.0 - 1.0 / f64::from(row.branches);
    }
    let circuit_resistance = definition.fiz.series.circuit_resistance;
    let mut resistance = row.resistance * branches + circuit_resistance;
    let mut motors = f64::from(row.motors);
    if shunts_in_series(definition, state) {
        motors = f64::from(row.motors.saturating_mul(row.branches));
        if row.branches > 1 {
            resistance = circuit_resistance;
        }
    }

    let excited = braking
        && !state.traction.fuse_blown
        && dynamic.kind == DynamicBrakeKind::Automatic
        && state.electrics.low_voltage.power_110v
        && state.traction.main.line_breaker.closed;
    let current = if excited {
        // the brake of an EP09 with its own excitation
        let curve = motor(definition, 0);
        let excitation = state.traction.brake_excitation;
        let flux = curve.fi * (saturation(excitation, curve.isat) - curve.fi0);
        -max(flux, 0.0) * revolutions * 2.0 / state.air.brakes.electrodynamic.resistance
    } else if row.branches == 0 || !state.traction.main.contactors.closed {
        0.0
    } else {
        connected_current(
            definition,
            state,
            powered,
            revolutions,
            voltage,
            resistance,
            motors,
        )
    };

    // the brakes on, a brake switched by hand gives nothing
    let cut_off = dynamic.kind == DynamicBrakeKind::Switch
        && (state.air.brakes.cylinder_pressure > 2.0 || state.air.brake_pipe.pressure < 3.6);
    let traction = &mut state.traction;
    if cut_off {
        traction.motor_current = 0.0;
        traction.total_current = 0.0;
    } else {
        traction.motor_current = current;
    }
    // by the current of all the motors of the step before
    traction.engine_power =
        traction.total_current.abs() * f64::from(row.motors.saturating_add(1)) * voltage.abs() / 1000.0;

    check_failures(turn, revolutions);
    turn.state().traction.motor_current
}

/// The automatic electrodynamic brake of an EP09 or of a multiple unit on or off, and the distributor told of it, which lets
/// the air out of the cylinders by it (`UpdateSeriesMotorDynamicBrakeFlag`).
fn update_dynamic_brake_flag(definition: &VehicleDefinition, state: &mut VehicleState) {
    let traction = &state.traction;
    let brakes = &mut state.air.brakes;
    let powered = state.electrics.low_voltage.power_110v;
    let brake = &mut brakes.electrodynamic;
    if definition.fiz.brakes.dynamic.kind == DynamicBrakeKind::Automatic {
        if definition.train_kind() == TrainKind::Emu {
            let excited = traction.tuhex.active
                || traction.brake_excitation > definition.fiz.series.tuhex.min_excitation;
            brake.on = powered && excited && brake.unit_works;
        } else {
            let asked = brakes.distributor.electrodynamic_pressure();
            if (asked < 0.25 && traction.brake_excitation < 1.0) || brakes.cylinder_pressure > 2.1 {
                brake.on = false;
            } else if brakes.cylinder_pressure > 0.25 && asked > 0.25 {
                brake.on = true;
            }
            brake.on = brake.on && powered;
        }
    }
    let share = if brake.on {
        (traction.motor_current / 350.0).abs()
    } else {
        0.0
    };
    brakes.distributor.set_electrodynamic(share);
}

/// The current of the motors connected, at their revolutions and the voltage, through a resistance \[ohm\], so many motors in
/// series (`SeriesMotorCurrent`).
fn connected_current(
    definition: &VehicleDefinition,
    state: &VehicleState,
    powered: bool,
    revolutions: f64,
    voltage: f64,
    resistance: f64,
    motors: f64,
) -> f64 {
    if state.controllers.second_actual >= NO_STAGE {
        return 0.0;
    }
    let stage = shunt_stage(definition, state);
    let winding = definition.fiz.series.winding_resistance;
    if !state.air.brakes.electrodynamic.on {
        let resistance = motors * winding + resistance;
        return driving_current(
            definition,
            powered,
            revolutions,
            voltage,
            resistance,
            motors,
            stage,
        );
    }
    // only an ET42 brakes on its starting resistors; elsewhere the current is cut off
    if definition.fiz.brakes.dynamic.kind == DynamicBrakeKind::Switch
        && definition.train_kind() == TrainKind::Et42
    {
        -motor(definition, stage).fi * revolutions / (winding + resistance)
    } else {
        0.0
    }
}

/// The current of the motors driving (`SeriesMotorDrivingCurrent`): the flux goes with I / (I + Isat), so the balance of the
/// voltages is a quadratic equation.
fn driving_current(
    definition: &VehicleDefinition,
    powered: bool,
    revolutions: f64,
    voltage: f64,
    resistance: f64,
    motors: f64,
    stage: i32,
) -> f64 {
    if !powered {
        return 0.0;
    }
    let curve = motor(definition, stage);
    let corrected = voltage + motors * revolutions * curve.fi0 * curve.fi;
    let isat = sign(corrected) * curve.isat;
    let sum = isat * resistance + motors * curve.fi * revolutions - corrected;
    let root = (sum * sum + 4.0 * corrected * isat * resistance).sqrt();
    let rest = corrected - isat * resistance - motors * curve.fi * revolutions;
    let current = if voltage > 0.0 {
        (rest + root) / (2.0 * resistance)
    } else {
        (rest - root) / (2.0 * resistance)
    };
    // a circuit without any resistance is a mistake in the definition, whose endless current the original takes on
    if current.is_finite() { current } else { 0.0 }
}

/// The flux of a motor at a current, of that at an endless one. A definition may leave out the curve of its motors: the
/// original then divides 0 by 0 without a current, and the whole train is lost in it. Here there is no flux.
fn saturation(current: f64, isat: f64) -> f64 {
    let sum = current + isat;
    if sum == 0.0 { 0.0 } else { current / sum }
}

/// The line breaker opens, and the motors break, by too high revolutions or too much current (`MotorFailuresCheck`).
fn check_failures(turn: &mut Turn<'_, '_>, revolutions: f64) {
    let current = turn.state().traction.motor_current.abs();
    if current.is_nan() || current <= 0.0 {
        return;
    }
    let speed = revolutions.abs();
    let most = turn.definition().fiz.engine.max_revolutions;
    // a flashover at the commutator
    if turn.chance(speed, most * 1.1, chance::ENGINE_PROBLEM) && open_line_breaker(turn) {
        turn.emit(Event::OutOfTheOrdinary);
    }
    // a damaged motor leaks to the ground
    let leaking = f64::from(turn.definition().fiz.series.max_current_low) / 10.0;
    if turn.state().body.damage.has(Damage::ENGINE)
        && turn.chance(current, leaking, chance::ENGINE_PROBLEM)
        && open_line_breaker(turn)
    {
        turn.emit(Event::OutOfTheOrdinary);
    }
    // the breaker opened above changes nothing in the current of this step
    let overload = f64::from(turn.state().traction.max_current) * 2.0;
    if (turn.chance(current, overload, chance::ENGINE_PROBLEM)
        || turn.chance(speed, most * 1.11, chance::ENGINE_PROBLEM))
        && turn.state_mut().body.damage.insert(Damage::ENGINE)
    {
        turn.emit(Event::OutOfTheOrdinary);
    }
}

fn open_line_breaker(turn: &mut Turn<'_, '_>) -> bool {
    electrics::main_switch(turn, false, Scope::Consist) == Ok(true)
}

/// The moment of a motor \[N m\] at a current \[A\] (`Momentum`).
pub fn momentum(definition: &VehicleDefinition, state: &VehicleState, current: f64) -> f64 {
    let curve = motor(definition, shunt_stage(definition, state));
    curve.mfi * current * (saturation(current.abs(), curve.m_isat) - curve.mfi0)
}

/// The moment of a motor \[N m\] at a current \[A\] with its excitation set apart \[A\], on a stage of field shunting
/// (`MomentumF`).
pub fn momentum_excited(definition: &VehicleDefinition, current: f64, excitation: f64, stage: i32) -> f64 {
    let curve = motor(definition, stage);
    let flux = saturation(excitation.abs(), curve.m_isat) - curve.mfi0;
    curve.mfi * current * max(flux, 0.0)
}

/// The force of the series motors, from their current, and the current of all of them (`SeriesMotorTractionForce`).
pub(super) fn traction_force(turn: &mut Turn<'_, '_>, dt: f64) {
    let state = turn.state();
    // two sections of an ET42 in series
    let in_series = turn.definition().train_kind() == TrainKind::Et42
        && state.traction.max_current == turn.definition().fiz.series.max_current_high;
    let revolutions = state.traction.revolutions;
    let voltage = state.traction.engine_voltage;
    let on_motors = if in_series { voltage / 2.0 } else { voltage };
    let motor_current = current(turn, revolutions, on_motors);

    let Own {
        definition, state, ..
    } = turn.own();
    state.traction.engine_voltage = if in_series { on_motors * 2.0 } else { on_motors };
    state.traction.motor_moment = momentum(definition, state, motor_current);
    if definition.train_kind() == TrainKind::Et42
        && state.air.brakes.electrodynamic.on
        && motor_current.abs() > 300.0
    {
        fuse_off(turn);
    }
    let Own {
        definition, state, ..
    } = turn.own();
    let kind = definition.fiz.brakes.dynamic.kind;
    if kind == DynamicBrakeKind::Automatic && state.air.brakes.electrodynamic.on {
        regulate_dynamic_brake(definition, state, dt);
    }

    let row = resistors(definition, state.controllers.main_actual);
    let branches = f64::from(row.branches);
    if definition.train_kind() == TrainKind::Et22 && state.controllers.waits_on_first {
        // the jerk as an ET22 changes the connection of its motors
        state.traction.motor_moment = state.traction.motor_moment * branches / (branches + 1.0);
    }

    let delay = positions::delays(definition, state).up;
    let traction = &mut state.traction;
    if traction.motor_current.abs() > f64::from(traction.max_current) {
        traction.overload_time += dt;
    } else {
        traction.overload_time = 0.0;
    }
    if traction.overload_time > delay / 2.0 {
        fuse_off(turn);
    }

    let Own {
        definition, state, ..
    } = turn.own();
    let braking = state.air.brakes.electrodynamic.on
        && matches!(kind, DynamicBrakeKind::Automatic | DynamicBrakeKind::Switch);
    let circuits = if braking {
        // two pairs of motors in an EP09
        2.0
    } else if shunts_in_series(definition, state) {
        1.0
    } else {
        branches
    };
    let transmission = &definition.fiz.engine.transmission;
    let axles = f64::from(state.controllers.disconnector.powered_axles);
    let traction = &mut state.traction;
    traction.total_current = traction.motor_current * circuits;
    traction.wheel_moment = traction.motor_moment * transmission.ratio * transmission.efficiency;
    traction.wheel_force = traction.wheel_moment * 2.0 / definition.wheel_diameter();
    traction.force = traction.wheel_force * axles;
}

/// The regulator of the automatic electrodynamic brake (`SeriesMotorDynamicBrake`, TUHEX): it moves the excitation so that the
/// sum of it and of the current of the motors stays at its setting, in some units by the stage of the electropneumatic brake.
fn regulate_dynamic_brake(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let config = &definition.fiz.series.tuhex;
    let dynamic = &definition.fiz.brakes.dynamic;
    let speed = state.body.speed;
    let traction = &mut state.traction;
    let brakes = &mut state.air.brakes;
    let tuhex = &mut traction.tuhex;
    let excitation = &mut traction.brake_excitation;
    let resistance = &mut brakes.electrodynamic.resistance;
    if config.stages > 0 {
        if speed > 100.0 {
            tuhex.stage = tuhex.stage.min(1);
        }
        match tuhex.stage {
            1 => {
                tuhex.sum = config.sum1;
                *resistance = dynamic.resistance1;
            }
            2 => {
                tuhex.sum = config.sum2;
                *resistance = dynamic.resistance1;
            }
            3 => {
                tuhex.sum = config.sum3;
                // at the top of the excitation the other resistor comes in, with the field taken off meanwhile
                if *excitation > 0.99 * config.max_excitation && *resistance == dynamic.resistance1 {
                    tuhex.resistors_change = true;
                }
                if tuhex.resistors_change && *excitation < 0.5 * config.max_excitation {
                    tuhex.resistors_change = false;
                    *resistance = dynamic.resistance2;
                }
            }
            _ => {
                *resistance = dynamic.resistance1;
                tuhex.sum = 0.0;
            }
        }
    }
    let current = traction.motor_current;
    let asked = brakes.distributor.electrodynamic_pressure();
    if *excitation + current.abs() > tuhex.sum + config.difference
        || asked < 0.25
        || tuhex.resistors_change
        || (tuhex.stage == 0 && config.stages > 0)
    {
        *excitation -= 500.0 * dt;
        if *excitation < config.min_excitation {
            *excitation = 0.0;
            brakes.electrodynamic.on = false;
        }
    } else if brakes.electrodynamic.on && *excitation + current.abs() < tuhex.sum - config.difference {
        *excitation += 70.0 * dt;
        *excitation = min(max(*excitation, config.min_excitation), config.max_excitation);
    }
    if traction.brake_excitation > 0.0 {
        traction.motor_moment = momentum_excited(definition, current, traction.brake_excitation, 0);
    }
}

#[cfg(test)]
mod tests;
