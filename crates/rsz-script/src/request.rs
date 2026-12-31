// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, world/Event.cpp, docs/scenery-lua.md
//! What the scripts ask of the simulation beside their events: everything an event of a scenery can do, and what there is to know of its
//! objects. The arguments are checked by then, and every id is of an object which was there a moment ago.

use rsz_core::glam::DVec3;
use rsz_core::{End, EventId, InstanceId, MemCellId, TrackId, VehicleId};
use serde::{Deserialize, Serialize};

use crate::world::{CellValues, CircuitId, HandlerId, LauncherId, SoundId, SourceId};

/// The kinds of objects a script can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    /// An event, of the scenery or of a script.
    Event = 1,
    /// A track.
    Track,
    /// An isolated circuit.
    Circuit,
    /// A vehicle: the only kind which can be gone, with the launchers.
    Vehicle,
    /// A memory cell.
    Cell,
    /// A model of the scenery.
    Model,
    /// A sound of the scenery.
    Sound,
    /// A power source of the overhead line.
    Source,
    /// A span of the overhead line.
    Wire,
    /// A launcher a script made.
    Launcher,
}

impl Kind {
    pub(crate) const ALL: [Kind; 10] = [
        Kind::Event,
        Kind::Track,
        Kind::Circuit,
        Kind::Vehicle,
        Kind::Cell,
        Kind::Model,
        Kind::Sound,
        Kind::Source,
        Kind::Wire,
        Kind::Launcher,
    ];

    /// Only these can be gone: all else a scenery has stays.
    pub(crate) fn may_be_gone(self) -> bool {
        matches!(self, Kind::Vehicle | Kind::Launcher)
    }

    /// What an error calls a handle of the kind, as the original does.
    pub fn handle_name(self) -> &'static str {
        match self {
            Kind::Event => "eu07.event",
            Kind::Track => "eu07.track",
            Kind::Circuit => "eu07.isolated",
            Kind::Vehicle => "eu07.vehicle",
            Kind::Cell => "eu07.memcell",
            Kind::Model => "eu07.model",
            Kind::Sound => "eu07.sound",
            Kind::Source => "eu07.source",
            Kind::Wire => "eu07.wire",
            Kind::Launcher => "eu07.launcher",
        }
    }

    /// The word for it in a sentence.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Event => "event",
            Kind::Track => "track",
            Kind::Circuit => "isolated circuit",
            Kind::Vehicle => "vehicle",
            Kind::Cell => "memory cell",
            Kind::Model => "model",
            Kind::Sound => "sound",
            Kind::Source => "power source",
            Kind::Wire => "wire",
            Kind::Launcher => "launcher",
        }
    }
}

/// Some of what a memory cell holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SomeValues {
    /// The text, if it is meant.
    pub text: Option<String>,
    /// The numbers, those which are meant.
    pub values: [Option<f64>; 2],
}

/// How a sound is played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Playing {
    /// Not any more.
    Stop,
    /// Once.
    Once,
    /// Over and over.
    Loop,
    /// Once, in the radios set to this channel.
    Radio(i32),
}

/// What sets a launcher off, besides its time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trigger {
    /// A key by the character on it. A capital letter needs shift.
    Key(char),
    /// A radio message, 1 or 3.
    Radio(i32),
}

/// When a launcher goes off by itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum When {
    /// Never.
    Never,
    /// Once, as soon as it can.
    Once,
    /// Again and again, after so many seconds.
    Every(f64),
    /// At a time of every day.
    At {
        /// 0 to 23.
        hour: i32,
        /// 0 to 59.
        minute: i32,
    },
}

/// What a memory cell has to hold for a launcher to go off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CellCheck {
    /// The cell.
    pub cell: MemCellId,
    /// What in it has to be equal to what.
    pub equals: SomeValues,
}

/// A launcher as `node ... eventlauncher` of a scenery describes one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Launcher {
    /// Where it is, and within how many metres somebody has to be; negative: anywhere near. Without it nobody has to be near.
    pub place: Option<(DVec3, f64)>,
    /// What sets it off.
    pub trigger: Option<Trigger>,
    /// When it goes off by itself.
    pub when: When,
    /// What has to hold.
    pub check: Option<CellCheck>,
    /// The train of a player has to be near, not their eyes.
    pub by_train: bool,
}

/// What a script waits for, for its function to be called.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Watch {
    /// A launcher goes off.
    Launcher(Launcher),
    /// So many seconds pass; once. The vehicle is given to the function.
    After(f64, Option<VehicleId>),
    /// A vehicle comes onto the track.
    Enter(TrackId),
    /// A vehicle leaves the track.
    Leave(TrackId),
    /// The circuit is taken.
    Taken(CircuitId),
    /// The circuit is free again.
    Freed(CircuitId),
    /// The event of the scenery ran.
    Ran(EventId),
    /// The memory cell holds something else.
    Changed(MemCellId),
    /// A player clicked the model.
    Clicked(InstanceId),
}

