// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (IncMainCtrl, DecMainCtrl), physics/components/drive.cpp (IncreaseMainController, DecreaseMainController)
//! The master controller moved by its notches.
//!
//! How a notch is taken depends on the engine: most go by single positions, series motors run up to the next position without
//! resistors in a fast move, the wheels of a hand car get a push.

use rsz_vehicle_def::fiz::{Couplings, EimController, EngineKind, TrainKind};

use super::{positions, rows, speed_control};
use crate::body::pulse::add_pulse_force;
use crate::commands::relay::send_ctrl_to_next;
use crate::commands::{CommandResult, WireCommand};
use crate::fleet::{Own, Turn};

/// The highest position of an ET42 with its electrodynamic brake on.
const ET42_BRAKING_LIMIT: i32 = 20;

/// The master controller up by a notch, or by a few at once (`IncMainCtrl`). Of series motors, 2 or more is up to the next
/// position without resistors. Tells whether it moved.
pub fn inc_main_ctrl(turn: &mut Turn<'_, '_>, speed: i32) -> CommandResult {
    Ok(increase(turn, speed))
}

/// The master controller down by a notch, or by a few at once (`DecMainCtrl`). Of series motors, 2 or more is down to the
/// next position without resistors, of a diesel engine down to 0. Tells whether it moved.
pub fn dec_main_ctrl(turn: &mut Turn<'_, '_>, speed: i32) -> CommandResult {
    Ok(decrease(turn, speed))
}

pub(super) fn increase(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    let definition = turn.definition();
    let state = turn.state();
    let control = &definition.fiz.control;
    let controllers = &state.controllers;
    if control.main_positions <= 0 || state.cab.active == 0 {
        return false;
    }
    match definition.train_kind() {
        // the shunted field of an ET22 blocks the master controller
        TrainKind::Et22 if controllers.second != 0 => return false,
        // a multiple unit takes no position without a direction
        TrainKind::Emu if controllers.direction == 0 => return false,
        _ => {}
    }
    let moved = if controllers.main < control.main_positions {
        increase_by_engine(turn, speed)
    } else if control.coupled && controllers.second < control.second_positions {
        // both controllers are on one shaft
        turn.state_mut().controllers.second += 1;
        true
    } else {
        false
    };
    if !moved {
        return false;
    }
    send_positions(turn);
    // The time of the contactors starts anew only when it had run out: holding the key down would otherwise keep them where
    // they are.
    let Own {
        definition, state, ..
    } = turn.own();
    let delays = positions::delays(definition, state);
    let contactors = &mut state.traction.main.contactors;
    let restart = if state.controllers.waits_on_first {
        contactors.since_switch >= delays.initial && state.controllers.main == 1
    } else {
        contactors.since_switch > delays.up
    };
    if restart {
        contactors.since_switch = 0.0;
    }
    true
}

pub(super) fn decrease(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    let definition = turn.definition();
    let state = turn.state();
    let control = &definition.fiz.control;
    let controllers = &state.controllers;
    if control.main_positions <= 0 || state.cab.active == 0 || speed == 0 {
        return false;
    }
    let moved = if controllers.main > 0 {
        if definition.train_kind() == TrainKind::Et22 && controllers.second != 0 {
            false
        } else if control.coupled && controllers.second > 0 {
            turn.state_mut().controllers.second -= 1;
            true
        } else {
            decrease_by_engine(turn, speed)
        }
    } else if definition.engine() == EngineKind::WheelsDriven {
        push(turn, speed.saturating_neg())
    } else {
        false
    };
    if !moved {
        return false;
    }
    send_positions(turn);
    let Own {
        definition, state, ..
    } = turn.own();
    let delays = positions::delays(definition, state);
    let contactors = &mut state.traction.main.contactors;
    let restart = if state.controllers.waits_on_first {
        contactors.since_switch >= delays.initial
    } else {
        contactors.since_switch > delays.down
    };
    if restart {
        contactors.since_switch = 0.0;
    }
    true
}

/// Tells the train where the controllers stand now.
pub(super) fn send_positions(turn: &mut Turn<'_, '_>) {
    // The field is let go where the master controller locks it, such as from the last position in series on to the first
    // ones in parallel, which have resistors.
    let Own {
        definition, state, ..
    } = turn.own();
    positions::check_second_lock(definition, state);
    send_both(turn);
}

/// Sends both positions as they are.
pub(super) fn send_both(turn: &mut Turn<'_, '_>) {
    let main = positions::for_coupled(turn.definition(), turn.state());
    let direction = f64::from(turn.state().cab.active);
    let send = |turn: &mut Turn<'_, '_>, command, position: i32| {
        send_ctrl_to_next(turn, command, f64::from(position), direction, Couplings::CONTROL);
    };
    send(turn, WireCommand::MainController, main);
    let second = turn.state().controllers.second;
    send(turn, WireCommand::SecondaryController, second);
}

fn push(turn: &mut Turn<'_, '_>, strength: i32) -> bool {
    let Own {
        definition, state, ..
    } = turn.own();
    add_pulse_force(definition, state, strength)
}

