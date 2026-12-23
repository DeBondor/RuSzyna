// SPDX-License-Identifier: MPL-2.0
//! The messages which come in their order and are never lost, and what is in them.

use crate::bounded::{Bytes, Line, List, Text};
use crate::channel::{ChannelId, Note, Versions};
use crate::clock::WorldClock;
use crate::contact::{Contact, Verdict};
use crate::content::{Differences, Manifest};
use crate::crew::Seat;
use crate::fleet::{Coupling, FleetVehicle};
use crate::packet::TrainMotion;
use crate::radio::RadioSet;
use crate::roles::{Permissions, Role};
use crate::state::{Ranges, StateOffer, StatePart};
use crate::text::{Language, Sentence};
use crate::weather::WeatherNews;
use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{End, EventId, InstanceId, MemCellId, PlayerId, TrackId, VehicleId};
use rsz_weather::Command;
use serde::{Deserialize, Serialize};

/// Raised with every change of what is sent, the packets included.
pub const PROTOCOL_VERSION: u32 = 2;
/// The most players of a session, the host among them.
pub const MAX_PLAYERS: usize = 64;
/// The most vehicles in one message about the fleet.
pub const FLEET_CHUNK: usize = 200;
/// The most bytes in one part of a large thing.
pub const BLOB_PART: usize = 16 * 1024;

/// The most vehicles of a train which go over from one machine to another.
pub const TRAIN_VEHICLES: usize = 512;

/// Vehicles of a train.
pub type Vehicles = List<VehicleId, TRAIN_VEHICLES>;
/// The name of a player.
pub type Name = Line<32>;
/// A line of the chat.
pub type ChatText = Line<300>;
/// Why somebody is sent out, for them to read.
pub type Reason = Line<200>;

/// How a client introduces itself: the first message of a connection.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// For the player to read only: what is compared is the protocol version.
    pub build: Line<64>,
    pub name: Name,
    /// See `password_proof()`.
    pub password: Option<[u8; 32]>,
    /// The session the client was in before the connection was lost.
    pub resume: Option<u64>,
}

/// The host's answer to somebody who may come in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Welcome {
    pub build: Line<64>,
    pub player: PlayerId,
    pub session: u64,
    /// The time of the session, s.
    pub time: f64,
    pub world: WorldClock,
    /// How long a lost player's place is kept, s.
    pub kept_for: f64,
    /// The place and perhaps the train were still kept.
    pub returned: bool,
    /// What is played, as the game names it. Not to be used as a path without a check.
    pub scenario: Text<256>,
    /// Settings of the session for the game, opaque here.
    pub settings: Bytes<8192>,
    pub content: Manifest,
    /// The channels the host speaks, each with its version.
    pub channels: Versions,
    /// Trains of two machines can run into each other. If not, they go through one another.
    pub collisions: bool,
}

/// Why somebody isn't let in, or is sent out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Refusal {
    /// Told by the numbers in front of the message, so that any two versions understand each other.
    Version {
        host: u32,
        build: Line<64>,
    },
    Content(Differences),
    Full,
    PasswordNeeded,
    PasswordWrong,
    TooManyTries,
    Banned,
    Kicked {
        reason: Reason,
    },
    Declined,
    Unavailable,
    Misbehaviour,
    Closing,
}

impl Refusal {
    /// What to say to the player.
    pub fn sentence(&self, own_build: &str, language: Language) -> Sentence {
        Sentence::new(match self {
            Refusal::Version { host, build } => {
                return Sentence::new("net.refused.version")
                    .with("host", host)
                    .with("host_build", build)
                    .with("own", PROTOCOL_VERSION)
                    .with("own_build", own_build);
            }
            Refusal::Content(differences) => {
                return Sentence::new("net.refused.content")
                    .with("differences", differences.explain(language));
            }
            Refusal::Kicked { reason } if !reason.is_empty() => {
                return Sentence::new("net.refused.kicked_because").with("reason", reason);
            }
            Refusal::Full => "net.refused.full",
            Refusal::PasswordNeeded => "net.refused.password_needed",
            Refusal::PasswordWrong => "net.refused.password",
            Refusal::TooManyTries => "net.refused.too_many_tries",
            Refusal::Banned => "net.refused.banned",
            Refusal::Kicked { .. } => "net.refused.kicked",
            Refusal::Declined => "net.refused.declined",
            Refusal::Unavailable => "net.refused.unavailable",
            Refusal::Misbehaviour => "net.refused.misbehaviour",
            Refusal::Closing => "net.refused.closing",
        })
    }
}

