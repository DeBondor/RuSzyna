// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/securitysystem.cpp, vehicle/cab/cabcommands.cpp (alerteracknowledge, cabsignalacknowledge)
//! What the devices of the protection read of the vehicle, what they make it do, and the buttons of the cab.

use rsz_core::End;
use rsz_protection::etcs::{DriverRequest, EtcsMessage};
use rsz_protection::{ProtectionInputs, Telegram, TrainProtection};
use rsz_vehicle_def::fiz::TrainKind;

use crate::commands::CommandResult;
use crate::commands::run::done;
use crate::electrics;
use crate::fleet::Turn;
use crate::types::Scope;

/// The speed under which the radio-stop lets its brake go \[m/s\].
const STANDSTILL: f64 = 0.1;

/// The devices in a frame, and what they order. Called once a frame, at the end of the full step, with the time of the whole
/// frame.
pub fn security_system_check(turn: &mut Turn<'_, '_>, frame: f64) {
    let own = turn.own();
    let state = own.state;
    let voltage = &state.electrics.low_voltage;
    let inputs = ProtectionInputs {
        speed: state.body.speed,
        travel_speed: state.body.velocity,
        powered: voltage.power_24v || voltage.power_110v,
        cab: match state.cab.active {
            1 => Some(End::Front),
            -1 => Some(End::Rear),
            _ => None,
        },
        shunt_mode: state.controllers.shunt_mode,
        neutral: state.controllers.direction == 0,
        brake_pipe: state.air.brake_pipe.pressure,
        person_driving: state.security.person_driving,
        // without the battery the equipment is off, and forgets the call to stop
        radio_on: voltage.battery_on && state.cab.radio && state.cab.radio_fuse,
        debug: own.settings.debug,
    };
    let security = &mut state.security;
    security.outputs = security.protection.update(&inputs, frame);
    // the track conditions the train interface sees to: the pantographs lowered over a powerless section and raised again. A
    // neutral section is the driver's: the screen tells it, the driver opens the main circuit breaker
    let lowered = security.protection.atp.demand().lower_pantographs;
    if lowered != security.pantographs_lowered {
        security.pantographs_lowered = lowered;
        done(electrics::drop_all_pantographs(turn, lowered, Scope::Consist));
    }
}

/// [`crate::VehicleCommand::RadiostopSwitch`]: the emergency brake the radio puts on, or an event of a scenery whatever the
/// vehicle has. It goes off only standing.
pub fn radiostop_switch(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let own = turn.own();
    let mut config = own.definition.protection;
    let protection = &mut own.state.security.protection;
    let braking = protection.radio_stop_state().is_braking();
    let changes = if on {
        !braking
    } else {
        own.state.body.velocity.abs() < STANDSTILL
    };
    // there is no emergency brake without a train brake
    if !config.train_brake || !changes {
        return Ok(false);
    }
    if on != braking {
        // the devices take a call only over a radio which is on in a vehicle which has the radio-stop, and forget it only in
        // their step. So the switch is a new set of them, set as asked, with the other devices as they are
        config.security.radio_stop = true;
        let mut switched = TrainProtection::new(&config);
        if on {
            switched.radio_stop(true);
        }
        std::mem::swap(&mut switched.security, &mut protection.security);
        std::mem::swap(&mut switched.atp, &mut protection.atp);
        *protection = switched;
    }
    Ok(true)
}

/// [`crate::VehicleCommand::SecuritySystemReset`]: all of it answered at once, as the driver of the program does.
pub fn security_system_reset(turn: &mut Turn<'_, '_>) -> CommandResult {
    turn.state_mut().security.protection.security.reset();
    Ok(true)
}

/// [`crate::VehicleCommand::SecurityAcknowledgePress`] and [`crate::VehicleCommand::SecurityAcknowledgeRelease`]. The button works
/// with the reverser set, on an electric multiple unit always; it can be let go any time, as the reverser could have been moved
/// to neutral with the button held down.
pub fn acknowledge(turn: &mut Turn<'_, '_>, pressed: bool) -> CommandResult {
    let own = turn.own();
    let protection = &mut own.state.security.protection;
    if pressed {
        let neutral = own.state.controllers.direction == 0;
        let unit = own.definition.train_kind() == TrainKind::Emu;
        protection.press_acknowledge(neutral, unit);
        return Ok(unit || !neutral);
    }
    protection.release_acknowledge();
    Ok(true)
}

/// [`crate::VehicleCommand::CabSignalReset`]: the button only a vehicle with a separate one has.
pub fn cab_signal_reset(turn: &mut Turn<'_, '_>) -> CommandResult {
    let protection = &mut turn.state_mut().security.protection;
    protection.press_cab_signal();
    Ok(protection.security.config().separate_acknowledge)
}

/// [`crate::VehicleCommand::ShpEvent`].
pub fn shp_event(turn: &mut Turn<'_, '_>) -> CommandResult {
    turn.state_mut().security.protection.shp_event();
    Ok(true)
}

/// [`crate::VehicleCommand::SetCabSignalLock`]: a person can't answer the cab signal while the magnet is over the resonator.
pub fn set_cab_signal_lock(turn: &mut Turn<'_, '_>, on: bool) -> CommandResult {
    let security = &mut turn.state_mut().security;
    security.protection.security.set_cab_signal_lock(on);
    Ok(std::mem::replace(&mut security.cab_signal_locked, on) != on)
}

/// [`crate::VehicleCommand::AtpRead`]. Returns whether a device of the vehicle acts on the point.
pub fn atp_read(turn: &mut Turn<'_, '_>, telegram: &Telegram) -> CommandResult {
    Ok(turn.state_mut().security.protection.read(telegram))
}

/// [`crate::VehicleCommand::AtpRadio`]. Returns whether the ETCS takes the message.
pub fn atp_radio(turn: &mut Turn<'_, '_>, message: &EtcsMessage) -> CommandResult {
    Ok(turn.state_mut().security.protection.atp.etcs_radio(message))
}

/// [`crate::VehicleCommand::AtpDmi`]. Returns whether the vehicle has an ETCS to ask.
pub fn atp_dmi(turn: &mut Turn<'_, '_>, request: &DriverRequest) -> CommandResult {
    let atp = &mut turn.state_mut().security.protection.atp;
    atp.etcs_request(*request);
    Ok(atp.etcs().is_some())
}
