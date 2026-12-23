// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/doorcommands.cpp, vehicle/cab/signalcommands.cpp (departureannounce)
//! The doors with their permits, their lock and their steps, the signal of departure, the mirrors.

use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::types::{Scope, Side};
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::DoorControl;

use crate::cab::CabInput;
use crate::work::{Work, on};

const ALL: Scope = Scope::Consist;

/// A side as the driver sees it, with its controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hand {
    side: Side,
    switch: Control,
    open: Control,
    close: Control,
    permit: Control,
}

fn hand(work: &Work, is_left: bool) -> Hand {
    if is_left {
        Hand {
            side: work.left(),
            switch: Control::DoorLeftSwitch,
            open: Control::DoorLeftOnSwitch,
            close: Control::DoorLeftOffSwitch,
            permit: Control::DoorLeftPermitSwitch,
        }
    } else {
        Hand {
            side: work.right(),
            switch: Control::DoorRightSwitch,
            open: Control::DoorRightOnSwitch,
            close: Control::DoorRightOffSwitch,
            permit: Control::DoorRightPermitSwitch,
        }
    }
}

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    let phase = input.phase;
    match input.command {
        C::DoorLockToggle => {
            if input.is_press() && work.is_present(Control::DoorSignallingSwitch) {
                let lock = !work.occupied().doors.lock_enabled;
                work.tell_occupied(V::LockDoors { on: lock, scope: ALL });
                work.switch(Control::DoorSignallingSwitch, on(lock));
            }
        }
        C::DoorToggleLeft => toggle(work, phase, hand(work, true)),
        C::DoorToggleRight => toggle(work, phase, hand(work, false)),
        C::DoorOpenLeft => open(work, phase, hand(work, true)),
        C::DoorOpenRight => open(work, phase, hand(work, false)),
        C::DoorCloseLeft => {
            close(work, phase, hand(work, true));
        }
        C::DoorCloseRight => {
            close(work, phase, hand(work, false));
        }
        C::DoorPermitLeft => permit(work, phase, hand(work, true)),
        C::DoorPermitRight => permit(work, phase, hand(work, false)),
        C::DoorPermitPresetActivateNext | C::DoorPermitPresetActivatePrevious => {
            if input.is_press() {
                let up = input.command == C::DoorPermitPresetActivateNext;
                let change = if up { 1 } else { -1 };
                work.tell_occupied(V::ChangeDoorPermitPreset { change, scope: ALL });
                let preset = work.occupied().doors.permit_preset as f32;
                work.switch(Control::DoorPermitPresetSwitch, preset);
            }
        }
        C::DoorOpenAll => open_all(work, phase),
        C::DoorCloseAll => close_all(work, phase),
        C::DoorStepToggle => step(work, phase),
        C::DoorModeToggle => {
            if input.is_press() {
                let remote = !work.occupied().doors.remote_only;
                work.tell_occupied(V::ChangeDoorControlMode {
                    on: remote,
                    scope: ALL,
                });
            }
        }
        C::MirrorsToggle => {
            if input.is_press() {
                let folded = !work.occupied().cab.mirrors_forbidden;
                work.tell_occupied(V::SetMirrorForbidden { on: folded });
            }
        }
        C::DepartureAnnounce => departure(work, phase),
        _ => {}
    }
}

/// The driver works the doors.
fn is_remote(control: DoorControl) -> bool {
    matches!(control, DoorControl::Driver | DoorControl::Mixed)
}

fn has_auto_warning(work: &Work) -> bool {
    work.occupied_kind().fiz.doors.has_auto_warning
}

fn operate(work: &mut Work, side: Side, open: bool) {
    work.tell_occupied(V::OperateDoors {
        side,
        open,
        scope: ALL,
    });
}

fn warn(work: &mut Work, on: bool) {
    work.tell_occupied(V::SignalDeparture { on, scope: ALL });
}

fn toggle(work: &mut Work, phase: Phase, hand: Hand) {
    let is_open = work.target(hand.switch) > 0.5 || work.target(hand.open) > 0.5;
    // with a button to open and one to close all doors, but none to close this side, that one has to be pressed
    let can_close = !work.is_present(Control::DoorAllOffSwitch) || work.is_present(hand.close);
    match phase {
        Phase::Press if !is_open => open(work, phase, hand),
        Phase::Press => {
            if can_close {
                close(work, phase, hand);
            }
        }
        Phase::Release => {
            let ends_closing = has_auto_warning(work) && work.occupied().cab.departure_signal;
            if is_open && !ends_closing {
                open(work, phase, hand);
            } else if can_close {
                close(work, phase, hand);
            } else {
                return;
            }
            // the buttons spring back
            for button in [hand.close, hand.open] {
                if work.is_present(button) {
                    work.switch(button, 0.0);
                }
            }
        }
        Phase::Repeat => {}
    }
}