/// How far a player is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Presence {
    /// Loads the scenery or waits for the world.
    Loading,
    Playing,
    /// Plays, but nothing has come from them for some seconds: their train goes on as it did for now.
    Faltering,
    /// The connection is lost, the place is kept.
    Away,
}

/// A player, as everybody sees them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Player {
    pub id: PlayerId,
    pub name: Name,
    pub role: Role,
    pub permissions: Permissions,
    pub presence: Presence,
    /// Nobody hears or reads them.
    pub muted: bool,
    /// Milliseconds there and back.
    pub ping: u16,
}

/// Whom a line of the chat is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatScope {
    Everybody,
    /// Those in the cab of the same train.
    Crew,
    /// Those who stand near.
    Near,
    /// Those on the channel of the player's radio, and in reach of it.
    Radio,
}

/// What a player leaves a train to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeaveMode {
    /// The computer drives on, if it can.
    ToComputer,
    /// It's stopped and left standing.
    Braked,
}

/// What came of the wish to take a train.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TakeResult {
    /// The player has it: the state of the train comes with it.
    Granted,
    /// The player sits in the cab, somebody else drives.
    Aboard,
    UnknownVehicle,
    NoCab,
    Taken,
    NotAllowed,
    /// No room in the cab.
    Full,
    TooOften,
    /// The machine which simulates the train didn't hand it over.
    NotReady,
}

impl TakeResult {
    /// What to say to the player. None when it worked.
    pub fn sentence(self) -> Option<Sentence> {
        Some(Sentence::new(match self {
            TakeResult::Granted | TakeResult::Aboard => return None,
            TakeResult::UnknownVehicle => "net.take.unknown",
            TakeResult::NoCab => "net.take.no_cab",
            TakeResult::Taken => "net.take.taken",
            TakeResult::NotAllowed => "net.take.not_allowed",
            TakeResult::Full => "net.take.full",
            TakeResult::TooOften => "net.take.too_often",
            TakeResult::NotReady => "net.take.not_ready",
        }))
    }
}

/// What can happen to a coupler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CouplingChange {
    /// Coupled, or another hose joined or parted: `with` says what holds now.
    Joined {
        vehicle: VehicleId,
        end: End,
        with: Coupling,
    },
    /// Uncoupled, on purpose or broken.
    Parted {
        vehicle: VehicleId,
        end: End,
        broken: bool,
    },
}

impl CouplingChange {
    /// The vehicle whose coupler it is.
    pub fn vehicle(&self) -> VehicleId {
        match self {
            CouplingChange::Joined { vehicle, .. } | CouplingChange::Parted { vehicle, .. } => *vehicle,
        }
    }
}

/// Why the host didn't do what a player asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderRefusal {
    /// The role doesn't let them.
    NotAllowed,
    TooOften,
    /// A vehicle stands on the switch, or the signals are locked.
    Occupied,
    /// There is no such thing, or it can't be brought into that state.
    Impossible,
    /// Somebody else has the train.
    Taken,
}

impl OrderRefusal {
    /// What to say to the player.
    pub fn sentence(self) -> Sentence {
        Sentence::new(match self {
            OrderRefusal::NotAllowed => "net.order.not_allowed",
            OrderRefusal::TooOften => "net.order.too_often",
            OrderRefusal::Occupied => "net.order.occupied",
            OrderRefusal::Impossible => "net.order.impossible",
            OrderRefusal::Taken => "net.order.taken",
        })
    }
}

