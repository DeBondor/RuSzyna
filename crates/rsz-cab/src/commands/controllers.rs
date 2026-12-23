// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/controllercommands.cpp, vehicle/cab/train.cpp (set_master_controller)
//! The controllers of the drive and of the electrodynamic brake, the automatic start, the speed control, the counter of the
//! length of the train.

use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::controllers::{positions, speed_control};
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::EngineKind;

use super::{MOST_STEPS, brakes};
use crate::cab::{CabInput, CabRequest};
use crate::work::{Work, on};

/// How long after it was let go a controller which returns by itself waits \[s\].
pub(crate) const BASE_RETURN_DELAY: f32 = 0.5;
/// As long more when a key let it go.
const KEYBOARD_RETURN_DELAY: f32 = 1.5;
/// How far a key moves the slider of the shunting mode.
const SHUNT_POWER_STEP: f64 = 0.025;

pub(super) fn handle(work: &mut Work, input: &CabInput, dt: f64) {
    let phase = input.phase;
    match input.command {
        C::AiDriverEnable | C::AiDriverDisable => {
            if input.is_press() {
                let vehicle = work.cab.vehicle;
                work.request(CabRequest::ComputerDrives(
                    vehicle,
                    input.command == C::AiDriverEnable,
                ));
            }
        }
        C::JointControllerSet => joint_set(work, phase, input.value[0]),
        C::MasterControllerIncrease => master_increase(work, phase, false, dt),
        C::MasterControllerIncreaseFast => master_increase(work, phase, true, dt),
        C::MasterControllerDecrease => master_decrease(work, phase, false, dt),
        C::MasterControllerDecreaseFast => master_decrease(work, phase, true, dt),
        C::MasterControllerSet => {
            if phase == Phase::Release {
                let_go(work, BASE_RETURN_DELAY);
            } else {
                set_master_controller(work, input.value[0]);
                work.cab.helpers.master_in_use = true;
            }
        }
        C::DynamicBrakeControllerIncrease => dynamic_brake(work, phase, 1.0, true),
        C::DynamicBrakeControllerDecrease => dynamic_brake(work, phase, 1.0, false),
        C::DynamicBrakeControllerIncreaseFast => dynamic_brake_fast(work, phase, true),
        C::DynamicBrakeControllerDecreaseFast => dynamic_brake_fast(work, phase, false),
        C::DynamicBrakeControllerSet => {
            if phase != Phase::Release && has_split_brake(work) {
                let position = snapped(work, input.value[0].clamp(0.0, 1.0));
                work.tell_controlled(V::DynamicBrakeLevelSet { position });
            }
        }
        C::SecondControllerIncrease => second_step(work, phase, true),
        C::SecondControllerDecrease => second_step(work, phase, false),
        C::SecondControllerIncreaseFast => second_fast(work, phase, true),
        C::SecondControllerDecreaseFast => second_fast(work, phase, false),
        C::SecondControllerSet => second_set(work, phase, input.value[0]),
        C::NotchingRelayToggle => {
            if input.is_press() {
                let on_now = work.occupied().controllers.auto_relay;
                work.tell_occupied(V::AutoRelaySwitch { on: !on_now });
                let state = on(work.occupied().controllers.auto_relay);
                work.switch(Control::AutoRelaySwitch, state);
            }
        }
        C::TempomatToggle => tempomat(work, phase),
        C::DistanceCounterActivate => distance_counter(work, phase),
        C::MuCurrentIndicatorOtherSourceActivate
            if work.is_present(Control::NextCurrentSwitch) && phase != Phase::Repeat =>
        {
            work.cab.helpers.shows_next_current = input.is_press();
            work.switch(Control::NextCurrentSwitch, on(input.is_press()));
        }
        _ => {}
    }
}

/// The driver let the master controller go.
fn let_go(work: &mut Work, delay: f32) {
    work.cab.helpers.master_in_use = false;
    work.cab.helpers.master_return_delay = delay;
}

/// The electrodynamic brake has a lever of its own, on the lower half of the joint controller if there is one
/// (`splitFromPneumatic`).
fn has_split_brake(work: &Work) -> bool {
    work.controlled_kind().fiz.brakes.dynamic.split_from_pneumatic
}

/// The positions of that lever.
fn brake_positions(work: &Work) -> i32 {
    work.controlled_kind().fiz.brakes.dynamic.controller_positions
}

/// The nearest of its positions.
fn snapped(work: &Work, position: f64) -> f64 {
    let steps = f64::from(brake_positions(work).max(1));
    (position * steps).round() / steps
}