fn increase_by_engine(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    match turn.definition().engine() {
        EngineKind::None
        | EngineKind::Dumb
        | EngineKind::DieselElectric
        | EngineKind::ElectricInductionMotor => increase_notch(turn, speed),
        EngineKind::WheelsDriven => push(turn, speed),
        EngineKind::ElectricSeriesMotor => increase_series(turn, speed),
        EngineKind::DieselEngine => increase_diesel(turn, speed),
        // the regulator, where there is an engine behind it
        EngineKind::SteamEngine if turn.definition().steam.is_some() => increase_notch(turn, speed),
        EngineKind::SteamEngine | EngineKind::Main => false,
    }
}

fn decrease_by_engine(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    match turn.definition().engine() {
        EngineKind::None
        | EngineKind::Dumb
        | EngineKind::DieselElectric
        | EngineKind::ElectricInductionMotor => decrease_notch(turn, speed),
        EngineKind::ElectricSeriesMotor => decrease_series(turn, speed),
        EngineKind::DieselEngine => decrease_diesel(turn, speed),
        EngineKind::SteamEngine if turn.definition().steam.is_some() => decrease_notch(turn, speed),
        EngineKind::WheelsDriven | EngineKind::SteamEngine | EngineKind::Main => false,
    }
}

/// One position at a time, for engines without steps of their own (`increaseNotch`).
fn increase_notch(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    if speed > 1 {
        // The original calls itself with one notch less each time. Past the last position any speed does the same, so the
        // way ends there.
        for _ in 1..speed {
            if !increase(turn, 1) {
                return false;
            }
            if turn.state().controllers.main >= turn.definition().fiz.control.main_positions {
                break;
            }
        }
        return increase(turn, 1);
    }
    turn.state_mut().controllers.main += 1;
    release_speed_control(turn);
    true
}

/// `decreaseNotch`.
fn decrease_notch(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    if speed > 1 {
        for _ in 1..speed {
            if !decrease(turn, 1) {
                return false;
            }
            if turn.state().controllers.main <= 0 {
                break;
            }
        }
        return decrease(turn, 1);
    }
    if speed != 1 {
        return false;
    }
    turn.state_mut().controllers.main -= 1;
    release_speed_control(turn);
    true
}

/// The speed control goes off once the controller leaves the position it holds.
fn release_speed_control(turn: &mut Turn<'_, '_>) {
    let control = &turn.definition().fiz.control;
    let controllers = &turn.state().controllers;
    if control.eim_controller == EimController::Direct
        && control.speed_control.auto_off & 1 == 1
        && controllers.main_actual != controllers.main
    {
        speed_control::switch(turn, false);
        turn.state_mut().controllers.speed_control.active = false;
    }
}

/// `IncMainCtrlSeriesMotor`
fn increase_series(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    if turn.state().controllers.direction == 0 {
        return false;
    }
    let kind = turn.definition().train_kind();
    let mut moved = false;
    if speed > 1 {
        // to the next position without resistors; an ET40 doesn't know such a move
        if kind == TrainKind::Et40 {
            return false;
        }
        while on_resistors(turn) && increase(turn, 1) {}
        // the original tells it as no move, though each of its notches was one
    } else {
        let Own {
            definition, state, ..
        } = turn.own();
        state.controllers.main += 1;
        moved = true;
        // with the high threshold of the overload relay an ET42 doesn't go over to the parallel connection
        if state.traction.max_current == definition.fiz.series.max_current_high
            && rows::resistors(definition, state.controllers.main).branches > 1
            && kind == TrainKind::Et42
        {
            state.controllers.main -= 1;
            moved = false;
        }
    }
    let state = turn.state_mut();
    if kind == TrainKind::Et42
        && state.air.brakes.electrodynamic.on
        && state.controllers.main > ET42_BRAKING_LIMIT
    {
        state.controllers.main = ET42_BRAKING_LIMIT;
        moved = false;
    }
    moved
}

/// `DecMainCtrlSeriesMotor`
fn decrease_series(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    if speed == 1 {
        turn.state_mut().controllers.main -= 1;
        return true;
    }
    if speed < 1 {
        return false;
    }
    let main = turn.state().controllers.main;
    if rows::resistors(turn.definition(), main).resistance == 0.0 {
        decrease(turn, 1);
    }
    while on_resistors(turn) && decrease(turn, 1) {}
    true
}

fn on_resistors(turn: &Turn<'_, '_>) -> bool {
    let main = turn.state().controllers.main;
    rows::resistors(turn.definition(), main).resistance > 0.0
}

/// A diesel engine with a gearbox. Its compressor may work only with the controller past 0.
fn increase_diesel(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    if speed > 1 {
        while turn.state().controllers.main < turn.definition().fiz.control.main_positions
            && increase(turn, 1)
        {}
    } else {
        turn.state_mut().controllers.main += 1;
    }
    let Own {
        definition, state, ..
    } = turn.own();
    state.air.supply.compressor.allowed = positions::power_position(definition, state) > 0;
    true
}

fn decrease_diesel(turn: &mut Turn<'_, '_>, speed: i32) -> bool {
    if speed == 1 {
        turn.state_mut().controllers.main -= 1;
        return true;
    }
    if speed < 1 {
        return false;
    }
    loop {
        let main = turn.state().controllers.main;
        let engaged = rows::resistors(turn.definition(), main).motors > 0;
        // the original waits for ever where the controller can't be moved down to a position out of gear
        if !(main > 0 || engaged) || !decrease(turn, 1) {
            return true;
        }
    }
}