/// Something which has changed in the world. Everything but an event is told as what holds now, so told twice it does no
/// harm. Numbers and values mean what the simulation takes them for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WorldChange {
    Switch {
        track: TrackId,
        position: u8,
    },
    /// The lights of a signal, or whatever else shows a state of it.
    Signal {
        signal: InstanceId,
        lights: List<i16, 32>,
    },
    /// The whole contents of a memory cell.
    MemCell {
        cell: MemCellId,
        text: Text<512>,
        values: [f64; 2],
    },
    /// An event is launched. `delay`: seconds of the world until it runs. `choice`: what the host has drawn where the event
    /// leaves it to chance.
    Event {
        event: EventId,
        activator: Option<VehicleId>,
        delay: f64,
        choice: u32,
    },
    /// What is switched in a vehicle (lights, doors, pantographs), by numbers which only the simulation knows.
    Vehicle {
        vehicle: VehicleId,
        values: List<(u16, i32), 128>,
    },
    Coupling(CouplingChange),
    /// A vehicle left the tracks, and lies or falls there.
    OffTrack {
        vehicle: VehicleId,
        position: DVec3,
        rotation: DQuat,
        rests: bool,
    },
    /// A vehicle came into the world. `data`: what the simulation needs to make it.
    Added {
        vehicle: FleetVehicle,
        data: Bytes<4096>,
    },
    Removed {
        vehicle: VehicleId,
    },
    /// A train nobody else drives is put somewhere else: the middle of this vehicle comes so far from the beginning of the track, m.
    Moved {
        vehicle: VehicleId,
        track: TrackId,
        along: f64,
        reversed: bool,
    },
    /// Something is put into the scenery, or changed, or taken away: `data` is empty then. The numbers are of the simulation.
    Object {
        number: u32,
        data: Bytes<4096>,
    },
    /// Every train brakes, wherever it is.
    StopAll,
    /// Only as a wish, or for `HostSession::publish()`. It's told to all as `WeatherNews`, with the step it holds from.
    Weather(Command),
    Clock(WorldClock),
    /// Anything else of the simulation: from the host only.
    Other {
        kind: u16,
        data: Bytes<4096>,
    },
}

/// Which part of a vehicle a control belongs to. Each has numbers of its own, so nobody can ask for a control of the cab
/// as if it was a door.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlPlace {
    /// Of the cab: only for its crew.
    Cab,
    /// Doors as the crew works them: for the crew and for a conductor.
    Door,
    /// What everybody may touch who is there: the buttons of doors, lamps, windows, the emergency brake.
    Saloon,
    /// Couplers, hoses and cocks at the ends: for the crew and for shunters.
    Coupler,
}

/// Whether a control is let go of again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hold {
    /// Done at once.
    Once,
    /// Held from now on. When the player is lost, the host lets it go.
    Begin,
    End,
}

/// Somebody works a control of a vehicle: carried out by the machine which simulates it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Operation {
    pub vehicle: VehicleId,
    pub place: ControlPlace,
    pub control: u16,
    pub value: f32,
    pub hold: Hold,
}

/// What a radio can send besides a voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioSignal {
    /// Radio-stop: every train in reach brakes.
    Stop,
    /// A tone to call somebody.
    Tone(u8),
}

/// Something only those who keep order may ask for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Moderation {
    Kick {
        player: PlayerId,
        reason: Reason,
    },
    Ban {
        player: PlayerId,
        reason: Reason,
    },
    Mute {
        player: PlayerId,
        muted: bool,
    },
    Role {
        player: PlayerId,
        role: Role,
    },
    /// Takes the train from a player.
    Unseat {
        player: PlayerId,
    },
}

/// What a large thing is, which comes in parts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BlobKind {
    /// Vehicles which are the player's from now on, with their state at the time `at` of the world. It may be empty.
    /// `motion`: how the train moved then.
    TrainGranted {
        vehicles: Vehicles,
        at: f64,
        motion: Option<TrainPlace>,
    },
    /// The train the player gets up from.
    TrainLeft {
        vehicles: Vehicles,
        at: f64,
        mode: LeaveMode,
    },
    /// Vehicles which are somebody else's now, or are to be, as the host has asked.
    TrainHanded { vehicles: Vehicles, at: f64 },
    /// The state of the player's train now and then, for the case that they are lost.
    Checkpoint { vehicles: Vehicles, at: f64 },
}

/// A `TrainMotion` in an ordered message.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainPlace {
    pub train: VehicleId,
    pub time: f64,
    pub track: TrackId,
    pub along: f64,
    pub reversed: bool,
    pub run: u8,
    pub travelled: f64,
    pub position: DVec3,
    pub speed: f64,
    pub acceleration: f64,
}

impl From<TrainMotion> for TrainPlace {
    fn from(m: TrainMotion) -> Self {
        let TrainMotion {
            train,
            time,
            track,
            along,
            reversed,
            run,
            travelled,
            position,
            speed,
            acceleration,
        } = m;
        Self {
            train,
            time,
            track,
            along,
            reversed,
            run,
            travelled,
            position,
            speed,
            acceleration,
        }
    }
}

impl From<TrainPlace> for TrainMotion {
    fn from(m: TrainPlace) -> Self {
        let TrainPlace {
            train,
            time,
            track,
            along,
            reversed,
            run,
            travelled,
            position,
            speed,
            acceleration,
        } = m;
        Self {
            train,
            time,
            track,
            along,
            reversed,
            run,
            travelled,
            position,
            speed,
            acceleration,
        }
    }
}

