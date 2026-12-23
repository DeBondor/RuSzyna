// SPDX-License-Identifier: MPL-2.0
//! The doors, the cabs, the derailments and the devices which watch the driver.

use rsz_physics::types::Side;

use super::{Column, standing, columns, places};

pub const ALONE: &[Column] = columns! {
    "atpPersonDriving" => |v| v.state.security.person_driving;
    "AutomaticCabActivation" => |v| v.state.cab.automatic_activation;
    "CabActive" => |v| v.state.cab.active;
    "cabMaster" => |v| v.state.cab.master;
    "cabOccupied" => |v| v.state.cab.occupied;
    "collisionDerail" => |v| v.state.derailment.collision as u8;
    "CommandIn.Value1" => |v| v.state.pending_command.value1;
    "CommandIn.Value2" => |v| v.state.pending_command.value2;
    "crushreportsValue" => |v| v.state.derailment.crush_reports;
    "departureSignalOn" => |v| v.state.cab.departure_signal;
    "derailAcceleration" => |v| v.state.derailment.acceleration;
    "derailCause" => |v| v.state.derailment.cause as u8;
    "derailedBy" => |v| v.state.derailment.reason as u8;
    "derailmentDistance" => |v| v.state.derailment.distance;
    "derailmentreportsValue" => |v| v.state.derailment.reports;
    "derailOutcome" => |v| v.state.derailment.outcome as u8;
    "derailSide" => |v| v.state.derailment.side;
    "derailVelocity" => |v| v.state.derailment.speed;
    "Doors.is_locked" => |v| v.state.doors.locked;
    "Doors.lock_enabled" => |v| v.state.doors.lock_enabled;
    "Doors.step_enabled" => |v| v.state.doors.step_enabled;
    "EmergencyBrakeWarningSignal" => |v| v.state.cab.emergency_horns.0;
    "InactiveCabFlag" => |v| v.state.cab.inactive_actions.0;
    "mirrorForbidden" => |v| v.state.cab.mirrors_forbidden;
    "Odometer.km" => |v| v.state.cab.odometer.km;
    "Odometer.start" => |v| v.state.cab.odometer.start;
    "pulleeMode" => |v| v.state.cab.pullee_mode;
    "radio" => |v| v.state.cab.radio;
    "radioFuse" => |v| v.state.cab.radio_fuse;
    "radioStopFlag" => |v| v.state.security.protection.radio_stop_state().is_braking();
    "SecuritySystem.alert_timer" => |v| v.state.security.protection.security.snapshot()[1];
    "SecuritySystem.cabactive" => |v|
        v.state.security.protection.security.snapshot().last().copied().unwrap_or_default();
    "SecuritySystem.cabsignal_active" => |v| v.state.security.protection.security.snapshot()[4];
    "SecuritySystem.cabsignal_lock" => |v| v.state.security.protection.security.snapshot()[7];
    "SecuritySystem.enabled" => |v| v.state.security.protection.security.snapshot()[6];
    "SecuritySystem.neutral" => |v| standing(v, 11);
    "SecuritySystem.power" => |v| v.state.security.protection.security.snapshot()[9];
    "SecuritySystem.press_timer" => |v| v.state.security.protection.security.snapshot()[2];
    "SecuritySystem.pressed" => |v| v.state.security.protection.security.snapshot()[5];
    "SecuritySystem.stand_timer" => |v| standing(v, 10);
    "SecuritySystem.velocity" => |v| v.state.security.protection.security.snapshot()[3];
    "SecuritySystem.vigilance_suspended" => |v| v.state.security.protection.security.snapshot()[8];
    "SecuritySystem.vigilance_timer" => |v| v.state.security.protection.security.snapshot()[0];
    "signalling" => |v| v.state.cab.brake_signalling;
    "warningSignal" => |v| v.state.cab.horns.0;
};

/// Of both sides.
pub const SIDES: &[Column] = places! { [Side::Right, Side::Left]
    "Doors.instances." ".auto_timer" => |v, side| v.state.doors.sides[side].auto_timer;
    "Doors.instances." ".close_delay" => |v, side| v.state.doors.sides[side].close_delay;
    "Doors.instances." ".fold.begun" => |v, side| v.state.doors.sides[side].fold.begun;
    "Doors.instances." ".fold.hold_done" => |v, side| v.state.doors.sides[side].fold.hold_done;
    "Doors.instances." ".fold.hold_left" => |v, side| v.state.doors.sides[side].fold.hold_left;
    "Doors.instances." ".fold.opening" => |v, side| v.state.doors.sides[side].fold.opening;
    "Doors.instances." ".is_closed" => |v, side| v.state.doors.sides[side].closed;
    "Doors.instances." ".is_closing" => |v, side| v.state.doors.sides[side].closing;
    "Doors.instances." ".is_door_closed" => |v, side| v.state.doors.sides[side].door_closed;
    "Doors.instances." ".is_open" => |v, side| v.state.doors.sides[side].open;
    "Doors.instances." ".is_opening" => |v, side| v.state.doors.sides[side].opening;
    "Doors.instances." ".local_close" => |v, side| v.state.doors.sides[side].local_close;
    "Doors.instances." ".local_open" => |v, side| v.state.doors.sides[side].local_open;
    "Doors.instances." ".open_delay" => |v, side| v.state.doors.sides[side].open_delay;
    "Doors.instances." ".open_permit" => |v, side| v.state.doors.sides[side].open_permit;
    "Doors.instances." ".position" => |v, side| v.state.doors.sides[side].position;
    "Doors.instances." ".remote_close" => |v, side| v.state.doors.sides[side].remote_close;
    "Doors.instances." ".remote_open" => |v, side| v.state.doors.sides[side].remote_open;
    "Doors.instances." ".step_folding" => |v, side| v.state.doors.sides[side].step_folding;
    "Doors.instances." ".step_position" => |v, side| v.state.doors.sides[side].step_position;
    "Doors.instances." ".step_unfolding" => |v, side| v.state.doors.sides[side].step_unfolding;
};
