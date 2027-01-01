// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/commands.cpp (PutCommand, SetInternalCommand, SendCtrlToNext, RunInternalCommand)
//! How a command goes along the control cable of a train.
//!
//! A switch works on its own vehicle and sends its command to the next one, away from the active cab: from the front cab
//! out of the rear end. The next vehicle takes it, does it and sends it on the same way, each of them before the call
//! returns, so a command has reached the whole train within the step it was given in.

use glam::DVec3;
use rsz_vehicle_def::fiz::Couplings;

use super::run::run_command;
use super::wire::{WireCommand, parse_wire_command};
use crate::body::sleep;
use crate::fleet::Turn;
use crate::load;
use crate::types::state_macro::state;
use crate::types::{Scope, WakeCause, end_towards};

/// The most vehicles a command goes along in one call: as many as fit on the stack of a thread. The one it stops at keeps it
/// and passes it on in its next step.
pub const MOST_VEHICLES: u32 = 256;

state! {
    /// The command a vehicle was given and hasn't done yet (`CommandIn`).
    pub struct PendingCommand {
        /// Which one, none with nothing to do.
        pub command: Option<WireCommand>,
        /// Its text, for the log.
        pub text: String,
        /// The load it names.
        pub argument: String,
        /// The first value.
        pub value1: f64,
        /// The second value; the direction it goes in along the train.
        pub value2: f64,
        /// The couplings it goes on by. The first command an event gives goes by the control cable; those after one which was
        /// done go by any coupling, as in the original.
        pub couplings: Couplings = Couplings::CONTROL,
        /// Where the event stands which gave it \[m\].
        pub location: DVec3,
    }
}

/// Gives the vehicle a command by its name, to be done in its next step (`PutCommand`). A vehicle which sleeps wakes for it, as
/// in the original since MaSzyna-EU07/maszyna#1346: its commands are done by its steps. The one which waits already, sent again,
/// had its try.
pub fn put_command(turn: &mut Turn<'_, '_>, text: &str, value1: f64, value2: f64, location: DVec3) {
    let (command, argument) = match parse_wire_command(text) {
        Some((command, argument)) => (Some(command), argument),
        None => (None, String::new()),
    };
    let state = turn.state_mut();
    let pending = &state.pending_command;
    let waits = pending.command == command
        && pending.argument == argument
        && pending.value1 == value1
        && pending.value2 == value2
        && pending.location == location;
    load::end_replaced(state, command);
    let pending = &mut state.pending_command;
    // the couplings of the command before stay, as in the original
    *pending = PendingCommand {
        command,
        text: text.to_owned(),
        argument,
        value1,
        value2,
        couplings: pending.couplings,
        location,
    };
    if !waits && command.is_some_and(|command| command != WireCommand::Unknown) {
        sleep::switch_physics(turn, true, WakeCause::Command);
    }
}

/// Tries the command waiting in the vehicle, for its driver, and returns whether one is left which he is to read and clear
/// (`command_left_for_driver`). A load being exchanged is no such command: the vehicle goes on with it until it's done or leaves.
pub fn command_left_for_driver(turn: &mut Turn<'_, '_>) -> bool {
    let waits = |turn: &Turn<'_, '_>| {
        let pending = &turn.state().pending_command;
        pending.command.is_some() || !pending.text.is_empty()
    };
    waits(turn) && !run_internal_command(turn) && !load::exchanging_by_command(turn.state())
}

/// Gives the vehicle a command of the control cable. Returns whether it is another one than it has (`SetInternalCommand`).
pub fn set_internal_command(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value1: f64,
    value2: f64,
    couplings: Couplings,
) -> bool {
    let state = turn.state_mut();
    let pending = &mut state.pending_command;
    if pending.command == Some(command)
        && pending.argument.is_empty()
        && pending.value1 == value1
        && pending.value2 == value2
        && pending.couplings == couplings
    {
        return false;
    }
    load::end_replaced(state, Some(command));
    let pending = &mut state.pending_command;
    pending.command = Some(command);
    pending.text = command.name().to_owned();
    pending.argument.clear();
    pending.value1 = value1;
    pending.value2 = value2;
    pending.couplings = couplings;
    state.load.since_change = 0.0;
    true
}

/// Sends a command to the next vehicle in the direction, if one is joined there by all the couplings: 1 (or 0) out of the
/// rear end, -1 out of the front one. Returns whether it was done, which it also is with nobody there (`SendCtrlToNext`).
pub fn send_ctrl_to_next(
    turn: &mut Turn<'_, '_>,
    command: WireCommand,
    value: f64,
    direction: f64,
    couplings: Couplings,
) -> bool {
    let end = end_towards(direction);
    let coupler = &turn.state().couplers[end];
    let Some(next) = coupler.coupled else { return true };
    if !coupler.couplings.has(couplings) {
        return true;
    }
    // a vehicle standing the other way round has the direction turned
    let direction = if next.end != end { direction } else { -direction };
    turn.on(next.vehicle, |other| {
        !set_internal_command(other, command, value, direction, couplings) || run_internal_command(other)
    })
    .unwrap_or(true)
}

/// Sends a command away from the active cab as far as the scope goes, as the switches of the original do after they worked on
/// their own vehicle. A scope of this vehicle only sends nothing, and counts as done.
pub fn notify(turn: &mut Turn<'_, '_>, scope: Scope, command: WireCommand, value: f64) -> bool {
    let Some(couplings) = scope.couplings() else {
        return true;
    };
    let direction = f64::from(turn.state().cab.active);
    send_ctrl_to_next(turn, command, value, direction, couplings)
}

/// Does the command the vehicle was given. One which wasn't done stays and is tried again in the next step
/// (`RunInternalCommand`).
pub fn run_internal_command(turn: &mut Turn<'_, '_>) -> bool {
    let pending = &turn.state().pending_command;
    let Some(command) = pending.command else {
        return false;
    };
    if turn.depth() >= MOST_VEHICLES {
        // it waits here and goes on from this vehicle in the next step; those before it have handed it on, and would
        // otherwise send it again for ever
        return true;
    }
    let (value1, value2, couplings) = (pending.value1, pending.value2, pending.couplings);
    let argument = pending.argument.clone();
    let done = run_command(turn, command, value1, value2, couplings, &argument);
    if done {
        let pending = &mut turn.state_mut().pending_command;
        pending.command = None;
        pending.text.clear();
        pending.argument.clear();
        pending.value1 = 0.0;
        pending.value2 = 0.0;
        pending.couplings = Couplings(0);
        pending.location = DVec3::ZERO;
        sleep::switch_physics(turn, true, WakeCause::Command);
    }
    done
}
