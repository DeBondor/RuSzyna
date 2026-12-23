// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/doors.cpp (AssignLoad, LoadStep, UnloadStep)
//! What the vehicle carries. **Part E**, for `LoadingDone`, the exchange of a load asked for by the scenery.
//!
//! Done already: the kind and the amount of the load, a step of its exchange. The exchange at the stops (the doors, the
//! passengers, the pace) is of `rsz-vehicle`, which gives the steps as commands.

pub mod state;

use rsz_core::End;

use crate::body::mass;
use crate::definition::VehicleDefinition;
use crate::electrics;
use crate::event::Event;
use crate::fleet::Turn;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::types::{LoadExchange, Operation, Scope};
use crate::unported::unported;
use state::LoadState;

/// The name of a load which isn't one: it raises the pantographs of a vehicle as a scenery puts it down.
const PANTOGRAPHS: &str = "pantstate";

/// The vehicle empty.
pub(crate) fn initial(definition: &VehicleDefinition) -> LoadState {
    LoadState {
        capacity: definition.fiz.load.max,
        ..LoadState::default()
    }
}

/// Fills the vehicle with a kind of load (`AssignLoad`), an empty name to empty it. Returns whether it takes it: not a kind its
/// definition doesn't name, nor a second kind beside the one it carries.
pub(crate) fn fill(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    name: &str,
    amount: f32,
) -> bool {
    let load = &mut state.load;
    if name.is_empty() {
        load.kind = None;
        load.amount = 0.0;
        return true;
    }
    let now = load.kind.as_ref().map_or("", |kind| kind.name.as_str());
    if load.amount > 0.0 && now != name {
        return false;
    }
    let Some(kind) = definition.fiz.load.accepted.iter().find(|kind| kind.name == name) else {
        return false;
    };
    load.kind = Some(kind.clone());
    load.amount = amount.max(0.0).min(load.capacity);
    true
}

/// Fills or empties the vehicle ([`crate::VehicleCommand::AssignLoad`]). The kind `pantstate` raises pantographs instead: 1 the
/// front one, 2 the rear one, 4 turns the vehicle round for the two others.
pub fn assign_load(turn: &mut Turn<'_, '_>, name: &str, amount: f32) -> bool {
    if name == PANTOGRAPHS {
        return preset_pantographs(turn, amount);
    }
    let own = turn.own();
    let before = own.state.load.kind.clone();
    if !fill(own.definition, own.state, name, amount) {
        return false;
    }
    if !name.is_empty() {
        // the original leaves the mass of an emptied vehicle to the next caller
        mass::compute_mass(own.definition, own.state, own.settings);
    }
    let kind =
        |load: &Option<rsz_vehicle_def::fiz::AcceptedLoad>| load.as_ref().map(|kind| kind.name.clone());
    if kind(&before) != kind(&turn.state().load.kind) {
        turn.emit(Event::LoadTypeChanged);
    }
    true
}

/// The kind of load which isn't one, as a vehicle is put down; [`fill`] sees to the others.
pub(crate) fn assign_preset(turn: &mut Turn<'_, '_>, name: &str, amount: f32) {
    if name == PANTOGRAPHS {
        preset_pantographs(turn, amount);
    }
}

/// The pantographs of a vehicle put down (`presetPantographs`).
fn preset_pantographs(turn: &mut Turn<'_, '_>, amount: f32) -> bool {
    if !turn.definition().has_collectors() {
        return false;
    }
    let bits = amount as i32;
    if bits & 4 != 0 {
        turn.state_mut().electrics.pantograph_circuit.turned_round = true;
    }
    let turned_round = turn.state().electrics.pantograph_circuit.turned_round;
    for (bit, end) in [(1, End::Front), (2, End::Rear)] {
        if bits & bit != 0 {
            let end = if turned_round { end.other() } else { end };
            // whether it could be raised is told by the event of an unported part, or by the state of the pantograph
            let _ = electrics::operate_pantograph_valve(turn, end, Operation::Enable, Scope::Local);
        }
    }
    true
}

/// A step of the exchange: so much comes in (`LoadStep`) or goes out (`UnloadStep`), and the mass with it.
pub(crate) fn exchange_step(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    settings: &Settings,
    amount: f32,
    loading: bool,
) {
    let load = &mut state.load;
    if loading {
        load.exchange = LoadExchange::LOADING;
        load.amount = load.capacity.min(load.amount + amount);
    } else {
        load.exchange = LoadExchange::UNLOADING;
        load.amount = (load.amount - amount).max(0.0);
    }
    mass::compute_mass(definition, state, settings);
}

unported! {
    steps {
        /// The exchange of the load a command of the control cable asked for, by the pace \[units/s\]: loading above 0. Returns
        /// whether it is over.
        "doors.cpp: LoadingDone" fn loading_done(pace: f64, name: &str) -> bool = true;
    }
    commands {}
}
