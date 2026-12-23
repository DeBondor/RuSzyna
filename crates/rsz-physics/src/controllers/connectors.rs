// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (MotorConnectorsCheck, LineContactorsInterlockReleased), physics/components/maincircuit.h (ProtectionRelays::UpdatePressureSwitch)
//! What lets the line contactors of the traction motors close.

use rsz_core::End;
use rsz_vehicle_def::fiz::{LineContactorsInterlock, PressureSwitch, Start};

use crate::fleet::{Own, Turn};
use crate::traction::state::ProtectionRelays;
use crate::traction;

/// The pressure in the brake cylinders over which the pressure switch cuts the traction off \[bar\].
const CYLINDER_LIMIT: f64 = 2.0;

/// Whether the line contactors may be closed (`MotorConnectorsCheck`): the brakes are off, the line breaker is closed, no relay
/// tripped, the reverser is set and the interlock of the definition is released.
pub fn motor_connectors_check(turn: &mut Turn<'_, '_>) -> bool {
    let Own { definition, state, .. } = turn.own();
    let switch = &definition.fiz.engine.pressure_switch;
    let relays = &mut state.traction.main.relays;
    update_pressure_switch(
        relays,
        switch,
        state.air.brakes.cylinder_pressure,
        state.air.brake_pipe.pressure,
    );
    if relays.pressure_switch && !switch.excitation_only {
        return false;
    }
    // A line breaker which closes before the pantographs go up holds without voltage. There the undervoltage relay, which
    // elsewhere opens the breaker, opens the contactors.
    let undervoltage =
        definition.fiz.control.starts.pantographs_require_line_breaker && !relays.undervoltage_holds;
    let main = &state.traction.main;
    let off = !main.line_breaker.closed
        || undervoltage
        || state.traction.fuse_blown
        || main.contactors.forced_open
        || state.controllers.direction == 0;
    !off && interlock_released(turn)
}

/// The pressure switch in the step (`UpdatePressureSwitch`). The trip by the brake pipe holds up to the higher of its two
/// pressures, the one by the cylinders ends with their pressure.
fn update_pressure_switch(
    relays: &mut ProtectionRelays,
    switch: &PressureSwitch,
    cylinder_pressure: f64,
    pipe_pressure: f64,
) {
    let pipe_low = pipe_pressure < switch.pipe_off;
    let held = switch.pipe_on > switch.pipe_off && relays.pipe_tripped && pipe_pressure < switch.pipe_on;
    relays.pipe_tripped = switch.present && (pipe_low || held);
    relays.pressure_switch = switch.present
        && ((switch.watches_cylinders && cylinder_pressure > CYLINDER_LIMIT) || relays.pipe_tripped);
}

/// `LineContactorsInterlockReleased`
fn interlock_released(turn: &mut Turn<'_, '_>) -> bool {
    match turn.definition().fiz.control.starts.line_contactors_interlock {
        LineContactorsInterlock::None => true,
        // the converter of this very vehicle, not the 110 V of the train: a part of it with its fans off doesn't start
        LineContactorsInterlock::Converter => turn.state().electrics.converter.running,
        LineContactorsInterlock::MotorBlowers => {
            End::BOTH.into_iter().all(|end| blower_lets_close(turn, end))
        }
    }
}

fn blower_lets_close(turn: &mut Turn<'_, '_>, end: End) -> bool {
    let fiz = &turn.definition().fiz;
    if fiz.engine.motor_blowers.min_start_velocity < 0.0 {
        return turn.state().traction.blowers[end].active;
    }
    let by_hand = fiz.control.starts.motor_blowers == Start::Manual;
    // A blower which starts by the speed and the current of the motors can't run before the contactors close, nor after a stop
    // longer than it runs on for. It is enough that it is switched on and has its power.
    if !traction::motor_blower_power_available(turn, end) {
        return false;
    }
    let blower = &turn.state().traction.blowers[end];
    !blower.disabled && (!by_hand || blower.enabled)
}
