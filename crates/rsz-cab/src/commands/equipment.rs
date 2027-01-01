// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/equipmentcommands.cpp, vehicle/cab/cabcommands.cpp (the wipers)
//! The heating, the spring brake, the speed control, the inverters, the wipers and the universal controls.

use rsz_core::VehicleId;
use rsz_input::{Command as C, Phase, toggled};
use rsz_physics::VehicleCommand as V;
use rsz_physics::cab::wipers::has_own_switch;
use rsz_physics::types::Scope;
use rsz_vehicle_def::cab::{Control, ControlType};
use rsz_vehicle_def::fiz::Couplings;

use super::number;
use crate::cab::CabInput;
use crate::units::{self, cab_end};
use crate::work::{Work, on};

/// How many inverters have switches.
pub(crate) const INVERTER_SWITCHES: u8 = 12;
/// The knob of the reducer of a wiper goes from closed to fully open in this time \[s\] (`turnWiperReducers`).
const REDUCER_TURN: f64 = 3.0;

pub(super) fn handle(work: &mut Work, input: &CabInput, dt: f64) {
    let phase = input.phase;
    let command = input.command;
    match command {
        C::HeatingToggle | C::HeatingEnable | C::HeatingDisable => heating(work, phase, command),
        C::SpringBrakeToggle | C::SpringBrakeEnable | C::SpringBrakeDisable => {
            spring_brake(work, phase, command)
        }
        C::SpringBrakeShutoffToggle | C::SpringBrakeShutoffEnable | C::SpringBrakeShutoffDisable => {
            if input.is_press() {
                let shut = match command {
                    C::SpringBrakeShutoffEnable => true,
                    C::SpringBrakeShutoffDisable => false,
                    _ => work.occupied().air.brakes.spring.connected,
                };
                work.tell_occupied(V::SpringBrakeShutOff { on: shut });
            }
        }
        C::SpringBrakeRelease => {
            if let Some(vehicle) = input.nearest(work).filter(|_| input.is_press()) {
                work.tell(vehicle, V::SpringBrakeRelease);
            }
        }
        C::SpeedControlIncrease => button(work, phase, Control::SpeedIncButton, V::SpeedCtrlInc),
        C::SpeedControlDecrease => button(work, phase, Control::SpeedDecButton, V::SpeedCtrlDec),
        C::SpeedControlPowerIncrease => button(
            work,
            phase,
            Control::SpeedCtrlPowerIncButton,
            V::SpeedCtrlPowerInc,
        ),
        C::SpeedControlPowerDecrease => button(
            work,
            phase,
            Control::SpeedCtrlPowerDecButton,
            V::SpeedCtrlPowerDec,
        ),
        C::WiperSwitchIncrease | C::WiperSwitchDecrease => {
            if input.is_press() {
                step_wipers(work, None, if command == C::WiperSwitchIncrease { 1 } else { -1 });
            }
        }
        _ => handle_numbered(work, input, dt),
    }
}

fn is_among(command: C, first: C, last: C) -> bool {
    (first.id()..=last.id()).contains(&command.id())
}

