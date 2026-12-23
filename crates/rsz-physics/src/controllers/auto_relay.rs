// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/controllers.cpp (AutoRelayCheck, AutoRelay*, CamshaftRunDown*)
//! The start of series motors: the contactors or the camshaft follow the controllers step by step, by themselves as the
//! current falls or as the driver goes on.

use rsz_vehicle_def::fiz::TrainKind;

use super::connectors::motor_connectors_check;
use super::{positions, rows};
use crate::event::{Event, VehicleSound};
use crate::fleet::{Own, Turn};
use crate::traction;
use crate::types::RESISTOR_ROWS;

/// The relays of the start in the step (`AutoRelayCheck`): the line contactors, the resistors and the field shunting go one
/// step towards the controllers. Returns whether anything moved, for the sound of a relay.
pub fn auto_relay_check(turn: &mut Turn<'_, '_>) -> bool {
    let connectors_off = !motor_connectors_check(turn);

    let Own {
        definition, state, ..
    } = turn.own();
    let control = &definition.fiz.control;
    let no_power = if control.camshaft {
        positions::is_actual_no_power(definition, state)
    } else {
        positions::is_no_power(definition, state)
    };
    if connectors_off || no_power {
        state.traction.main.contactors.closed = false;
        if !state.air.brakes.electrodynamic.on {
            state.traction.motor_current = 0.0;
            state.traction.total_current = 0.0;
            state.traction.resistors_on = false;
        }
    }

    let controllers = &state.controllers;
    let here = rows::resistors(definition, controllers.main_actual);
    let current_fell = state.traction.motor_current.abs() < f64::from(state.traction.min_current);
    // Without the automatic start the next step may follow at once. With it, it waits for the current on the rows which it
    // leaves by itself; a row it doesn't leave holds the start until the driver goes on, as the ET22 is driven.
    let shunt_may_step = !controllers.auto_relay
        || (rows::motor(definition, controllers.second_actual).auto_switch && current_fell);
    let main_may_step = !controllers.auto_relay
        || (here.auto_switch && current_fell)
        || (!here.auto_switch && here.relay < controllers.main);

    let moved = if state.traction.main.contactors.closed {
        if here.resistance == 0.0
            && (controllers.second_actual > 0 || controllers.second > 0)
            && (!control.coupled || here.relay == controllers.main)
        {
            shunt_step(turn, shunt_may_step)
        } else {
            main_step(turn, main_may_step)
        }
    } else {
        line_contactors_step(turn, connectors_off)
    };
    if moved {
        turn.state_mut().traction.main.contactors.since_switch = 0.0;
    }
    moved
}

/// How long ago the contactors switched \[s\].
fn since_switch(turn: &Turn<'_, '_>) -> f64 {
    turn.state().traction.main.contactors.since_switch
}

fn delays(turn: &Turn<'_, '_>) -> positions::Delays {
    positions::delays(turn.definition(), turn.state())
}

fn loud(turn: &mut Turn<'_, '_>, sound: VehicleSound) {
    turn.emit(Event::Sound { sound, loud: true });
}

/// The field shunted or let go by a step, on a position without resistors (`AutoRelayShuntStep`).
fn shunt_step(turn: &mut Turn<'_, '_>, may_step: bool) -> bool {
    let controllers = &turn.state().controllers;
    let change = if controllers.second_actual < controllers.second {
        if !(since_switch(turn) > delays(turn).up && may_step) {
            return false;
        }
        1
    } else if controllers.second_actual > controllers.second {
        // the camshaft of a multiple unit doesn't go back
        if !(since_switch(turn) > delays(turn).down && turn.definition().train_kind() != TrainKind::Emu) {
            return false;
        }
        -1
    } else {
        return false;
    };
    turn.state_mut().controllers.second_actual += change;
    turn.sound(VehicleSound::ShuntField);
    true
}