/// Moves the master controller position by position (`set_master_controller`); with a joined second controller through both.
fn set_master_controller(work: &mut Work, position: f64) {
    let control = &work.controlled_kind().fiz.control;
    let (count, both) = (control.main_positions, control.coupled);
    let count = if both {
        count.saturating_add(control.second_positions)
    } else {
        count
    };
    let state = &work.controlled().controllers;
    let now = if both {
        state.main.saturating_add(state.second)
    } else {
        state.main
    };
    let change = (position as i32).min(count).saturating_sub(now);
    for _ in 0..change.saturating_abs().min(MOST_STEPS) {
        let command = if change < 0 {
            V::DecMainCtrl { speed: 1 }
        } else {
            V::IncMainCtrl { speed: 1 }
        };
        if !work.tell_controlled(command) {
            break;
        }
    }
}

/// The joint controller to a place, 0 to 1: it brakes in its lower half and drives in the upper one.
fn joint_set(work: &mut Work, phase: Phase, place: f64) {
    if phase == Phase::Release {
        let_go(work, BASE_RETURN_DELAY);
        return;
    }
    let is_split = has_split_brake(work);
    if place >= 0.5 {
        let control = &work.controlled_kind().fiz.control;
        let positions = if control.coupled {
            control.main_positions.saturating_add(control.second_positions)
        } else {
            control.main_positions
        };
        set_master_controller(work, (place * 2.0 - 1.0) * f64::from(positions));
        work.cab.helpers.master_in_use = true;
        if is_split {
            work.tell_controlled(V::DynamicBrakeLevelSet { position: 0.0 });
        } else {
            work.tell_occupied(V::SetIndependentPosition { position: 0.0 });
        }
        return;
    }
    let braking = (1.0 - place * 2.0).clamp(0.0, 1.0);
    if is_split {
        let position = snapped(work, braking);
        work.tell_controlled(V::DynamicBrakeLevelSet { position });
    } else {
        work.tell_occupied(V::SetIndependentPosition { position: braking });
    }
    if positions::power_position(work.controlled_kind(), work.controlled()) > 0 {
        let neutral = positions::no_power(work.controlled_kind());
        set_master_controller(work, f64::from(neutral));
    }
}

/// The joint controller stands in its lower half.
fn is_joint_braking(work: &Work) -> bool {
    work.is_present(Control::JointCtrl)
        && if has_split_brake(work) {
            work.controlled().air.brakes.electrodynamic.controller > 0.0
        } else {
            work.occupied().air.brakes.levers.independent > 0.0
        }
}

pub(super) fn master_increase(work: &mut Work, phase: Phase, is_fast: bool, dt: f64) {
    if phase == Phase::Release {
        let_go(work, KEYBOARD_RETURN_DELAY + BASE_RETURN_DELAY);
        return;
    }
    if is_joint_braking(work) {
        if !has_split_brake(work) {
            brakes::independent_decrease(work, phase, is_fast, dt);
            return;
        }
        match is_fast {
            true => dynamic_brake_fast(work, phase, false),
            false => dynamic_brake(work, phase, 1.0, false),
        }
    } else {
        let speed = if is_fast {
            work.controlled_kind().fiz.control.main_positions
        } else {
            1
        };
        work.tell_controlled(V::IncMainCtrl { speed });
    }
    work.cab.helpers.master_in_use = true;
}

pub(super) fn master_decrease(work: &mut Work, phase: Phase, is_fast: bool, dt: f64) {
    if phase == Phase::Release {
        let_go(work, KEYBOARD_RETURN_DELAY + BASE_RETURN_DELAY);
        return;
    }
    let has_no_power = positions::is_no_power(work.controlled_kind(), work.controlled());
    if work.is_present(Control::JointCtrl) && has_no_power {
        if !has_split_brake(work) {
            brakes::independent_increase(work, phase, is_fast, dt);
            return;
        }
        match is_fast {
            true => dynamic_brake_fast(work, phase, true),
            false => dynamic_brake(work, phase, 1.0, true),
        }
    } else {
        let speed = if is_fast {
            positions::power_position(work.controlled_kind(), work.controlled())
        } else {
            1
        };
        work.tell_controlled(V::DecMainCtrl { speed });
    }
    work.cab.helpers.master_in_use = true;
}

/// The lever of the electrodynamic brake by so many positions.
fn dynamic_brake(work: &mut Work, phase: Phase, steps: f32, up: bool) {
    if phase == Phase::Release || !has_split_brake(work) {
        return;
    }
    let speed = steps;
    work.tell_controlled(match up {
        true => V::IncDynamicBrakeLevel { speed },
        false => V::DecDynamicBrakeLevel { speed },
    });
}

/// The same to its end, once for a press.
fn dynamic_brake_fast(work: &mut Work, phase: Phase, up: bool) {
    if phase == Phase::Press {
        let steps = brake_positions(work) as f32;
        dynamic_brake(work, phase, steps, up);
    }
}

/// The second controller is the slider of the power of the shunting mode.
fn is_shunting(work: &Work) -> bool {
    work.controlled_kind().engine() == EngineKind::DieselElectric && work.controlled().controllers.shunt_mode
}

