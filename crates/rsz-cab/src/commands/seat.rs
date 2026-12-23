// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/cabcommands.cpp
//! The reverser, the vigilance device, the battery, the switch of the cab, and the way to another one.

use rsz_core::End;
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::cab::driving::direction_change_allowed;
use rsz_physics::types::{CabActions, Scope};
use rsz_protection::etcs::DriverRequest;
use rsz_vehicle_def::cab::{CabSound, Control};
use rsz_vehicle_def::fiz::Couplings;

use crate::cab::{CabInput, CabRequest};
use crate::sound::plain;
use crate::sound::{SoundCue, SoundSource};
use crate::units;
use crate::work::{Work, on};

/// How far the vehicle is moved for a test \[m\].
const MOVE: f64 = 100.0;
/// How much quicker it gets \[m/s\], 10 km/h.
const BOOST: f64 = 2.78;

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    let phase = input.phase;
    match input.command {
        C::ReverserIncrease | C::ReverserDecrease => {
            if input.is_press() && can_reverse(work) {
                step_reverser(work, input.command == C::ReverserIncrease);
            }
        }
        C::ReverserForwardHigh => {
            if input.is_press() && can_reverse(work) {
                // it may stand on the high starting already
                step_reverser(work, false);
                if work.occupied().controllers.direction < 1 {
                    turn_reverser(work, 1);
                }
                step_reverser(work, true);
            }
        }
        C::ReverserForward => reverser_button(work, phase, Control::DirForwardButton, 1),
        C::ReverserNeutral => reverser_button(work, phase, Control::DirNeutralButton, 0),
        C::ReverserBackward => reverser_button(work, phase, Control::DirBackwardButton, -1),
        C::AlerterAcknowledge => match phase {
            Phase::Press => {
                work.switch(Control::SecurityResetButton, 1.0);
                work.tell_occupied(V::SecurityAcknowledgePress);
            }
            Phase::Release => {
                work.set(Control::SecurityResetButton, 0.0);
                work.tell_occupied(V::SecurityAcknowledgeRelease);
            }
            Phase::Repeat => {}
        },
        C::CabSignalAcknowledge => match phase {
            Phase::Press => {
                if work
                    .occupied()
                    .security
                    .protection
                    .security
                    .config()
                    .separate_acknowledge
                {
                    work.tell_occupied(V::CabSignalReset);
                    work.switch(Control::ShpResetButton, 1.0);
                }
            }
            Phase::Release => work.set(Control::ShpResetButton, 0.0),
            Phase::Repeat => {}
        },
        C::EtcsDmi => {
            if input.is_press() {
                let [request, value] = input.value.map(|value| value as i32);
                if let Some(request) = DriverRequest::from_command(request, value) {
                    work.tell_occupied(V::AtpDmi(request));
                }
                if let Some(sound) = work.cab.kit.sounds.get(&CabSound::EtcsClick) {
                    let cue = SoundCue {
                        source: SoundSource::Cab(CabSound::EtcsClick),
                        is_exclusive: true,
                        gain: plain(sound).gain,
                    };
                    work.cab.noise.cue(cue);
                }
            }
        }
        C::BatteryToggle => match phase {
            // the press switched the battery over already, so its state doesn't tell which of the buttons is held down
            Phase::Release => {
                battery(work, phase, true);
                battery(work, phase, false);
            }
            Phase::Repeat if !work.cab.helpers.battery.allows_toggle => {}
            _ => {
                let turn_on = !work.occupied().electrics.low_voltage.power_24v;
                battery(work, phase, turn_on);
            }
        },
        C::BatteryEnable => battery(work, phase, true),
        C::BatteryDisable => battery(work, phase, false),
        C::CabActivationToggle => {
            if phase != Phase::Repeat {
                let turn_on = work.occupied().cab.active == 0;
                activation(work, phase, turn_on);
            }
        }
        C::CabActivationEnable => activation(work, phase, true),
        C::CabActivationDisable => activation(work, phase, false),
        C::CabChangeForward => {
            if input.is_press() {
                go(work, 1);
            }
        }
        C::CabChangeBackward => {
            if input.is_press() {
                go(work, -1);
            }
        }
        C::VehicleMoveForwards | C::VehicleMoveBackwards => {
            if phase != Phase::Release && work.cab.settings.debug {
                let distance = if input.command == C::VehicleMoveForwards {
                    MOVE
                } else {
                    -MOVE
                };
                let vehicle = work.cab.vehicle;
                work.request(CabRequest::MoveAlong(vehicle, distance));
            }
        }
        C::VehicleBoost if phase != Phase::Release && work.cab.settings.debug => {
            boost(
                work,
                if input.value[0] == 0.0 {
                    BOOST
                } else {
                    input.value[0]
                },
            );
        }
        _ => {}
    }
}

/// The master controller is low enough. In a multiple unit its position is only right in the motor car, so that one is asked.
fn can_reverse(work: &Work) -> bool {
    direction_change_allowed(work.controlled_kind(), work.controlled())
}

fn told_direction(work: &mut Work) {
    let vehicle = work.cab.vehicle;
    work.request(CabRequest::DirectionChanged(vehicle));
}

fn step_reverser(work: &mut Work, forward: bool) {
    let command = if forward {
        V::DirectionForward
    } else {
        V::DirectionBackward
    };
    if work.tell_occupied(command) && work.occupied().controllers.direction != 0 {
        told_direction(work);
    }
}

