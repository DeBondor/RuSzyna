// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp, world/Event.h
//! What happens in a scenery: `event ... endevent`.

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use crate::Name;
use crate::condition::Condition;
use crate::track_attributes::Buckle;

/// The words which end the parameters of any kind of event.
pub(crate) fn is_event_keyword(word: &str) -> bool {
    matches!(word, "endevent" | "randomdelay" | "departuredelay")
}

/// Something which happens some time after it is set off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Its name. Several events may have the same one. With `joinduplicatedevents` they run together, in the order of the
    /// text. Without it the first one is the one the name calls, and it doesn't run, so that the name does nothing; the
    /// exceptions are those of `rsz-events`.
    pub name: Name,
    /// Seconds from being set off to running.
    pub delay: f64,
    /// Up to so many seconds more, drawn each time.
    pub random_delay: f64,
    /// Not before so many seconds from the departure time of the train which sets it off.
    pub departure_delay: Option<f64>,
    /// The names of what it acts on.
    pub targets: Vec<Name>,
    /// Its name begins with `none_`: it never runs.
    pub ignored: bool,
    /// What it does.
    pub action: Action,
}

/// Which parts of a memory cell an event copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parts {
    /// The text.
    pub text: bool,
    /// The two numbers.
    pub values: [bool; 2],
}

impl Parts {
    /// By the bits the sceneries give: 1 for the text, 2 and 4 for the numbers.
    pub fn from_bits(bits: i64) -> Self {
        Self {
            text: bits & 1 != 0,
            values: [bits & 2 != 0, bits & 4 != 0],
        }
    }
}

/// The contents to put into a memory cell; what isn't given stays.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellValues {
    /// The text, as written.
    pub text: Option<Name>,
    /// The two numbers.
    pub values: [Option<f64>; 2],
}

/// A command which a `putvalues` event stands for. All but [`Command::Other`] are signs: a driver sees them ahead, and
/// they aren't put into the queue of the events when a train sets them off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// `PassengerStopPoint:<station>`: the place to stop at.
    PassengerStopPoint,
    /// `SetVelocity`: a signal for trains.
    SetVelocity,
    /// `RoadVelocity`: a speed limit of a road or a line.
    RoadVelocity,
    /// `SectionVelocity`: a temporary speed limit.
    SectionVelocity,
    /// `PointVelocity`: a speed limit over a switch.
    PointVelocity,
    /// `ShuntVelocity`: a signal for shunting.
    ShuntVelocity,
    /// `OutsideStation`: the limit of a station for shunting.
    OutsideStation,
    /// `CabSignal`: the magnet of the train protection.
    CabSignal,
    /// `SignalAreaEnd`: the end of the area of the signal passed before.
    SignalAreaEnd,
    /// Any other, for the driver or the vehicle to know.
    Other,
}

impl Command {
    /// By the text of the event.
    pub fn from_text(text: &str) -> Self {
        match text {
            "SetVelocity" => Self::SetVelocity,
            "RoadVelocity" => Self::RoadVelocity,
            "SectionVelocity" => Self::SectionVelocity,
            "PointVelocity" => Self::PointVelocity,
            "ShuntVelocity" => Self::ShuntVelocity,
            "OutsideStation" => Self::OutsideStation,
            "CabSignal" => Self::CabSignal,
            "SignalAreaEnd" => Self::SignalAreaEnd,
            _ if text.starts_with("PassengerStopPoint:") => Self::PassengerStopPoint,
            _ => Self::Other,
        }
    }
}

/// An event which a `multiple` event sets off.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Child {
    /// Its name.
    pub event: Name,
    /// It was written after `else`: it is set off when the condition doesn't hold.
    pub otherwise: bool,
}

/// The state of a disconnector of the overhead line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum DisconnectorState {
    #[default]
    Closed,
    Open,
    Earthed,
}