fn second_step(work: &mut Work, phase: Phase, up: bool) {
    let is_slider = is_shunting(work) && (!up || work.controlled().controllers.shunt_mode_allowed);
    if is_slider {
        if phase != Phase::Release {
            let step = if up { SHUNT_POWER_STEP } else { -SHUNT_POWER_STEP };
            let position = (work.controlled().controllers.analog + step).clamp(0.0, 1.0);
            work.tell_controlled(V::SetAnPos { position });
        }
        return;
    }
    let command = match up {
        true => V::IncScndCtrl { speed: 1 },
        false => V::DecScndCtrl { speed: 1 },
    };
    let is_push = work.is_push(Control::ScndCtrl);
    let is_toggle = work.is_toggle(Control::ScndCtrl);
    if is_push {
        // a plain push control can't go down, one which springs from two sides can
        if phase == Phase::Press && (up || is_toggle) {
            work.tell_controlled(command);
        }
    } else if phase != Phase::Release {
        work.tell_controlled(command);
    }
    if is_push {
        let neutral = if is_toggle { 0.5 } else { 0.0 };
        let active = if up || !is_toggle { 1.0 } else { 0.0 };
        work.switch(
            Control::ScndCtrl,
            if phase == Phase::Release { neutral } else { active },
        );
    }
    // the button of the speed control, unless that has an own switch
    if work.is_push(Control::TempomatSwitch)
        && work.controlled().controllers.second <= 1
        && !speed_control::is_separate(work.controlled_kind())
    {
        let button = if !up && work.has(Control::TempomatOffSwitch) {
            Control::TempomatOffSwitch
        } else {
            Control::TempomatSwitch
        };
        work.switch(button, on(phase != Phase::Release));
    }
}

fn second_fast(work: &mut Work, phase: Phase, up: bool) {
    if phase == Phase::Release {
        return;
    }
    if is_shunting(work) {
        work.tell_controlled(V::SetAnPos {
            position: if up { 1.0 } else { 0.0 },
        });
    } else if up {
        work.tell_controlled(V::IncScndCtrl { speed: 2 });
    } else {
        work.tell_controlled(V::DecScndCtrl { speed: 2 });
    }
}

fn second_set(work: &mut Work, phase: Phase, position: f64) {
    let target = (position as i32).min(work.controlled_kind().fiz.control.second_positions);
    if work.is_push(Control::ScndCtrl) {
        let is_toggle = work.is_toggle(Control::ScndCtrl);
        let now = work.controlled().controllers.second;
        let active = match is_toggle {
            false => on(target != 0),
            true if target < now => 0.0,
            true if target > now => 1.0,
            // it stays where it is at its end
            true => work.target(Control::ScndCtrl),
        };
        let neutral = if is_toggle { 0.5 } else { 0.0 };
        work.switch(
            Control::ScndCtrl,
            if phase == Phase::Release { neutral } else { active },
        );
    }
    if phase == Phase::Release {
        return;
    }
    for _ in 0..MOST_STEPS {
        let now = positions::virtual_second(work.controlled_kind(), work.controlled());
        let command = match target.cmp(&now) {
            std::cmp::Ordering::Less => V::DecScndCtrl { speed: 1 },
            std::cmp::Ordering::Greater => V::IncScndCtrl { speed: 1 },
            std::cmp::Ordering::Equal => break,
        };
        if !work.tell_controlled(command) {
            break;
        }
    }
}

fn tempomat(work: &mut Work, phase: Phase) {
    if phase == Phase::Repeat {
        return;
    }
    let is_push = work.is_push(Control::TempomatSwitch);
    if phase == Phase::Release {
        if is_push {
            work.switch(Control::TempomatSwitch, 0.0);
            work.switch(Control::TempomatOffSwitch, 0.0);
        }
        return;
    }
    let was_on = speed_control::is_engaged(work.controlled_kind(), work.controlled());
    work.tell_controlled(V::SpeedCtrlSwitch { on: !was_on });
    if !is_push {
        work.switch(Control::TempomatSwitch, on(!was_on));
    } else if was_on && work.has(Control::TempomatOffSwitch) {
        work.switch(Control::TempomatOffSwitch, 1.0);
    } else {
        work.switch(Control::TempomatSwitch, 1.0);
    }
}

fn distance_counter(work: &mut Work, phase: Phase) {
    match phase {
        Phase::Press => {
            work.switch(Control::DistanceCounterSwitch, 1.0);
            let control = &work.occupied_kind().fiz.control;
            let (needs_two, period) = (
                control.distance_counter_double_press,
                control.distance_counter_period,
            );
            if !needs_two || work.cab.helpers.length_timer >= 0.0 {
                work.cab.distance_counter = 0.0;
            } else {
                work.cab.helpers.length_timer = period as f32;
            }
        }
        Phase::Release => work.switch(Control::DistanceCounterSwitch, 0.0),
        Phase::Repeat => {}
    }
}