/// The resistors changed by a step up or down to the position of the master controller, or the shunted field let go on them
/// (`AutoRelayMainStep`).
fn main_step(turn: &mut Turn<'_, '_>, may_step: bool) -> bool {
    let definition = turn.definition();
    let control = &definition.fiz.control;
    let controllers = &turn.state().controllers;
    let (main, actual) = (controllers.main, controllers.main_actual);
    let here = rows::resistors(definition, actual);
    let next = rows::resistors(definition, actual.saturating_add(1));
    // Driving backwards the motors aren't joined in more branches than allowed, usually only in series. The camshaft still
    // goes down from there.
    let too_many_branches = controllers.direction < 0
        && definition.train_kind() != TrainKind::PseudoDiesel
        && next.branches > control.backwards_branches;
    let in_table = usize::try_from(actual).is_ok_and(|actual| actual < RESISTOR_ROWS);
    let up = here.relay < main
        || (next.relay == main && actual < definition.fiz.series.resistor_positions)
        || (definition.train_kind() == TrainKind::Et22 && controllers.waits_on_first);
    if !too_many_branches && in_table && up {
        return main_up(turn, may_step);
    }
    if here.relay > main {
        return main_down(turn);
    }
    if here.resistance > 0.0 && controllers.second_actual > 0 && since_switch(turn) > delays(turn).down {
        // the field isn't shunted on the resistors
        turn.state_mut().controllers.second_actual -= 1;
        turn.sound(VehicleSound::ShuntField);
        return true;
    }
    false
}

/// Whether the camshaft goes straight to the parallel position without resistors, as that of the 303E (`FastSerialCircuit`).
fn goes_fast(turn: &Turn<'_, '_>) -> bool {
    let control = &turn.definition().fiz.control;
    let main = turn.state().controllers.main;
    rows::resistors(turn.definition(), main).resistance == 0.0
        && main > 0
        && main != control.main_positions
        && control.fast_serial_circuit
}

/// `AutoRelayMainUp`
fn main_up(turn: &mut Turn<'_, '_>, may_step: bool) -> bool {
    let actual = turn.state().controllers.main_actual;
    // no parallel connection with the overload relay at its high threshold
    if traction::overload_relay_high_threshold(turn)
        && rows::resistors(turn.definition(), actual.saturating_add(1)).branches > 1
    {
        return false;
    }
    if goes_fast(turn) {
        let controllers = &mut turn.state_mut().controllers;
        controllers.main_actual += 1;
        let (main, actual) = (controllers.main, controllers.main_actual);
        // One sound of the relays for the whole way: the other steps are told as none, though each of them moves the
        // camshaft and none waits for the delay.
        let mut told = main.saturating_sub(actual) == 1;
        if rows::resistors(turn.definition(), actual).resistance == 0.0 {
            loud(turn, VehicleSound::Parallel);
            told = true;
        }
        return told;
    }
    since_switch(turn) > delays(turn).up && may_step && main_notch_up(turn)
}

/// A step up once the delay has passed, that of an ET22 through its group switch (`AutoRelayMainNotchUp`).
fn main_notch_up(turn: &mut Turn<'_, '_>) -> bool {
    let definition = turn.definition();
    let controllers = &turn.state().controllers;
    let actual = controllers.main_actual;
    let waits = controllers.waits_on_first;
    let more_branches = rows::resistors(definition, actual).branches
        < rows::resistors(definition, actual.saturating_add(1)).branches;
    let group_switch =
        definition.train_kind() == TrainKind::Et22 && controllers.main > 1 && (more_branches || waits);
    let mut moved = true;
    if group_switch && waits {
        // the group switch is on its way
        moved = since_switch(turn) > 4.0 * delays(turn).up;
        if moved {
            turn.state_mut().controllers.waits_on_first = false;
        }
    } else {
        let controllers = &mut turn.state_mut().controllers;
        controllers.main_actual += 1;
        controllers.waits_on_first |= group_switch;
    }
    let actual = turn.state().controllers.main_actual;
    if actual > 0 {
        let definition = turn.definition();
        let resistance = rows::resistors(definition, actual).resistance;
        let before = rows::resistors(definition, actual - 1).resistance;
        if resistance == 0.0 && actual != definition.fiz.control.main_positions {
            // onto a position without resistors
            loud(turn, VehicleSound::Parallel);
        } else if resistance > 0.0 && before == 0.0 {
            // into the next connection
            turn.sound(VehicleSound::Parallel);
        }
    }
    moved
}