/// Turns the reverser to a direction, step by step.
fn turn_reverser(work: &mut Work, direction: i32) {
    for _ in 0..2 {
        let now = work.occupied().controllers.direction;
        let command = match direction.cmp(&now) {
            std::cmp::Ordering::Greater => V::DirectionForward,
            std::cmp::Ordering::Less => V::DirectionBackward,
            std::cmp::Ordering::Equal => break,
        };
        if !work.tell_occupied(command) {
            break;
        }
    }
    if direction != 0 && work.occupied().controllers.direction == direction {
        told_direction(work);
    }
}

fn reverser_button(work: &mut Work, phase: Phase, button: Control, direction: i32) {
    match phase {
        Phase::Press if can_reverse(work) => {
            work.switch(button, 1.0);
            // the buttons of a direction work only out of neutral
            if direction == 0 || work.occupied().controllers.direction == 0 {
                turn_reverser(work, direction);
            }
        }
        Phase::Release => work.switch(button, 0.0),
        _ => {}
    }
}

/// The lamps go by the battery and the cab, so they are set again right after those.
pub(super) fn refresh_lamps(work: &mut Work) {
    if work.occupied_kind().fiz.lights.preset_positions > 0 {
        let vehicle = work.cab.vehicle;
        work.request(CabRequest::SetLamps(vehicle));
    }
}

fn switch_battery(work: &mut Work, turn_on: bool) {
    work.tell_occupied(V::BatterySwitch {
        on: turn_on,
        scope: Scope::Consist,
    });
    refresh_lamps(work);
}

fn battery(work: &mut Work, phase: Phase, turn_on: bool) {
    let starts = &work.occupied_kind().fiz.control.starts;
    let (impulse, is_held, hold_time) = (
        starts.battery_button_impulse,
        starts.battery_button_held,
        starts.battery_button_hold_time,
    );
    let button = if turn_on {
        Control::BatteryOnSwitch
    } else {
        Control::BatteryOffSwitch
    };
    if !impulse {
        match phase {
            Phase::Press => {
                work.switch(Control::BatterySwitch, on(turn_on));
                work.switch(button, 1.0);
                if turn_on {
                    work.cab.helpers.battery.allows_toggle = false;
                }
                switch_battery(work, turn_on);
            }
            Phase::Release => {
                if work.is_plain_push(Control::BatterySwitch) {
                    // back to its middle
                    work.set(Control::BatterySwitch, 0.5);
                }
                work.switch(button, 0.0);
                if turn_on {
                    work.cab.helpers.battery.allows_toggle = true;
                }
            }
            Phase::Repeat => {}
        }
        return;
    }
    match phase {
        Phase::Press => {
            work.switch(Control::BatterySwitch, 1.0);
            work.switch(button, 1.0);
            if is_held {
                work.cab.helpers.battery.timer = hold_time;
            } else {
                work.cab.helpers.battery.allows_toggle = false;
                switch_battery(work, turn_on);
            }
        }
        Phase::Release => {
            work.switch(Control::BatterySwitch, 0.0);
            work.switch(button, 0.0);
            let state = &mut work.cab.helpers.battery;
            if turn_on {
                state.timer = -1.0;
            }
            state.allows_toggle = true;
            state.fired = false;
        }
        Phase::Repeat => {
            let state = work.cab.helpers.battery;
            let is_other = work.occupied().electrics.low_voltage.battery_on != turn_on;
            if is_held && state.timer <= 0.0 && is_other && !state.fired {
                switch_battery(work, turn_on);
                work.cab.helpers.battery.fired = true;
                work.cab.helpers.battery.allows_toggle = false;
            }
        }
    }
}

fn activation(work: &mut Work, phase: Phase, turn_on: bool) {
    let springs = work.is_plain_push(Control::CabActivationSwitch);
    match phase {
        Phase::Press => {
            if springs {
                work.switch(Control::CabActivationSwitch, on(turn_on));
            }
            if turn_on {
                work.tell_occupied(V::CabActivisation { enforce: false });
                refresh_lamps(work);
            } else {
                work.tell_occupied(V::CabDeactivisation { enforce: false });
                if work.occupied().cab.inactive_actions.has(CabActions::RED_LAMPS) {
                    refresh_lamps(work);
                }
            }
        }
        Phase::Release if springs => work.set(Control::CabActivationSwitch, 0.5),
        _ => {}
    }
}

/// The person goes to the next cab of the vehicle, or on to the next vehicle through the gangway.
fn go(work: &mut Work, direction: i32) {
    if !work.change_cab(direction) {
        let end = if direction > 0 { End::Front } else { End::Rear };
        let coupler = &work.occupied().couplers[end];
        let next = coupler
            .coupled
            .filter(|_| coupler.couplings.has(Couplings::GANGWAY));
        if let Some(next) = next {
            // to the cab at the end he comes in by
            let cab = if next.end == End::Rear { -1 } else { 1 };
            work.request(CabRequest::MoveTo(next.vehicle, cab));
        }
    }
    if work.is_present(Control::DoorPermitPresetSwitch) {
        // the permits of the train go by the switch of the active cab
        work.tell_occupied(V::ChangeDoorPermitPreset {
            change: 0,
            scope: Scope::Consist,
        });
    }
    refresh_lamps(work);
}

/// The whole train gets quicker, in the way the driven vehicle faces.
fn boost(work: &mut Work, speed: f64) {
    for member in units::train(work.fleet, work.cab.vehicle, End::Front, Couplings::COUPLER) {
        let now = work.vehicle(member.vehicle).state.body.velocity;
        let velocity = now + if member.same_way { speed } else { -speed };
        work.tell(member.vehicle, V::SetVelocity { velocity });
    }
}