/// A bend of a track, as the event `trackbuckle` has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bend {
    /// Of the main lobe, mm; 0 straightens the track.
    pub amplitude: f64,
    /// Of the main lobe, m.
    pub length: Option<f64>,
    /// Metres from the start of the track.
    pub centre: Option<f64>,
    /// To the left, to the right.
    pub to_left: Option<bool>,
}

/// How a disconnector of the overhead line stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Disconnector {
    Closed,
    Open,
    Earthed,
}

/// Where a driver is put.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Seat {
    Front,
    Rear,
    Nowhere,
}

/// A question or an order of a script.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(missing_docs, reason = "docs/SCENERY-LUA.md has the function each comes from")]
pub enum Request {
    /// The name of an object: a text, or nothing.
    Name(Kind, u32),
    /// Where an object is: three numbers.
    Position(Kind, u32),
    /// Shows or hides a model, a track or a wire.
    Show(Kind, u32, bool),

    CellUpdate(MemCellId, SomeValues),
    CellAdd(MemCellId, SomeValues),
    CellSend(MemCellId, VehicleId),
    CellLog(MemCellId),

    ModelLights(InstanceId),
    ModelSetLights(InstanceId, [Option<f64>; 8]),
    ModelSkin(InstanceId, u8),
    ModelSetSkin(InstanceId, u8, String),
    ModelIsShown(InstanceId),
    /// Three angles in degrees and degrees per second.
    ModelTurn(InstanceId, String, [f64; 4]),
    /// Three distances in metres and metres per second.
    ModelShift(InstanceId, String, [f64; 4]),
    ModelPart(InstanceId, String),
    /// Pace 0 stops all clips.
    ModelPlay(InstanceId, String, f64),
    ModelSetChannel(InstanceId, String, f64),
    ModelChannel(InstanceId, String),

    Sound(SoundId, Playing),

    TrackKind(TrackId),
    TrackVehicles(TrackId),
    TrackLength(TrackId),
    TrackLimit(TrackId),
    TrackSetLimit(TrackId, f64),
    TrackState(TrackId),
    TrackThrow {
        track: TrackId,
        state: i32,
        speed: Option<f64>,
        lag: Option<f64>,
    },
    TrackBuckle(TrackId, Bend),
    Friction,
    SetFriction(f64),

    CircuitAxles(CircuitId),

    SourceVoltage(SourceId),
    SourceSetVoltage(SourceId, f64),
    Disconnect(String, Disconnector),

    Vehicles,
    VehicleType(VehicleId),
    VehicleLength(VehicleId),
    VehicleEngine(VehicleId),
    VehicleSpeed(VehicleId),
    VehicleCabs(VehicleId),
    VehicleCoupled(VehicleId, End),
    VehicleTrain(VehicleId),
    VehicleTrack(VehicleId),
    VehicleLoad(VehicleId),
    VehiclePower(VehicleId),
    VehicleDestination(VehicleId),
    VehicleDirection(VehicleId),
    VehicleDriver(VehicleId),
    VehicleHasPlayer(VehicleId),

    /// As `putvalues`. Without a place the vehicle itself is one.
    Order(VehicleId, CellValues, Option<DVec3>),
    Crew(VehicleId, Seat),
    Timetable {
        vehicle: VehicleId,
        text: String,
        speed: f64,
        minutes: f64,
    },
    DriverFacts(VehicleId),
    Departure(VehicleId),

    Weather,
    SetOvercast(f64),
    SetVisibility(f64),
    SetWeather(String, f64),

    Message(String),

    /// The handler is called whenever it happens, with the launcher and the vehicle, if there is one.
    Watch(Watch, HandlerId),
    /// The launcher is gone from now on.
    StopWatch(LauncherId),
}

/// A piece of an answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Told {
    /// Nothing: nil.
    Nil,
    /// Yes or no.
    Truth(bool),
    /// A number.
    Number(f64),
    /// A text.
    Text(String),
    /// An object.
    Object(Kind, u32),
    /// A list, from 1 on.
    List(Vec<Told>),
    /// A table with names.
    Table(Vec<(String, Told)>),
}

impl Told {
    /// A table of these.
    pub fn table<const N: usize>(fields: [(&str, Told); N]) -> Self {
        Self::Table(fields.map(|(name, value)| (name.to_owned(), value)).to_vec())
    }

    /// How much work it is to hand it over, and to note it.
    pub(crate) fn size(&self) -> usize {
        match self {
            Told::Text(text) => 8 + text.len(),
            Told::List(items) => 8 + items.iter().map(Told::size).sum::<usize>(),
            Told::Table(fields) => {
                8 + fields
                    .iter()
                    .map(|(name, item)| name.len() + item.size())
                    .sum::<usize>()
            }
            _ => 8,
        }
    }
}

impl From<bool> for Told {
    fn from(value: bool) -> Self {
        Self::Truth(value)
    }
}

impl From<f64> for Told {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for Told {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Told {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl<T: Into<Told>> From<Option<T>> for Told {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Nil, Into::into)
    }
}

/// The answer to a [`Request`]: the results of the function, or why it can't be, which becomes an error the script can catch.
pub type Reply = Result<Vec<Told>, String>;