/// `AutoRelayMainDown`
fn main_down(turn: &mut Turn<'_, '_>) -> bool {
    if goes_fast(turn) {
        let controllers = &mut turn.state_mut().controllers;
        controllers.main_actual = controllers.main_actual.saturating_sub(1);
        let actual = controllers.main_actual;
        if rows::resistors(turn.definition(), actual).resistance == 0.0 {
            turn.sound(VehicleSound::Parallel);
        }
        return true;
    }
    if since_switch(turn) <= delays(turn).down {
        return false;
    }
    let moves = turn.definition().train_kind() != TrainKind::Emu;
    let controllers = &mut turn.state_mut().controllers;
    if moves {
        controllers.main_actual = controllers.main_actual.saturating_sub(1);
    }
    let actual = controllers.main_actual;
    if actual > 0 && rows::resistors(turn.definition(), actual).resistance == 0.0 {
        // down from a position without resistors; a multiple unit sounds on in every step, as in the original
        turn.sound(VehicleSound::Parallel);
    }
    moves
}

/// The line contactors close at the first position, or, open, the camshaft runs back to 0 (`AutoRelayLineContactorsStep`).
pub(super) fn line_contactors_step(turn: &mut Turn<'_, '_>, connectors_off: bool) -> bool {
    let definition = turn.definition();
    let state = turn.state();
    let power = positions::power_position(definition, state);
    // a camshaft goes on to any position, contactors start at the first one
    let starts = if definition.train_kind() == TrainKind::Emu || definition.fiz.control.camshaft {
        power > 0
    } else {
        power == 1
    };
    let mut moved = false;
    if !connectors_off && state.controllers.main_actual == 0 && starts {
        let ready = since_switch(turn) >= delays(turn).initial;
        let state = turn.state_mut();
        state.controllers.waits_on_first = true;
        if ready {
            state.traction.main.contactors.closed = true;
            state.controllers.main_actual = 1;
            state.controllers.waits_on_first = false;
            loud(turn, VehicleSound::Relay);
            moved = true;
        }
    } else {
        turn.state_mut().controllers.waits_on_first = false;
    }
    let state = turn.state();
    if !state.traction.main.contactors.closed
        && (state.controllers.main_actual > 0 || state.controllers.second_actual > 0)
    {
        moved |= camshaft_run_down(turn);
    }
    moved
}

/// The camshaft goes back to 0 step by step with the line contactors open; without a camshaft all is there at once
/// (`CamshaftRunDown`).
fn camshaft_run_down(turn: &mut Turn<'_, '_>) -> bool {
    let control = &turn.definition().fiz.control;
    let ready = since_switch(turn) > delays(turn).down;
    if control.coupled {
        if turn.definition().train_kind() == TrainKind::Emu {
            return camshaft_run_down_emu(turn);
        }
        if ready {
            let controllers = &mut turn.state_mut().controllers;
            if controllers.second_actual > 0 {
                controllers.second_actual -= 1;
                turn.sound(VehicleSound::ShuntField);
            } else {
                controllers.main_actual -= 1;
            }
        }
        return ready;
    }
    let camshaft = control.camshaft;
    let controllers = &mut turn.state_mut().controllers;
    if camshaft {
        if ready {
            if controllers.main_actual > 0 {
                controllers.main_actual -= 1;
            }
            controllers.second_actual = 0;
        }
        return ready;
    }
    controllers.main_actual = 0;
    controllers.second_actual = 0;
    true
}

/// The camshaft of the EN57 turns one way only: on to its end, through the field shunting, and over to 0
/// (`CamshaftRunDownEMU`).
fn camshaft_run_down_emu(turn: &mut Turn<'_, '_>) -> bool {
    let ready = since_switch(turn) > delays(turn).down;
    let Own {
        definition, state, ..
    } = turn.own();
    let controllers = &mut state.controllers;
    if controllers.main_actual == 1 {
        controllers.main_actual = 0;
        return true;
    }
    if !ready {
        return false;
    }
    if controllers.main_actual < definition.fiz.series.resistor_positions {
        controllers.main_actual += 1;
    } else if controllers.second_actual < definition.fiz.control.second_positions {
        controllers.second_actual += 1;
        turn.sound(VehicleSound::ShuntField);
    } else {
        controllers.main_actual = 0;
        controllers.second_actual = 0;
    }
    true
}