/// The beginning of a large thing. Its parts follow, one large thing at a time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobBegin {
    pub kind: BlobKind,
    /// On the line, and unpacked; if both are the same it isn't packed.
    pub size: u32,
    pub whole: u32,
    /// Of what is on the line.
    pub hash: [u8; 16],
}

/// What a client says to the host.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ClientMessage {
    Hello(Hello),
    /// The scenery is loaded, and these are the files: now the world may come.
    Ready(Manifest),
    Goodbye,
    Chat {
        scope: ChatScope,
        text: ChatText,
    },
    TakeTrain(VehicleId),
    /// Out of the cab. Whoever drives sends `BlobKind::TrainLeft` instead, with the state of the train.
    LeaveSeat(LeaveMode),
    /// Others may sit down in the cab, or not.
    OpenTrain(bool),
    /// Lets one player take the train over, or nobody any more.
    OfferTrain(Option<PlayerId>),
    /// Something changed in the player's own train, or is wished to change in the world.
    Change(WorldChange),
    Operate(Operation),
    Radio(RadioSet),
    RadioSignal(RadioSignal),
    Moderate(Moderation),
    /// Lets one player couple on to the own train, or nobody any more.
    AllowCoupling(Option<PlayerId>),
    /// The own train has run into another one.
    Contact(Contact),
    /// Bytes for the game of the host.
    Note {
        channel: ChannelId,
        data: Note,
    },
    /// The weather here isn't that of the host any more: its state is asked for.
    AskWeather,
    /// The chunks of the offered state which aren't here.
    StateWanted(Ranges),
    BlobBegin(BlobBegin),
    BlobPart(Bytes<BLOB_PART>),
}

/// What the host says to a client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum HostMessage {
    /// The host is being asked whether to let the player in.
    Pending,
    Refused(Refusal),
    Welcome(Box<Welcome>),
    /// All the players.
    Players(List<Player, MAX_PLAYERS>),
    /// All the vehicles, `FLEET_CHUNK` at a time.
    Fleet {
        first: bool,
        vehicles: List<FleetVehicle, FLEET_CHUNK>,
    },
    /// Who sits where.
    Seats(List<Seat, MAX_PLAYERS>),
    TakeAnswer {
        vehicle: VehicleId,
        result: TakeResult,
    },
    /// The player's train is to be handed over to this one: its state is asked for (`BlobKind::TrainHanded`).
    HandOver {
        vehicle: VehicleId,
        to: PlayerId,
    },
    /// Somebody lets the player take their train.
    Offered {
        vehicle: VehicleId,
        by: PlayerId,
    },
    /// `by`: the player whose machine it happened on, the host for everything else.
    Change {
        by: PlayerId,
        change: WorldChange,
    },
    /// To be carried out on a train this machine simulates.
    Operate {
        by: PlayerId,
        operation: Operation,
    },
    /// What the player has asked for isn't done.
    OrderRefused {
        change: WorldChange,
        why: OrderRefusal,
    },
    /// Somebody wants to couple on to the player's train and may not yet: `ClientMessage::AllowCoupling`.
    CouplingAsked {
        by: PlayerId,
        vehicle: VehicleId,
        other: VehicleId,
    },
    /// Two trains have run into each other. `felt`: what this machine has done to its own train already, N s.
    Struck {
        verdict: Verdict,
        felt: f64,
    },
    /// The clock, with every change and once in a while.
    Clock(WorldClock),
    Weather(WeatherNews),
    /// Bytes for the game, in their order.
    Note {
        channel: ChannelId,
        data: Note,
    },
    /// What there is of the state of the world.
    StateOffer(StateOffer),
    StatePart(StatePart),
    Chat {
        from: PlayerId,
        scope: ChatScope,
        text: ChatText,
    },
    /// `distance`: to the one who sends, m.
    RadioSignal {
        from: PlayerId,
        channel: u8,
        distance: u32,
        signal: RadioSignal,
    },
    BlobBegin(BlobBegin),
    BlobPart(Bytes<BLOB_PART>),
}

/// What shows the host that a client knows the password, without telling it: a hash over it and over the public keys of both,
/// so that it's of no use to anybody else, and with another host.
pub fn password_proof(password: &str, host: &[u8; 32], client: &[u8; 32]) -> [u8; 32] {
    let key = blake3::derive_key("RuSzyna 2026 session password", password.trim().as_bytes());
    let mut hasher = blake3::Hasher::new_keyed(&key);
    hasher.update(host);
    hasher.update(client);
    *hasher.finalize().as_bytes()
}
