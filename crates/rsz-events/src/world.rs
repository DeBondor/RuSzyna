// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp
//! What the events have to know of the world, and what they do to it.

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, TrackId, VehicleId, WireId};
use rsz_scenery::{Animation, Buckle, DisconnectorState, Name};
use serde::{Deserialize, Serialize};

use crate::cell::Contents;
use crate::crew;
use crate::ids::{LauncherId, PowerSourceId, SoundId};

/// What `whois` tells of a vehicle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VehicleFacts {
    /// Its name.
    pub name: Name,
    /// The name of its type.
    pub kind: Name,
    /// The name of its load; empty without one.
    pub load: Name,
    /// How much of it there is.
    pub load_amount: f64,
    /// How much of it there can be.
    pub load_limit: f64,
    /// Where it goes to.
    pub destination: Name,
    /// 1 if it stands the way its train goes, -1 if the other way.
    pub direction: i32,
    /// The power of its motors, kW; 0 of a wagon.
    pub power: f64,
}

/// What `whois` tells of the train of a driver.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainFacts {
    /// The name of the train, that of its timetable.
    pub name: Name,
    /// The stations left to the end of the timetable.
    pub stations_left: i32,
    /// It stops at the next station.
    pub stops_next: bool,
    /// The next station.
    pub next_station: Name,
    /// The station after the next one.
    pub station_after_next: Name,
    /// The train stops at the station after the next one.
    pub stops_after_next: bool,
    /// How far the brakes are released: 0 not at all, 1 all.
    pub brake_release: f64,
    /// The distance to an obstacle on the track, metres; -1 without one.
    pub obstacle: f64,
}

/// Something of the scenery which can be hidden.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum SceneNode {
    Model(InstanceId),
    Track(TrackId),
    Wire(WireId),
}

/// What to do with a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Play {
    /// Stop it.
    Stop,
    /// Play it once from the beginning.
    Once,
    /// Play it over and over.
    Loop,
    /// Play it once in the radios set to this channel.
    Radio(i32),
}

/// What an event does to the world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    /// A command for the driver in the vehicle.
    DriverCommand {
        /// The vehicle the driver is in.
        vehicle: VehicleId,
        /// The command: its text and its numbers.
        command: Contents,
        /// Where the sign or the cell with the command is.
        position: DVec3,
    },
    /// A command for the vehicle itself, one with no driver in its train.
    VehicleCommand {
        /// The vehicle.
        vehicle: VehicleId,
        /// The command: its text and its numbers.
        command: Contents,
        /// Where the sign with the command is.
        position: DVec3,
    },
    /// Puts a driver into a vehicle or takes one off it, see [`crew::decide`].
    Crew {
        /// What is asked.
        request: crew::Request,
        /// The vehicle which set the event off, meant where the request names none.
        activator: Option<VehicleId>,
    },
    /// Sets a switch, turns or locks a turntable. On any other track an odd state makes it derail what runs on it, and
    /// an even one makes it good again.
    Switch {
        /// The track.
        track: TrackId,
        /// The path, from 0.
        state: i32,
        /// How fast the blades move, metres per second; not given: as before.
        speed: Option<f32>,
        /// How far the second blade is behind the first, metres; not given: as before.
        lag: Option<f32>,
    },
    /// Sets the speed limit of a track.
    TrackVelocity {
        /// The track.
        track: TrackId,
        /// The limit, km/h; negative: none.
        velocity: f32,
    },
    /// Bends a track or straightens it.
    TrackBuckle {
        /// The track.
        track: TrackId,
        /// The bend.
        buckle: Buckle,
    },
    /// Moves a disconnector of the overhead line.
    Disconnector {
        /// Its name.
        name: Name,
        /// Its new state.
        state: DisconnectorState,
    },
    /// Plays a sound or stops it.
    Sound {
        /// The sound.
        sound: SoundId,
        /// What to do with it.
        play: Play,
    },
    /// Changes a skin of a model.
    Skin {
        /// The model.
        model: InstanceId,
        /// Which skin, 1 to 4.
        slot: u8,
        /// The new one.
        skin: Name,
    },
    /// Sets the lights of a model.
    Lights {
        /// The model.
        model: InstanceId,
        /// The states; nothing for those which stay.
        lights: [Option<f32>; 8],
    },
    /// Moves a part of a model or plays an animation. The turns and the shifts of submodels are also followed here, see
    /// [`Events::moved_parts`](crate::Events::moved_parts).
    Animate {
        /// The model.
        model: InstanceId,
        /// The movement.
        animation: Animation,
    },
    /// Sets the voltage of a power source.
    Voltage {
        /// The power source.
        source: PowerSourceId,
        /// Volts.
        voltage: f32,
    },
    /// Shows or hides something.
    Visible {
        /// What.
        node: SceneNode,
        /// It is shown.
        visible: bool,
    },
    /// Sets the friction of all tracks.
    Friction(f32),
    /// A text for the player. The original reads these events and never shows the text.
    Message(String),
    /// A timetable for the driver in the vehicle, as a text. No event of a scenery gives one, but a script does.
    Timetable {
        /// The vehicle the driver is in.
        vehicle: VehicleId,
        /// The timetable, as a `.txt` file has it.
        text: String,
        /// The speed to begin with, km/h.
        speed: f64,
        /// Its times are later by so many minutes.
        minutes: i32,
    },
}