/// The movement of a part of a model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Animation {
    /// Turns a submodel: about the axes, degrees, and the speed.
    Rotate {
        /// The submodel.
        submodel: Name,
        /// Three angles and the speed, degrees per second.
        values: [f64; 4],
    },
    /// Moves a submodel.
    Translate {
        /// The submodel.
        submodel: Name,
        /// Three distances and the speed, metres per second.
        values: [f64; 4],
    },
    /// Shows a number on the digits of a submodel.
    Digital {
        /// The submodel.
        submodel: Name,
        /// The numbers.
        values: [f64; 4],
    },
    /// Plays an animation from a file `.vmd`.
    File {
        /// The name of the file, in `models/`.
        file: Name,
        /// The submodel.
        submodel: Name,
        /// The numbers.
        values: [f64; 4],
    },
    /// Plays a clip of the model.
    Clip {
        /// Its name, as written.
        name: Name,
        /// 1 is the pace of the clip, 0 stops all.
        pace: f64,
    },
    /// Sets a channel of the model.
    Channel {
        /// Its name, as written.
        name: Name,
        /// The value.
        value: f64,
    },
}

/// What an event does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    /// `updatevalues`: puts values into memory cells.
    UpdateValues {
        /// The values.
        values: CellValues,
        /// What has to hold.
        condition: Condition,
    },
    /// `addvalues`: adds to the values of memory cells.
    AddValues {
        /// The values.
        values: CellValues,
        /// What has to hold.
        condition: Condition,
    },
    /// `copyvalues`: copies one memory cell into others.
    CopyValues {
        /// The cell to copy from.
        source: Option<Name>,
        /// What of it.
        parts: Parts,
    },
    /// `getvalues`: gives the contents of a memory cell to the train as a command.
    GetValues,
    /// `putvalues`: gives a command to the train.
    PutValues {
        /// Where the sign with the command is, in the world.
        position: DVec3,
        /// Which command it is.
        command: Command,
        /// The text of the command, as written.
        text: Name,
        /// Its two numbers.
        values: [f64; 2],
    },
    /// `whois`: puts the data of the train into memory cells.
    WhoIs {
        /// The bits the scenery gives: which parts are written, and from 8 on which data of the train.
        mask: i64,
    },
    /// `logvalues`: writes memory cells to the log, all of them when it has no targets.
    LogValues,
    /// `multiple`: sets off other events.
    Multiple {
        /// The events.
        children: Vec<Child>,
        /// What has to hold.
        condition: Condition,
        /// The number of its `else` words is odd. With two of them, or none, nothing at all is set off when the condition
        /// doesn't hold, not even what stands between the two.
        has_else: bool,
    },
    /// `switch`: moves switches, turntables and so on.
    Switch {
        /// The path to set, from 0.
        state: i32,
        /// How fast the blades move, metres per second.
        speed: Option<f32>,
        /// How far the second blade is behind the first, metres.
        lag: Option<f32>,
    },
    /// `trackvel`: sets the speed limit of tracks, km/h.
    TrackVelocity(f32),
    /// `trackbuckle`: bends tracks, or straightens them with an amplitude of 0.
    TrackBuckle(Buckle),
    /// `disconnector`: moves disconnectors of the overhead line.
    Disconnector(DisconnectorState),
    /// `sound`: plays sounds.
    Sound {
        /// 0 stops, 1 plays, -1 plays over and over.
        mode: i32,
        /// The radio channel to play it on; 0: none.
        radio_channel: i32,
    },
    /// `texture`: changes a skin of models.
    Texture {
        /// Which skin, 1 to 4.
        slot: u8,
        /// The name of the skin, which may be an expression over the memory cell.
        skin: Name,
        /// The memory cell.
        cell: Option<Name>,
    },
    /// `animation`: moves parts of models.
    Animation(Animation),
    /// `lights`: sets the lights of models; nothing for those which stay.
    Lights([Option<f32>; 8]),
    /// `voltage`: sets the voltage of power sources, volts.
    Voltage(f32),
    /// `visible`: shows or hides nodes.
    Visible(bool),
    /// `friction`: sets the friction of all tracks.
    Friction(f32),
    /// `message`: a text for the player.
    Message(String),
}
