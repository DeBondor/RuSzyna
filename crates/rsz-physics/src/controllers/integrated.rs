// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (CheckEIMIC, EIMIC*, UniversalControllerTrainBrake)
//! The controller which drives and brakes with one lever: what the driver asks for, from -1, the full brake, to 1, the full
//! power.
//!
//! There are four kinds of it, [`EimController`]. In all of them the independent brake, or the lever of the ED brake where it
//! is apart, brakes too.

use rsz_brakes::HandleKind;
use rsz_vehicle_def::fiz::EimController;

use super::main::{decrease, increase};
use super::{positions, rows, universal_steps};
use crate::air;
use crate::air::levers::local_brake_ratio;
use crate::electrics;
use crate::fleet::{Own, Turn};
use crate::numbers::{clamp, max, min};
use crate::traction;
use crate::types::{INDEPENDENT_BRAKE_STEPS, Side};

/// How fast the positions of [`EimController::Pace`] move the demand \[1/s\].
const PACE: f64 = 0.14;
/// How far the demand moves as the controller moves onto a position.
const FIRST_STEP: f64 = 0.01;
/// How fast the independent brake of the Traxx goes on and off \[1/s\].
const TRAXX_BRAKE_PACE: f64 = 0.17;
/// The most the controller asks for where the drive isn't ready: enough to count as a demand, too little to move.
const LEAST_DEMAND: f64 = 0.001;

/// The integrated controller in the frame, into [`super::state::IntegratedController::demand`] (`CheckEIMIC`).
pub fn check_eimic(turn: &mut Turn<'_, '_>, dt: f64) {
    let braking = brake_demand(turn);
    match turn.definition().fiz.control.eim_controller {
        EimController::Direct => from_position(turn, braking),
        EimController::Pace => at_a_pace(turn, dt),
        EimController::Elf => from_four_positions(turn, dt),
        EimController::List => from_list(turn, dt, braking),
    }
    if turn.definition().fiz.brakes.independent_traxx {
        traxx_brake(turn, dt);
    }
    limit(turn);
}

/// A value within two bounds. Of bounds which cross, as those of a definition may, the upper one counts (`safe_clamp`).
pub(super) fn within(value: f64, low: f64, high: f64) -> f64 {
    min(max(value, low), high)
}

/// How hard the levers of the brakes ask to brake, 0 to 1. A lever of the ED brake of its own fades with the speed, as the
/// ED brake does: the air brake isn't to make up for it, being on another lever.
fn brake_demand(turn: &mut Turn<'_, '_>) -> f64 {
    if !turn.definition().fiz.brakes.dynamic.split_from_pneumatic {
        return local_brake_ratio(turn.definition(), turn.state());
    }
    let demand = traction::dynamic_brake_ratio(turn);
    let braking = &turn.definition().fiz.induction.braking;
    let (off, full) = (braking.off_speed, braking.full_speed);
    if full > off + 0.001 {
        demand * clamp((turn.state().body.speed - off) / (full - off), 0.0, 1.0)
    } else {
        demand
    }
}

/// The position itself is the demand (`EIMICFromController`), or the analogue lever, or the brake asked for.
fn from_position(turn: &mut Turn<'_, '_>, braking: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let control = &definition.fiz.control;
    let zero = if control.eim_additional_zeros { 1.0 } else { 0.0 };
    let last = f64::from(control.main_positions);
    let controllers = &mut state.controllers;
    let integrated = &mut controllers.integrated;
    let mut demand = if braking > 0.01 {
        -braking
    } else if integrated.analog > 0.01 {
        integrated.analog
    } else if control.main_positions == 0 {
        // 0 by 0 in the original, a demand which isn't a number
        0.0
    } else {
        f64::from(controllers.main) / last
    };
    if control.eim_additional_zeros || control.eim_emergency {
        // the first position is a zero too, and the last one of the brake is the emergency brake: the rest covers all the way
        if demand > 0.001 {
            demand = (demand * last / (last - zero) - zero / (last - zero)).max(0.002);
        }
        if demand < -0.001 && definition.brakes.handle != HandleKind::MHZ_EN57 {
            let steps = f64::from(INDEPENDENT_BRAKE_STEPS);
            let lost = if control.eim_emergency { 1.0 } else { 0.0 } + zero;
            demand = (demand * steps / (steps - lost) + zero / (steps - lost)).min(-0.002);
        }
    }
    if demand > 0.001 && controllers.speed_control.active {
        demand = max(demand, control.speed_control.min_power);
    }
    integrated.demand = demand;
}

