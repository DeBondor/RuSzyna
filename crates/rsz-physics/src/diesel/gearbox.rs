// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/diesel.cpp (dizel_EngageSwitch, dizel_EngageChange, dizel_AutoGearCheck, dizel_GearShiftCheck, dizel_GearShiftRequest, dizel_ClutchCheck, dizel_ClutchByController, dizel_ClutchByIntegratedController)
//! The clutch of a diesel engine and its gearbox, which shifts by the speed.
//!
//! The gears are the rows of `MotorParamTable:`, a neutral one has no ratio; the gear now is
//! [`crate::controllers::state::ControllerState::second_actual`]. The clutch goes in with the position of the controller
//! (the last column of `DList:`) or with the integrated controller, and out for a change of the gear.

use super::engine::is_digital;
use super::numbers::max;
use crate::controllers::positions;
use crate::controllers::rows::{motor, resistors};
use crate::definition::VehicleDefinition;
use crate::state::VehicleState;

/// Asks the clutch to go so far in, 0 to 1 (`dizel_EngageSwitch`).
fn engage(state: &mut VehicleState, target: f64) {
    state.diesel.engine.clutch = target;
}

/// The clutch follows what is asked of it, in and out at a speed of its own (`dizel_EngageChange`).
pub(super) fn press_clutch(definition: &VehicleDefinition, state: &mut VehicleState, dt: f64) {
    let engine = &mut state.diesel.engine;
    let speed = if engine.clutch_pressure - engine.clutch > 0.0 {
        definition.fiz.engine.engage_down_speed
    } else {
        definition.fiz.engine.engage_up_speed
    };
    // a long step counts for half of the longest one, as it always did
    let dt = if dt > 0.2 { 0.1 } else { dt };
    if (engine.clutch_pressure - engine.clutch).abs() < 0.11 {
        engine.clutch_pressure = engine.clutch;
    } else {
        engine.clutch_pressure += speed * dt * (engine.clutch - engine.clutch_pressure);
    }
}

/// The gears change by the speed, and the clutch goes by the controller (`dizel_AutoGearCheck`). Returns whether something
/// of the gearbox acted.
pub(super) fn check_gears(definition: &VehicleDefinition, state: &mut VehicleState) -> bool {
    if !state.traction.main.line_breaker.closed {
        return false;
    }
    let gear = motor(definition, state.controllers.second_actual);
    let demand = state.controllers.integrated.effective;
    // up at the speed of the shunt mode without power, at that of the gear with all of it
    let up = if gear.mfi0 != 0.0 {
        gear.mfi0 + (gear.mfi - gear.mfi0) * max(0.0, demand)
    } else {
        gear.mfi
    };
    let down = if gear.fi0 != 0.0 && demand <= 0.0 {
        gear.fi0
    } else {
        gear.fi
    };
    let acted = gear.auto_switch && shift(definition, state, up, down);
    check_clutch(definition, state);
    acted
}

/// The automatic gearbox: a gear up over one speed \[km/h\], down under another, changed once the clutch is out
/// (`dizel_GearShiftCheck`).
fn shift(definition: &VehicleDefinition, state: &mut VehicleState, up: f64, down: f64) -> bool {
    let mut acted = false;
    let drives = resistors(definition, state.controllers.main).motors != 0;
    if !drives && definition.fiz.diesel.torque_converter.is_none() {
        if state.diesel.engine.clutch > 0.0 {
            engage(state, 0.0);
        }
        if positions::is_no_power(definition, state) && state.controllers.second_actual > 0 {
            state.diesel.engine.gear_shift = -1.0;
        }
    } else {
        acted = ask_shift(definition, state, up, down);
    }
    let engine = &mut state.diesel.engine;
    if engine.clutch_pressure < 0.1 && engine.gear_shift != 0.0 {
        let gear = &mut state.controllers.second_actual;
        *gear = if engine.gear_shift == 1.0 {
            gear.saturating_add(1)
        } else {
            gear.saturating_sub(1)
        };
        engine.gear_shift = 0.0;
        engage(state, 1.0);
        acted = true;
    }
    acted
}

/// Asks for another gear where the gearbox shifts by itself (`dizel_GearShiftRequest`).
fn ask_shift(definition: &VehicleDefinition, state: &mut VehicleState, up: f64, down: f64) -> bool {
    let gear = state.controllers.second_actual;
    if !motor(definition, gear).auto_switch || state.diesel.engine.gear_shift != 0.0 {
        return false;
    }
    let speed = state.body.speed;
    let asked = if speed > up {
        if gear >= definition.fiz.control.second_positions {
            return false;
        }
        1.0
    } else if speed < down && gear > 0 {
        -1.0
    } else {
        return false;
    };
    state.diesel.engine.gear_shift = asked;
    true
}

/// How far the clutch is asked in, by the controller and the gear (`dizel_ClutchCheck`).
fn check_clutch(definition: &VehicleDefinition, state: &mut VehicleState) {
    let target = if state.diesel.engine.gear_shift != 0.0 {
        0.0
    } else if is_digital(definition) {
        by_integrated_controller(definition, state)
    } else {
        by_controller(definition, state)
    };
    engage(state, target);
    let neutral = motor(definition, state.controllers.second_actual).m_isat <= 0.0;
    if neutral {
        engage(state, 0.0);
    }
    // without the automatic gearbox the gear is that of the second controller
    if !state.controllers.auto_relay {
        state.controllers.second_actual = state.controllers.second;
    }
}

/// Half or fully in by the position of the controller, fully over the speed of the full engagement
/// (`dizel_ClutchByController`).
fn by_controller(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let row = resistors(definition, state.controllers.main);
    let fast = state.body.speed > definition.fiz.diesel.full_engage_velocity;
    let slipping = |share: f64| if fast { 1.0 } else { share };
    match row.motors {
        1 => 0.5,
        2 => 1.0,
        3 => slipping(0.5),
        4 => slipping(0.66),
        5 => slipping(0.35 * (1.0 + row.resistance) * row.resistance),
        _ if definition.fiz.diesel.torque_converter.is_some() && state.diesel.converter.fill > 0.01 => 1.0,
        _ => 0.0,
    }
}

/// In with the converter filled or the power asked, half in for the retarder (`dizel_ClutchByIntegratedController`).
fn by_integrated_controller(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let converter = definition.fiz.diesel.torque_converter.as_ref();
    let filled = converter.is_some() && state.diesel.converter.fill > 0.01;
    if filled || state.controllers.integrated.effective > 0.005 {
        return 1.0;
    }
    let retarder = converter.and_then(|converter| converter.retarder.as_ref());
    if retarder.is_some_and(|retarder| state.body.speed > retarder.engage_velocity)
        && state.diesel.retarder.fill > 0.01
    {
        0.5
    } else {
        0.0
    }
}