/// The families of commands with numbers.
fn handle_numbered(work: &mut Work, input: &CabInput, dt: f64) {
    let (command, phase) = (input.command, input.phase);
    if is_among(command, C::GenericToggle0, C::GenericToggle29) {
        universal(work, phase, number(command, C::GenericToggle0) as u8);
    } else if is_among(command, C::GenericSet0, C::GenericSet29) {
        let control = Control::Universal(number(command, C::GenericSet0) as u8);
        // one which springs back has no place to be left in
        if phase != Phase::Release && !work.is_push(control) {
            work.set(control, input.value[0].clamp(0.0, 1.0) as f32);
        }
    } else if is_among(command, C::SpeedControlButton0, C::SpeedControlButton9) {
        let at = number(command, C::SpeedControlButton0) as u8;
        button(
            work,
            phase,
            Control::SpeedButton(at),
            V::SpeedCtrlButton { button: at },
        );
    } else if is_among(command, C::InverterEnable1, C::InverterEnable12) {
        inverter(work, phase, number(command, C::InverterEnable1) as u8, true);
    } else if is_among(command, C::InverterDisable1, C::InverterDisable12) {
        inverter(work, phase, number(command, C::InverterDisable1) as u8, false);
    } else if is_among(command, C::InverterToggle1, C::InverterToggle12) {
        if phase == Phase::Press {
            toggle_inverter(work, number(command, C::InverterToggle1) as u8);
        }
    } else if is_among(command, C::Wiper1SwitchIncrease, C::Wiper4SwitchIncrease) {
        if phase == Phase::Press {
            step_wipers(work, Some(number(command, C::Wiper1SwitchIncrease) as u8), 1);
        }
    } else if is_among(command, C::Wiper1SwitchDecrease, C::Wiper4SwitchDecrease) {
        if phase == Phase::Press {
            step_wipers(work, Some(number(command, C::Wiper1SwitchDecrease) as u8), -1);
        }
    } else if is_among(command, C::Wiper1CutoffToggle, C::Wiper4CutoffToggle) {
        if phase == Phase::Press {
            let wiper = number(command, C::Wiper1CutoffToggle) as u8;
            work.tell_occupied(V::ToggleWiperCutOff { wiper });
            let state = work
                .occupied()
                .cab
                .wipers
                .cut_off
                .get(usize::from(wiper))
                .copied();
            work.switch(Control::WiperCutOffSwitch(wiper), on(state.unwrap_or(false)));
        }
    } else if is_among(command, C::Wiper1Handle, C::Wiper4Handle) && phase != Phase::Repeat {
        let wiper = number(command, C::Wiper1Handle) as u8;
        work.tell_occupied(V::HoldWiperHandle {
            wiper,
            held: phase == Phase::Press,
        });
    } else if is_among(command, C::Wiper1HandleSet, C::Wiper4HandleSet) {
        // the wiper stays where its handle is let go
        work.tell_occupied(V::DragWiperHandle {
            wiper: number(command, C::Wiper1HandleSet) as u8,
            position: (phase != Phase::Release).then_some(input.value[0]),
        });
    } else if is_among(command, C::Wiper1ReducerIncrease, C::Wiper4ReducerIncrease) {
        turn_reducer(work, phase, number(command, C::Wiper1ReducerIncrease) as u8, dt);
    } else if is_among(command, C::Wiper1ReducerDecrease, C::Wiper4ReducerDecrease) {
        turn_reducer(work, phase, number(command, C::Wiper1ReducerDecrease) as u8, -dt);
    } else if is_among(command, C::Wiper1ReducerSet, C::Wiper4ReducerSet) && phase != Phase::Release {
        work.tell_occupied(V::SetWiperReducer {
            wiper: number(command, C::Wiper1ReducerSet) as u8,
            setting: input.value[0],
        });
    }
}

/// The knob of the reducer of a wiper, held for a time \[s\], below 0 to close it.
fn turn_reducer(work: &mut Work, phase: Phase, wiper: u8, time: f64) {
    let reducers = &work.occupied().cab.wipers.reducers;
    if phase == Phase::Repeat
        && let Some(setting) = reducers.get(usize::from(wiper)).copied()
    {
        work.tell_occupied(V::SetWiperReducer {
            wiper,
            setting: setting + time / REDUCER_TURN,
        });
    }
}

/// A button which does something as it is pressed.
fn button(work: &mut Work, phase: Phase, control: Control, command: V) {
    match phase {
        Phase::Press => {
            work.tell_occupied(command);
            work.switch(control, 1.0);
        }
        Phase::Release => work.switch(control, 0.0),
        Phase::Repeat => {}
    }
}

fn heating(work: &mut Work, phase: Phase, command: C) {
    let is_toggle_key = command == C::HeatingToggle;
    if is_toggle_key && !work.is_present(Control::TrainHeatingSwitch) {
        return;
    }
    let impulse = work.occupied_kind().fiz.heating.switch_impulse;
    let is_push = work.is_plain_push(Control::TrainHeatingSwitch);
    match phase {
        Phase::Press => {
            let turn_on = match command {
                C::HeatingEnable => true,
                C::HeatingDisable => false,
                _ => !work.controlled().electrics.heating.allowed,
            };
            work.tell_occupied(V::HeatingSwitch {
                on: turn_on,
                scope: Scope::Consist,
            });
            // a switch which springs back is pushed the other way, down
            let position = match (turn_on, impulse, is_push) {
                (true, ..) => 1.0,
                (false, true, _) => -1.0,
                (false, false, true) => 1.0,
                (false, false, false) => 0.0,
            };
            work.switch(Control::TrainHeatingSwitch, position);
        }
        Phase::Release if impulse || (is_push && is_toggle_key) => {
            work.switch(Control::TrainHeatingSwitch, 0.0);
        }
        _ => {}
    }
}

