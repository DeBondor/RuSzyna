// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/pneumatics.cpp (LocalBrakeRatio, ManualBrakeRatio, IncManualBrakeLevel, DecManualBrakeLevel)
//! The hand brake, and how far on the brakes worked by hand are.

use rsz_brakes::{HandleKind, OperatingModes};

use crate::body::sleep;
use crate::definition::VehicleDefinition;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::HAND_BRAKE_NOTCHES;

/// How far the independent brake is on, 0 to 1 (`LocalBrakeRatio`). With the handle of the EN57 it is the electropneumatic
/// brake of that handle.
pub fn local_brake_ratio(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let brakes = &state.air.brakes;
    if definition.brakes.handle != HandleKind::MHZ_EN57 {
        return brakes.levers.independent;
    }
    if brakes.operating_mode.bits() >= OperatingModes::EP.bits() {
        brakes.handle.ep_at(brakes.levers.handle_real)
    } else {
        0.0
    }
}

/// How far the hand brake is on, 0 to 1 (`ManualBrakeRatio`).
pub fn manual_brake_ratio(state: &VehicleState) -> f64 {
    f64::from(state.air.brakes.levers.hand_brake) / f64::from(HAND_BRAKE_NOTCHES)
}

/// Turns the hand brake by so many notches, less than 0 to release it. Returns whether it moved.
pub fn turn_hand_brake(state: &mut VehicleState, notches: i32) -> bool {
    let lever = &mut state.air.brakes.levers.hand_brake;
    let before = *lever;
    *lever = before.saturating_add(notches).clamp(0, HAND_BRAKE_NOTCHES);
    *lever != before
}

/// The hand brake turned on by so many notches (`IncManualBrakeLevel`). False with it fully on already.
pub fn inc_manual_brake_level(turn: &mut Turn<'_, '_>, notches: i32) -> bool {
    let state = turn.state_mut();
    if state.air.brakes.levers.hand_brake >= HAND_BRAKE_NOTCHES {
        return false;
    }
    turn_hand_brake(state, notches.max(0));
    sleep::wake_for_brake(turn);
    true
}

/// The hand brake turned off by so many notches (`DecManualBrakeLevel`). False with it off already.
pub fn dec_manual_brake_level(turn: &mut Turn<'_, '_>, notches: i32) -> bool {
    let state = turn.state_mut();
    if state.air.brakes.levers.hand_brake <= 0 {
        return false;
    }
    turn_hand_brake(state, notches.max(0).saturating_neg());
    sleep::wake_for_brake(turn);
    true
}