/// The positions B+ to TMax move the demand at a steady pace (`EIMICFromSteps`).
fn at_a_pace(turn: &mut Turn<'_, '_>, dt: f64) {
    let controllers = &mut turn.state_mut().controllers;
    let position = controllers.main;
    let demand = &mut controllers.integrated.demand;
    let step = dt * PACE;
    match position {
        // B+: down to -1
        0 => *demand -= within(1.0 + *demand, 0.0, step),
        // B: down to 0
        1 => *demand -= within(*demand, 0.0, step),
        // B-, 0, T-: to 0 from both sides
        2..=4 => {
            *demand -= within(*demand, 0.0, step);
            *demand += within(0.0 - *demand, 0.0, step);
        }
        // T: up to 0
        5 => *demand += within(0.0 - *demand, 0.0, step),
        // T+ and TMax: up to 1
        6 | 7 => *demand += within(1.0 - *demand, 0.0, step),
        _ => {}
    }
    if (position >= 3 && *demand < 0.0) || (position <= 3 && *demand > 0.0) {
        *demand = 0.0;
    }
}

/// The controller of the Elf (`EIMICFromFourPositions`): the positions move the demand towards -1, 0 or 1 once it has stood
/// on one for the delay of the controller, a little at once as it comes onto it. The lowest one asks for the whole brake right
/// away (in the original since eu07/maszyna#1540), and so does the position of the emergency brake under it.
fn from_four_positions(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let delays = positions::delays(definition, state);
    let full_brake = positions::emergency_positions(definition);
    let since_switch = state.traction.main.contactors.since_switch;
    let controllers = &mut state.controllers;
    let stands = controllers.main_actual == controllers.main;
    let demand = &mut controllers.integrated.demand;
    if controllers.main <= full_brake {
        // the brake pipe is emptied by the pneumatics, in the position of the emergency brake
        *demand = -1.0;
    } else if !stands || since_switch > delays.initial {
        // the delay of the positions is their pace here [1/s]
        let step = if stands { dt * delays.up } else { FIRST_STEP };
        match controllers.main - full_brake {
            1 => {
                *demand -= within(1.0 + *demand, 0.0, step);
                if *demand > 0.0 {
                    *demand = 0.0;
                }
            }
            2 => *demand -= within(*demand, 0.0, step),
            3 => *demand += within(0.0 - *demand, 0.0, step),
            4 => {
                *demand += within(1.0 - *demand, 0.0, step);
                if *demand < 0.0 {
                    *demand = 0.0;
                }
            }
            _ => {}
        }
    }
    follow_controller(turn, dt);
}

/// The time since the controller came onto its position goes on, or starts anew on another one.
fn follow_controller(turn: &mut Turn<'_, '_>, dt: f64) {
    let state = turn.state_mut();
    let contactors = &mut state.traction.main.contactors;
    let controllers = &mut state.controllers;
    if controllers.main_actual == controllers.main {
        contactors.since_switch += dt;
    } else {
        contactors.since_switch = 0.0;
        controllers.main_actual = controllers.main;
    }
}

/// -1, 0 or 1, unlike [`crate::types::sign`] 0 for 0.
fn sign_or_zero(value: f64) -> f64 {
    if value < 0.0 {
        -1.0
    } else if value > 0.0 {
        1.0
    } else {
        0.0
    }
}

/// The controller of the positions of `UCList:` (`EIMICFromUniversalController`), with the train brake on the same lever or
/// not.
fn from_list(turn: &mut Turn<'_, '_>, dt: f64, braking: f64) {
    if turn.definition().fiz.control.universal.integrated_pneumatic_brake {
        train_brake(turn);
    }
    let Own {
        definition, state, ..
    } = turn.own();
    let universal = &definition.fiz.control.universal;
    let delays = positions::delays(definition, state);
    let since_switch = state.traction.main.contactors.since_switch;
    let emergency = positions::is_emergency(definition, state);
    let controllers = &mut state.controllers;
    let stands = controllers.main_actual == controllers.main;
    if emergency {
        // the emergency brake brakes in full at once, whatever the steps of its row
        controllers.integrated.demand = -1.0;
    } else if !stands || since_switch > delays.initial {
        let position = rows::universal(definition, controllers.main);
        let step = |speed: f64| {
            if stands {
                dt * speed
            } else {
                sign_or_zero(speed) * FIRST_STEP
            }
        };
        let integrated = &mut controllers.integrated;
        let mut ramped = integrated.demand;
        ramped -= within(-position.target + ramped, 0.0, step(position.speed_down));
        ramped += within(position.target - ramped, 0.0, step(position.speed_up));
        ramped = within(ramped, position.min, position.max);
        integrated.demand = if universal.step > 0.0 {
            universal_steps::stepped(
                integrated.demand,
                ramped,
                position,
                universal.step,
                !stands,
                &mut integrated.step_progress,
            )
        } else {
            ramped
        };
    }
    follow_controller(turn, dt);

    let Own {
        definition, state, ..
    } = turn.own();
    if positions::in_emergency_loop(definition, state) {
        // the demand is the emergency brake itself, whatever the pneumatic brake or the independent one does
        return;
    }
    let universal = &definition.fiz.control.universal;
    let demand = &mut state.controllers.integrated.demand;
    let pneumatic = state.air.brakes.distributor.electrodynamic_pressure();
    if pneumatic > 0.3 && *demand < 0.0 && !universal.integrated_local_brake {
        // the retarder goes off as the air brake brakes
        *demand = 0.0;
    }
    if !universal.integrated_brake && !universal.integrated_local_brake && braking > 0.01 {
        *demand = -braking;
    }
}