fn spring_brake(work: &mut Work, phase: Phase, command: C) {
    let (apply, release) = (Control::SpringBrakeOnButton, Control::SpringBrakeOffButton);
    match phase {
        Phase::Press => {
            let brake = match command {
                C::SpringBrakeEnable => true,
                C::SpringBrakeDisable => false,
                _ => !work.occupied().air.brakes.spring.activate,
            };
            work.tell_occupied(V::SpringBrakeActivate { on: brake });
            let (pressed, other) = if brake { (apply, release) } else { (release, apply) };
            work.switch(pressed, 1.0);
            work.switch(other, 0.0);
        }
        Phase::Release => {
            if command != C::SpringBrakeEnable {
                work.switch(release, 0.0);
            }
            if command != C::SpringBrakeDisable {
                work.switch(apply, 0.0);
            }
        }
        Phase::Repeat => {}
    }
}

/// A control which only the cab itself knows, a window or a blind.
fn universal(work: &mut Work, phase: Phase, index: u8) {
    let control = Control::Universal(index);
    let springs = work
        .gauge(control)
        .is_some_and(|gauge| gauge.kind() == ControlType::Push);
    match phase {
        Phase::Press if springs => work.set(control, 1.0),
        // one dragged in between goes to the end farther from it
        Phase::Press => {
            let end = toggled(f64::from(work.target(control)));
            work.set(control, end as f32);
        }
        Phase::Release if springs => work.set(control, 0.0),
        _ => {}
    }
}

/// The inverters of the train in the order of their switches, from the end of the cab on: the vehicle and the number there.
pub(crate) fn inverters(work: &Work) -> Vec<(VehicleId, u8)> {
    let first = cab_end(work.occupied().cab.occupied);
    let couplings = work.occupied_kind().fiz.induction.inverter.control_couplings;
    let train = units::train(
        work.fleet,
        work.cab.vehicle,
        first,
        Couplings::from_number(couplings),
    );
    let mut found = Vec::new();
    for member in train {
        let drive = &work.vehicle(member.vehicle).state.traction.induction;
        let count = drive.as_ref().map_or(0, |drive| drive.inverters.len());
        let powered = work
            .vehicle(member.vehicle)
            .definition()
            .fiz
            .induction
            .traction
            .max_power
            > 1.0;
        if powered {
            found.extend((0..count.min(usize::from(u8::MAX))).map(|index| (member.vehicle, index as u8)));
        }
        if found.len() >= usize::from(INVERTER_SWITCHES) {
            break;
        }
    }
    found.truncate(usize::from(INVERTER_SWITCHES));
    found
}

fn inverter(work: &mut Work, phase: Phase, at: u8, turn_on: bool) {
    let control = match turn_on {
        true => Control::InverterEnableButton(at),
        false => Control::InverterDisableButton(at),
    };
    match phase {
        Phase::Press => {
            if let Some((vehicle, index)) = inverters(work).get(usize::from(at)).copied() {
                work.tell(vehicle, V::SwitchInverter { index, on: turn_on });
            }
            work.switch(control, 1.0);
        }
        Phase::Release => work.switch(control, 0.0),
        Phase::Repeat => {}
    }
}

/// Whether an inverter is switched on.
pub(crate) fn is_inverter_on(work: &Work, vehicle: VehicleId, index: u8) -> bool {
    let drive = &work.vehicle(vehicle).state.traction.induction;
    drive
        .as_ref()
        .and_then(|drive| drive.inverters.get(usize::from(index)))
        .is_some_and(|inverter| inverter.switched_on)
}

fn toggle_inverter(work: &mut Work, at: u8) {
    let Some((vehicle, index)) = inverters(work).get(usize::from(at)).copied() else {
        return;
    };
    let turn_on = !is_inverter_on(work, vehicle, index);
    work.tell(vehicle, V::SwitchInverter { index, on: turn_on });
    let state = on(is_inverter_on(work, vehicle, index));
    work.switch(Control::InverterToggleButton(at), state);
}

/// Steps the switch of a wiper, or the one they all share.
fn step_wipers(work: &mut Work, wiper: Option<u8>, step: i32) {
    work.tell_occupied(V::StepWiperSelector { wiper, step });
    let config = &work.occupied_kind().fiz.wipers;
    let own = wiper.filter(|wiper| has_own_switch(config, usize::from(*wiper)));
    let wipers = &work.occupied().cab.wipers;
    match own {
        Some(wiper) => {
            let position = wipers.selectors.get(usize::from(wiper)).copied().unwrap_or(0);
            work.switch(Control::WiperSwitch(wiper), position as f32);
        }
        None => {
            let position = wipers.selector;
            work.switch(Control::WipersSwitch, position as f32);
        }
    }
}
