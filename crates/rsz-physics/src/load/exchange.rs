// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/doors.cpp (LoadingDone), physics/components/commands.cpp (RunLoadCommand)
//! The exchange of a load an event of the scenery asks for, by the commands `Load=` and `UnLoad=`.
//!
//! The event stands at a ramp or a platform and names the kind and the amount. Its command stays in the vehicle and is tried in
//! every step until all of it is in or out; meanwhile the first value of the command counts down what is left.

use rsz_core::math;

use super::assign_load;
use crate::body::mass;
use crate::commands::WireCommand;
use crate::fleet::Turn;
use crate::state::VehicleState;
use crate::types::LoadExchange;

/// How near the event has to be to the ends of the vehicle, as if it were as long itself \[m\], when it doesn't say.
const REACH: f64 = 10.0;
/// The speed up to which a load can be exchanged \[km/h\]: a vehicle in a train is never quite still.
const STANDING: f64 = 0.1;

/// The load can't be exchanged for now: the time of a step counts anew (`HoldLoadExchange`). A vehicle which left before the end
/// is no longer loading; one which stands may be exchanging passengers with the command still waiting. In the original since
/// MaSzyna-EU07/maszyna#1346, as the two after this.
fn hold(state: &mut VehicleState) {
    state.load.since_change = 0.0;
    if state.body.speed >= STANDING {
        interrupt(state);
    }
}

/// Stops the exchange under way. That it has just ended is still told.
fn interrupt(state: &mut VehicleState) {
    let load = &mut state.load;
    load.exchange.remove(LoadExchange::LOADING);
    load.exchange.remove(LoadExchange::UNLOADING);
}

fn of_the_load(command: Option<WireCommand>) -> bool {
    matches!(command, Some(WireCommand::Load | WireCommand::Unload))
}

/// Whether the vehicle does a command of the load now (`exchanging_load_by_command`). One only waiting, away from its place or
/// for a load the vehicle doesn't take, may wait for good, so it doesn't count.
pub fn exchanging_by_command(state: &VehicleState) -> bool {
    let exchange = state.load.exchange;
    of_the_load(state.pending_command.command)
        && (exchange.has(LoadExchange::LOADING) || exchange.has(LoadExchange::UNLOADING))
}

/// A command which takes the place of the one waiting: the exchange that ran won't be ended by another than one of the load, so
/// it stops here (`EndReplacedLoadExchange`).
pub(crate) fn end_replaced(state: &mut VehicleState, command: Option<WireCommand>) {
    if of_the_load(state.pending_command.command) && !of_the_load(command) {
        interrupt(state);
    }
}

/// The load a command asks to be put in or taken out (`RunLoadCommand`). The reach is how far the ramp may be \[m\], if over 1;
/// the amount left is in the command itself. Returns whether the exchange is over.
///
/// Both ways go at the speed of loading, as in the original: that of unloading is for the exchange at the stops.
pub fn exchange_by_command(turn: &mut Turn<'_, '_>, loading: bool, reach: f64, kind: &str) -> bool {
    let (definition, state) = (turn.definition(), turn.state());
    let load = &state.load;
    let limit = f64::from(load.capacity) * (1.0 + definition.fiz.load.overload_factor);
    let something_to_do = if loading {
        load.capacity > 0.0 && f64::from(load.amount) < limit
    } else {
        load.amount > 0.0
    };
    let apart = state.pending_command.location - state.body.location;
    let apart = if turn.settings().curved_world {
        apart.length()
    } else {
        math::hypot(apart.x, apart.z)
    };
    let at_the_ramp = apart - definition.length() < if reach > 1.0 { reach } else { REACH };
    if !(state.body.speed < STANDING && something_to_do && at_the_ramp) {
        // no loading can be done if conditions aren't met
        hold(turn.state_mut());
        return false;
    }
    let pace = f64::from(definition.fiz.load.loading_speed);
    // the scenery writes the names of the loads in any case
    let kind = kind.to_ascii_lowercase();
    if loading && load.amount == 0.0 {
        assign_load(turn, &kind, 0.0);
    }
    loading_done(turn, if loading { pace } else { -pace }, &kind)
}

/// The exchange of the load a command of the control cable asked for, by the pace \[units/s\]: loading above 0. Returns
/// whether it is over.
pub fn loading_done(turn: &mut Turn<'_, '_>, pace: f64, name: &str) -> bool {
    let own = turn.own();
    let (definition, state) = (own.definition, own.state);
    let load = &mut state.load;
    if pace == 0.0 {
        load.exchange = LoadExchange::FINISHED;
        return true;
    }
    let carried = load.kind.as_ref().map_or("", |kind| kind.name.as_str());
    if name.is_empty() || name != carried {
        return load.exchange.has(LoadExchange::FINISHED);
    }
    // the exchange goes slower if the wagon is overloaded
    let share = if load.amount > load.capacity { 0.5 } else { 1.0 };
    let change = ((pace * load.since_change).abs() * share) as f32;
    // while either is set the time is counted, and the sounds go by them. Until MaSzyna-EU07/maszyna#1345 the original had the two
    // the other way round than the exchange at the stops
    load.exchange = if pace < 0.0 {
        LoadExchange::UNLOADING
    } else {
        LoadExchange::LOADING
    };
    if change > 0.0 {
        load.since_change = 0.0;
        let left = &mut state.pending_command.value1;
        *left -= f64::from(change);
        let all_done = *left <= 0.0;
        if pace < 0.0 {
            load.amount -= change;
            if load.amount <= 0.0 || all_done {
                load.exchange = LoadExchange::FINISHED;
                load.amount = load.amount.max(0.0).min(load.capacity);
            }
        } else {
            load.amount += change;
            let limit = f64::from(load.capacity) * (1.0 + definition.fiz.load.overload_factor);
            if f64::from(load.amount) >= limit || all_done {
                load.exchange = LoadExchange::FINISHED;
                load.amount = load.amount.min(limit as f32);
            }
        }
        if pace < 0.0 && load.amount == 0.0 {
            // with nothing in it, it has no kind either
            assign_load(turn, "", 0.0);
        }
        let own = turn.own();
        mass::compute_mass(own.definition, own.state, own.settings);
    }
    turn.state().load.exchange.has(LoadExchange::FINISHED)
}
