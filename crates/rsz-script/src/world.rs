// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp
//! What a scenery script can see and do: the simulation, as the scripts reach it.

use rsz_core::{End, EventId, MemCellId, TrackId, VehicleId};
use serde::{Deserialize, Serialize};

use crate::request::{Kind, Reply, Request};

/// An isolated track circuit of the scenery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CircuitId(pub u32);

/// The function a script gave to `event_create`. Valid for the [`crate::SceneryScripts`] which made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct HandlerId(pub u32);

/// A sound of the scenery, by its place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SoundId(pub u32);

/// A power source of the overhead line, by its place among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceId(pub u32);

/// A launcher a script made. It has the number of its function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LauncherId(pub u32);

/// What a memory cell holds, or what a command to a vehicle consists of. The numbers come from a script and may be
/// anything an `f64` can be, NaN included.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellValues {
    pub text: String,
    pub value1: f64,
    pub value2: f64,
}

/// The clock of the simulation, which the scripts have in place of that of the computer: the same for everybody who runs or
/// replays a session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimulationTime {
    /// Seconds since the simulation began: `os.clock`.
    pub seconds: f64,
    /// The date and the time of the day in the scenery, as seconds from 1 January 1970: `os.time`, `os.date`.
    pub date: i64,
}

/// An event a script makes: when it is run, the function `handler` of the script is to be called.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewEvent {
    pub name: String,
    /// Seconds from the call of the event to its run. Finite, may be negative: the queue of the original takes `abs`.
    pub delay: f64,
    /// Up to this many seconds more, drawn at each call.
    pub random_delay: f64,
    pub handler: HandlerId,
}

/// What calls a function of a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cause {
    /// An event the script made.
    Event(EventId),
    /// A launcher it made.
    Launcher(LauncherId),
}

/// A run of an event or a launcher made by a script: the function to call, and what it is called with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandlerCall {
    pub handler: HandlerId,
    pub by: Cause,
    /// The vehicle which set it off, if any.
    pub activator: Option<VehicleId>,
}

/// The simulation, as scripts see it.
///
/// Names are compared as they are: the scenery's are in lower case, as its parser gives them. An id a script holds may be
/// of an object which is gone by then: a script gets an error for it, by [`World::exists`]. The methods themselves answer with `None` (or do
/// nothing), and never panic.
///
/// An event without any delay runs at once, inside [`World::create_event`] or [`World::dispatch_event`]. The world can't
/// call a script at that point, so it adds the call to `now`, and the functions are called, in order, before the script
/// goes on. Events which come out of the queue later are given to [`crate::SceneryScripts::call_handler`] by the owner.
pub trait World {
    /// Whether an object is there. Only a vehicle or a launcher can be gone.
    fn exists(&self, kind: Kind, id: u32) -> bool;
    /// The object of the name. No circuit is made for it, unlike by [`World::find_circuit`].
    fn find(&mut self, kind: Kind, name: &str) -> Option<u32>;
    /// Does or answers what a function asks for: the results, or why it can't be, which is an error of the script.
    fn ask(&mut self, request: &Request) -> Reply;

    /// The time now.
    fn time(&self) -> SimulationTime;

    /// The event of the name: the first one, when several share it.
    fn find_event(&self, name: &str) -> Option<EventId>;
    /// The name of an event.
    fn event_name(&self, event: EventId) -> Option<String>;
    /// Adds an event made by a script. `None` when it is refused, as a repeated name of the kind which keeps the first only.
    /// As any other event, one whose name contains `onstart` is called right away.
    fn create_event(&mut self, event: NewEvent, now: &mut Vec<HandlerCall>) -> Option<EventId>;
    /// Puts an event in the queue `delay` seconds later than the event itself says, or runs it when it has no delay.
    fn dispatch_event(
        &mut self,
        event: EventId,
        activator: Option<VehicleId>,
        delay: f64,
        now: &mut Vec<HandlerCall>,
    );

    /// The track of the name.
    fn find_track(&self, name: &str) -> Option<TrackId>;
    /// Whether any vehicle is on the track.
    fn track_occupied(&self, track: TrackId) -> Option<bool>;

    /// The isolated circuit of the name, **made when there is none**, as in the original: scripts run while the scenery
    /// loads, and a script may ask for a circuit before the tracks which are in it are there. `None` only when no more can
    /// be made.
    fn find_circuit(&mut self, name: &str) -> Option<CircuitId>;
    /// Whether any axle is in the circuit.
    fn circuit_occupied(&self, circuit: CircuitId) -> Option<bool>;
    /// The sum of the lengths of the tracks in the circuit of the name, metres; doesn't make the circuit.
    fn circuit_length(&self, name: &str) -> Option<f64>;

    /// The name of the train, from the timetable of the driver of the vehicle; `None` when the vehicle has no driver.
    fn train_name(&self, vehicle: VehicleId) -> Option<String>;
    /// The name of the vehicle as in the scenery.
    fn vehicle_name(&self, vehicle: VehicleId) -> Option<String>;
    /// Gives a command to the driver of the vehicle, or to the vehicle itself when it has none.
    fn send_command(&mut self, vehicle: VehicleId, command: &CellValues);
    /// The name of the first circuit past the end of the vehicle which the track under the axle at that end isn't in.
    /// [`crate::circuits::next_circuit`] does the search.
    fn next_circuit(&self, vehicle: VehicleId, end: End) -> Option<String>;
    /// Places the trainsets of a definition written as in a scenery (`trainset ... endtrainset`) at the start of the next
    /// step. The text comes from a script: anything may be in it.
    fn spawn_trainset(&mut self, definition: &str);

    /// The memory cell of the name.
    fn find_cell(&self, name: &str) -> Option<MemCellId>;
    /// What the cell holds.
    fn read_cell(&self, cell: MemCellId) -> Option<CellValues>;
    /// Replaces all the cell holds, and has it look for a command in its text again.
    fn write_cell(&mut self, cell: MemCellId, values: &CellValues);
}
