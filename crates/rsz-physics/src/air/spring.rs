// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (UpdateSpringBrake, SpringBrakeActivate, SpringBrakeShutOff, SpringBrakeRelease)
//! The spring brake: a spring brakes, and air of the main pipe holds it back.

use rsz_brakes::flow::{max, min, pf};
use rsz_vehicle_def::fiz::{self, Couplings};

use super::state::{BrakeState, TrainPipe};
use crate::body::sleep;
use crate::commands::CommandResult;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::wire::WireCommand;
use crate::fleet::Turn;

/// The air of the spring brake in a step, a part of that of the main pipe (`UpdateSpringBrake`).
///
/// The flows aren't multiplied by the time of the step, so the brake works the faster the more steps a second has. The
/// original has it so, and the areas of the definitions go by that.
pub(super) fn update_spring_brake(
    config: &fiz::SpringBrake,
    brakes: &mut BrakeState,
    main_pipe: &mut TrainPipe,
) {
    // a bypass holds the spring back by the pressure of the cylinders, so that both don't brake at once
    let bypass = if config.valve_pneumatic_area > 0.0 {
        brakes.cylinder_pressure
    } else {
        0.0
    };
    let spring = &mut brakes.spring;
    if spring.activate {
        let flow = pf(bypass, spring.pressure, config.valve_on_area);
        spring.cylinder.flow(-flow);
    } else {
        let set = if spring.connected {
            config.max_set_pressure
        } else {
            0.0
        };
        let wanted = min(max(set, bypass), main_pipe.reservoir.pressure());
        let flow = pf(wanted, spring.pressure, config.valve_off_area);
        spring.cylinder.flow(-flow);
        // with a minus it is taken from the main pipe, but the original only gives air back to it, and so fills the
        // cylinder of nothing
        main_pipe.reservoir.flow(max(flow, 0.0));
    }
    if spring.pressure > config.reset_pressure {
        spring.ready = true;
    }
    let threshold = if spring.active {
        config.pressure_off
    } else {
        config.pressure_on
    };
    spring.active = spring.pressure < threshold;
    spring.release = false;
    spring.cylinder.act();
    spring.pressure = spring.cylinder.pressure();
}

/// Switches the spring brake, here and along the train. Returns whether that changed the one of this vehicle; without a
/// voltage nothing happens (`SpringBrakeActivate`).
pub fn spring_brake_activate(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let state = turn.state();
    let voltage = &state.electrics.low_voltage;
    if !voltage.power_24v && !voltage.power_110v {
        return Ok(false);
    }
    let direction = f64::from(state.cab.active);
    let couplings = turn.definition().fiz.brakes.spring.control_couplings;
    send_ctrl_to_next(
        turn,
        WireCommand::SpringBrakeActivate,
        if on { 1.0 } else { 0.0 },
        direction,
        Couplings(couplings.cast_unsigned()),
    );
    let activate = &mut turn.state_mut().air.brakes.spring.activate;
    if *activate == on {
        return Ok(false);
    }
    *activate = on;
    sleep::wake_for_brake(turn);
    Ok(true)
}

/// Shuts the spring brake off for a fault, or opens it again. Returns whether that changed it (`SpringBrakeShutOff`).
pub fn spring_brake_shut_off(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let connected = &mut turn.state_mut().air.brakes.spring.connected;
    let changes = *connected == on;
    *connected = !on;
    Ok(changes)
}

/// Releases a spring brake without air by its rod. Returns whether it had anything to release (`SpringBrakeRelease`).
pub fn spring_brake_release(turn: &mut Turn<'_, '_>) -> CommandResult {
    let own = turn.own();
    let spring = &mut own.state.air.brakes.spring;
    let least = own.definition.fiz.brakes.spring.min_force_pressure;
    if !spring.ready || spring.cylinder.pressure() >= least {
        return Ok(false);
    }
    spring.ready = false;
    sleep::wake_for_brake(turn);
    Ok(true)
}