/// The world the events run in. Its answers have to be the same for the same state of the world, and lists in the same
/// order, or the runs of a session differ from its replay.
pub trait World {
    /// The vehicles on the track, in the order they came onto it.
    fn vehicles_on(&self, track: TrackId) -> Vec<VehicleId>;

    /// Whether there is a driver in the vehicle, a player or not.
    fn has_driver(&self, vehicle: VehicleId) -> bool;

    /// The vehicle of the driver in charge of the train the vehicle is in: the vehicle itself if its own driver is.
    fn driver_in_charge(&self, vehicle: VehicleId) -> Option<VehicleId>;

    /// What there is to know of a vehicle.
    fn vehicle(&self, vehicle: VehicleId) -> VehicleFacts {
        let _ = vehicle;
        VehicleFacts::default()
    }

    /// What there is to know of the train of the driver in charge who is in this vehicle.
    fn train(&self, driver: VehicleId) -> Option<TrainFacts> {
        let _ = driver;
        None
    }

    /// The seconds to the departure in the timetable of the driver in this vehicle, by the time of the day.
    fn seconds_until_departure(&self, driver: VehicleId, hour: i32, minute: f64) -> f64 {
        let _ = (driver, hour, minute);
        0.0
    }

    /// Whether the two vehicles are coupled into one train. Only the notes ask.
    fn same_train(&self, one: VehicleId, other: VehicleId) -> bool {
        one == other
    }

    /// Does what an event asks for, at once: the next question may be about it.
    fn apply(&mut self, effect: Effect);

    /// Something worth a line in a log.
    fn note(&mut self, note: Note<'_>) {
        let _ = note;
    }
}

/// What goes on with the events, for logs and for the authors of sceneries.
#[derive(Clone, Debug, PartialEq)]
pub enum Note<'a> {
    /// An event went into the queue.
    Queued {
        /// The event.
        event: EventId,
        /// The vehicle which set it off.
        by: Option<VehicleId>,
        /// The second of the simulation it runs at.
        time: f64,
    },
    /// An event is in the queue already, and what set it off again is lost. Told once for each stay in the queue.
    AlreadyQueued {
        /// The event.
        event: EventId,
        /// The vehicle which set it off now.
        by: Option<VehicleId>,
        /// The vehicle which set it off first.
        first: Option<VehicleId>,
    },
    /// An event runs.
    Launched {
        /// The event.
        event: EventId,
        /// The vehicle which set it off.
        by: Option<VehicleId>,
    },
    /// An event gives a command to who set it off, or about a driver.
    Put(&'a Contents),
    /// The condition of an event was tested.
    Tested {
        /// The event.
        event: EventId,
        /// It held.
        holds: bool,
    },
    /// An event wrote into a memory cell, or `logvalues` tells of it.
    Cell {
        /// Its name.
        name: Option<&'a Name>,
        /// What it has now.
        contents: &'a Contents,
    },
    /// An event asked a signal written as a statement for an aspect which it can't show as things are.
    CantShow {
        /// The event.
        event: EventId,
        /// The signal.
        signal: &'a Name,
    },
    /// A launcher went off.
    Launcher(LauncherId),
    /// So many events ran in one step that the rest waits for the next one.
    TooManyEvents,
}