fn open(work: &mut Work, phase: Phase, hand: Hand) {
    let has_button = work.is_present(hand.open);
    if !is_remote(work.occupied_kind().fiz.doors.open_control)
        || !(has_button || work.is_present(hand.switch))
    {
        return;
    }
    match phase {
        Phase::Press => {
            operate(work, hand.side, true);
            work.switch(if has_button { hand.open } else { hand.switch }, 1.0);
        }
        Phase::Release if has_button => work.switch(hand.open, 0.0),
        _ => {}
    }
}

fn close(work: &mut Work, phase: Phase, hand: Hand) {
    let has_button = work.is_present(hand.close);
    if !is_remote(work.occupied_kind().fiz.doors.close_control)
        || !(has_button || work.is_present(hand.switch))
    {
        return;
    }
    // the signal of departure sounds as long as the button is held, and the doors close after it
    let warns = has_auto_warning(work);
    match phase {
        Phase::Press => {
            if warns {
                warn(work, true);
            } else {
                operate(work, hand.side, false);
            }
            if has_button {
                work.switch(hand.close, 1.0);
            } else {
                work.switch(hand.switch, 0.0);
            }
        }
        Phase::Release => {
            if warns {
                warn(work, false);
                operate(work, hand.side, false);
            }
            if has_button {
                work.switch(hand.close, 0.0);
            }
        }
        Phase::Repeat => {}
    }
}

fn permit(work: &mut Work, phase: Phase, hand: Hand) {
    let doors = &work.occupied_kind().fiz.doors;
    let opens_after = doors.open_with_permit_after;
    // the permits are given by the switch of the presets, where there is one
    if !doors.permit_presets.is_empty() {
        return;
    }
    let side = hand.side;
    let is_push = work.is_push(hand.permit);
    match phase {
        Phase::Press => {
            let permitted = is_push || work.target(hand.permit) <= 0.5;
            work.tell_occupied(V::PermitDoors {
                side,
                on: permitted,
                scope: ALL,
            });
            work.switch(hand.permit, on(permitted));
            if is_push {
                // held for long enough it opens the doors too
                work.cab.helpers.door_permit_timers[side] = opens_after;
            }
        }
        Phase::Release if is_push => {
            work.switch(hand.permit, 0.0);
            work.cab.helpers.door_permit_timers[side] = -1.0;
        }
        _ => {}
    }
}

fn open_all(work: &mut Work, phase: Phase) {
    if !is_remote(work.occupied_kind().fiz.doors.open_control) || !work.is_present(Control::DoorAllOnSwitch) {
        return;
    }
    match phase {
        Phase::Press => {
            for side in Side::BOTH {
                operate(work, side, true);
            }
            work.switch(Control::DoorAllOnSwitch, 1.0);
        }
        Phase::Release => work.set(Control::DoorAllOnSwitch, 0.0),
        Phase::Repeat => {}
    }
}

fn close_all(work: &mut Work, phase: Phase) {
    if !is_remote(work.occupied_kind().fiz.doors.close_control) || !work.is_present(Control::DoorAllOffSwitch)
    {
        return;
    }
    let warns = has_auto_warning(work);
    let is_delayed = work
        .gauge(Control::DoorAllOffSwitch)
        .is_some_and(|gauge| gauge.is_delayed());
    if phase == Phase::Repeat {
        return;
    }
    let pressed = phase == Phase::Press;
    if warns {
        warn(work, pressed);
    }
    // a delayed one works as it is let go
    if pressed != is_delayed {
        for side in Side::BOTH {
            operate(work, side, false);
        }
    }
    if pressed {
        work.switch(Control::DoorLeftSwitch, 0.0);
        work.switch(Control::DoorRightSwitch, 0.0);
        work.switch(Control::DoorAllOffSwitch, 1.0);
    } else {
        work.set(Control::DoorAllOffSwitch, 0.0);
    }
}

fn step(work: &mut Work, phase: Phase) {
    let (is_push, is_delayed) = work
        .gauge(Control::DoorStepSwitch)
        .map_or((false, false), |gauge| (gauge.is_push(), gauge.is_delayed()));
    let works = match phase {
        Phase::Press => !is_delayed,
        Phase::Release => is_delayed,
        Phase::Repeat => return,
    };
    if works {
        let out = !work.occupied().doors.step_enabled;
        work.tell_occupied(V::PermitDoorStep { on: out, scope: ALL });
    }
    if phase == Phase::Press {
        let state = is_push || work.occupied().doors.step_enabled;
        work.set(Control::DoorStepSwitch, on(state));
    } else if is_push {
        work.set(Control::DoorStepSwitch, 0.0);
    }
}

fn departure(work: &mut Work, phase: Phase) {
    if !work.is_present(Control::DepartureSignalButton) {
        return;
    }
    match phase {
        Phase::Press if !work.occupied().cab.departure_signal => {
            warn(work, true);
            work.switch(Control::DepartureSignalButton, 1.0);
        }
        Phase::Release => {
            warn(work, false);
            work.switch(Control::DepartureSignalButton, 0.0);
        }
        _ => {}
    }
}