/// The train brake on the lever of the universal controller (`UniversalControllerTrainBrake`): the handle goes to the mode of
/// the position, or, as the handle was moved alone, the controller to the nearest position of its mode.
fn train_brake(turn: &mut Turn<'_, '_>) {
    let mode = |turn: &Turn<'_, '_>, position: i32| rows::universal(turn.definition(), position).mode;
    let handle = |turn: &Turn<'_, '_>| turn.state().air.brakes.levers.handle;
    let set = |turn: &mut Turn<'_, '_>, mode: i32| {
        let _ = air::brake_level_set(turn, f64::from(mode));
    };
    let main = turn.state().controllers.main;
    let last = turn.definition().fiz.control.main_positions;
    if mode(turn, main) == handle(turn) || turn.state().controllers.main_actual != main {
        // the controller was moved
        let wanted = mode(turn, main);
        set(turn, wanted);
        return;
    }
    let (lowest, highest) = (mode(turn, last), mode(turn, 0));
    if handle(turn) < lowest {
        set(turn, lowest);
    }
    if handle(turn) > highest {
        set(turn, highest);
    }
    let cab = &turn.state().cab;
    if cab.active != cab.occupied || !cab.master {
        return;
    }
    // the original doesn't look whether the controller moved, and would wait for ever for one which doesn't
    while handle(turn) > mode(turn, turn.state().controllers.main) && decrease(turn, 1) {}
    while handle(turn) < mode(turn, turn.state().controllers.main) && increase(turn, 1) {}
}

/// The independent brake of the Traxx goes on and off by the time its lever is held (`EIMICTraxxLocalBrake`). It takes the
/// drive away.
fn traxx_brake(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let lever = local_brake_ratio(definition, state);
    let highest = definition.fiz.brakes.max_cylinder_pressure.local;
    let brakes = &state.air.brakes;
    let integrated = &mut state.controllers.integrated;
    let brake = &mut integrated.local_brake;
    if lever < 0.4 {
        *brake -= dt * TRAXX_BRAKE_PACE;
    }
    if lever > 0.6 {
        *brake += dt * TRAXX_BRAKE_PACE;
        *brake = max(*brake, brakes.cylinder_pressure / highest);
    } else if *brake < brakes.distributor.electrodynamic_pressure() / highest {
        // the lever holds what there is, unless the train brake has more
        *brake = 0.0;
    }
    *brake = clamp(*brake, 0.0, 1.0);
    if *brake > 0.04 && integrated.demand > 0.0 {
        integrated.demand = 0.0;
    }
}

/// What the vehicle lets the controller ask for (`EIMICLimit`): no drive without power, on the spring brake, with the brake
/// pipe locked, without a direction or with the doors permitted to open.
fn limit(turn: &mut Turn<'_, '_>) {
    let powered = electrics::main_circuit_powered(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    let spring = &definition.fiz.brakes.spring;
    let brakes = &state.air.brakes;
    let power = (powered || definition.power() == 0.0)
        && (!brakes.spring.active || !spring.cuts_off_drive)
        && !brakes.pipe_lock.locked
        && state.controllers.direction_absolute != 0;
    let permitted = state.doors.sides[Side::Left].open_permit || state.doors.sides[Side::Right].open_permit;
    let highest = if permitted {
        if brakes.spring.active && spring.releases_parking_with_door_open {
            LEAST_DEMAND
        } else {
            0.0
        }
    } else if power {
        1.0
    } else {
        LEAST_DEMAND
    };
    let demand = &mut state.controllers.integrated.demand;
    *demand = within(*demand, -1.0, if power { highest } else { 0.0 });
    // the train protection takes the traction away, the brake stays
    if state.security.protection.atp.demand().traction_cut_off {
        *demand = min(*demand, 0.0);
    }
}
