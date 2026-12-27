// SPDX-License-Identifier: MPL-2.0
//! What a session is opened with, and what it tells the game and the transport.

use super::{Ban, JoinRequest};
use crate::channel::{ChannelId, ChannelRule};
use crate::contact::{Contact, Struck, Verdict};
use crate::content::Manifest;
use crate::message::*;
use crate::motion::Playout;
use crate::roles::Role;
use crate::session::{CloseReason, ConnId};
use crate::weather::WeatherNews;
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};

/// How a session is hosted.
#[derive(Clone, Debug)]
pub struct HostConfig {
    /// The version of the game, for the player to read.
    pub build: String,
    /// The public key of the host, for the password.
    pub identity: [u8; 32],
    /// A number no other session has: random.
    pub session: u64,
    /// The host's own name. None: nobody plays at this machine, it's a server.
    pub player: Option<String>,
    pub password: Option<String>,
    /// The most players, the host among them.
    pub players: usize,
    /// The host is asked before somebody comes in.
    pub ask: bool,
    /// What a new player may do.
    pub role: Role,
    pub scenario: String,
    /// Settings for the game of the others, opaque here; 8 KiB at most.
    pub settings: Vec<u8>,
    pub content: Manifest,
    /// The clock of the scenery at the beginning, milliseconds since the beginning of 1970.
    pub calendar_ms: i64,
    /// How long the place of a lost player is kept, s.
    pub kept_for: f64,
    /// The most people in the cab of one train.
    pub crew: usize,
    /// Bytes in a second of what moves: to one player, and to all of them together.
    pub player_rate: f64,
    pub upload_rate: f64,
    /// Bytes in a second of the state of the world, to all who come in together: without a limit it would fill the line at the expense
    /// of those who play.
    pub state_rate: f64,
    /// Bytes in a second of both to all who are reached through a public relay together. These let some 45 KiB in a second through
    /// for each host. A little more and it waits there: measured on 27 December 2026, 38 KiB/s came after 64 ms there and back, 46 after
    /// 0.8 s and 54 after 5 s, with a part of it lost. The rest is for voices and for what packets have around them.
    pub relay_rate: f64,
    /// The same for a relay of RuSzyna, whose limit is ours.
    pub own_relay_rate: f64,
    pub playout: Playout,
    pub bans: Vec<Ban>,
    /// The channels of other crates, and who may send on them.
    pub channels: Vec<ChannelRule>,
    /// Trains of two machines can run into each other. Better not on a server for everybody.
    pub collisions: bool,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            build: env!("CARGO_PKG_VERSION").to_owned(),
            identity: [0; 32],
            session: 0,
            player: Some(String::new()),
            password: None,
            players: 8,
            ask: false,
            role: Role::Driver,
            scenario: String::new(),
            settings: Vec::new(),
            content: Manifest::default(),
            calendar_ms: 0,
            kept_for: 60.0,
            crew: 2,
            player_rate: 40.0 * 1024.0,
            upload_rate: 512.0 * 1024.0,
            state_rate: 1536.0 * 1024.0,
            relay_rate: 34.0 * 1024.0,
            own_relay_rate: 400.0 * 1024.0,
            playout: Playout::default(),
            bans: Vec::new(),
            channels: ChannelRule::usual(),
            collisions: true,
        }
    }
}

impl HostConfig {
    /// Bytes in a second for all on such a way together.
    pub(super) fn rate_of(&self, route: Route) -> f64 {
        match route {
            Route::Straight => self.state_rate,
            Route::Public => self.relay_rate,
            Route::Own => self.own_relay_rate,
        }
    }
}

/// How somebody is reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Straight,
    /// Through a public relay, which lets little through.
    Public,
    /// Through a relay of RuSzyna.
    Own,
}

/// The state of a train as its last driver's machine had it.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainState {
    /// The time of the world it's of.
    pub at: f64,
    /// Opaque: of the simulation.
    pub state: Vec<u8>,
}

/// What the game of the host has to know.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    /// Somebody wants to come in: `HostSession::answer_join()`.
    JoinRequested(JoinRequest),
    PlayerJoined {
        player: PlayerId,
    },
    /// The connection is lost; the place is kept for a while.
    PlayerLost {
        player: PlayerId,
    },
    PlayerReturned {
        player: PlayerId,
    },
    /// Nothing has come from a driver for some seconds, or their game hangs: `DriverLost` follows, though the connection is still
    /// there. When they are heard again they get the train back, mostly with the state of their own machine: `TrainMoved`.
    PlayerFalters {
        player: PlayerId,
    },
    PlayerLeft {
        player: PlayerId,
        name: Name,
    },
    /// Somebody waits for the world. At a moment of the simulation when all the events are taken: `begin_world()`, and when
    /// the state of that moment is packed: `finish_world()`.
    WorldWanted,
    /// A player wants to drive a train which is simulated here. Its state now is to be given with `grant_train()`, from when on it's
    /// simulated by the player's machine; or `refuse_train()`. After ten seconds without an answer it's refused.
    TrainWanted {
        player: PlayerId,
        vehicle: VehicleId,
    },
    /// From now on another machine simulates these vehicles of one train: 0 is this one, which goes on from how they are shown here
    /// until their state comes. If they were simulated here and their state hasn't been given yet, it's to be given with
    /// `grant_train()`.
    TrainMoved {
        vehicles: Vec<VehicleId>,
        from: PlayerId,
        to: PlayerId,
    },
    /// A player has left a train, which is simulated here from now on.
    TrainLeft {
        player: PlayerId,
        vehicle: VehicleId,
        mode: LeaveMode,
        state: Option<TrainState>,
    },
    /// The connection of a driver is lost: this machine takes over the train and has to bring it to a stand. `state` is the last
    /// one the player's machine sent now and then; where the train is and how fast, as the others have seen it go on since, is in
    /// `HostSession::replicas()`.
    DriverLost {
        player: PlayerId,
        vehicle: VehicleId,
        state: Option<TrainState>,
    },
    /// The state of vehicles which came over to this machine by a coupling or from another driver, a moment after it. It may tell of
    /// more vehicles than these: of those which are simulated elsewhere nothing is to be taken from it.
    TrainState {
        vehicles: Vec<VehicleId>,
        state: TrainState,
    },
    /// What happened on the machine which simulates the train: checked, and passed on to the others already.
    Changed {
        by: PlayerId,
        change: WorldChange,
    },
    /// A wish somebody is allowed to have, or an event their train has set off. If it's carried out, it has to be published; if not,
    /// `HostSession::refuse_order()` tells them why. The permission is checked, what stands on the switch isn't.
    Asked {
        by: PlayerId,
        change: WorldChange,
    },
    /// Somebody works a control of a train which is simulated here.
    Operate {
        by: PlayerId,
        operation: Operation,
    },
    Chat {
        from: PlayerId,
        scope: ChatScope,
        text: ChatText,
    },
    /// Every train which is simulated here, in reach and with its radio on, has to take notice.
    RadioSignal {
        from: PlayerId,
        channel: u8,
        signal: RadioSignal,
        place: Option<DVec3>,
    },
    /// What came of the host's own wish to take a train.
    SeatAnswer {
        vehicle: VehicleId,
        result: TakeResult,
    },
    /// Somebody lets the host's own player take their train.
    Offered {
        vehicle: VehicleId,
        by: PlayerId,
    },
    /// Somebody wants to couple on to the train of the host's own player: `HostSession::allow_coupling()`.
    CouplingAsked {
        by: PlayerId,
        vehicle: VehicleId,
        other: VehicleId,
    },
    /// A command of the weather, with the step it holds from: for the host's own `WeatherKeeper`.
    Weather(WeatherNews),
    /// Bytes of a channel from a player who may send on it. From the network: they are to be checked.
    Note {
        by: PlayerId,
        channel: ChannelId,
        data: Vec<u8>,
    },
    /// Two trains have run into each other, as far as places and speeds tell. How hard it was is to be said at once:
    /// `HostSession::decide_contact()`.
    Contact {
        number: u32,
        by: PlayerId,
        contact: Contact,
    },
    /// ... and this is how it was. `own`: what is still to be done to the train simulated here, if one of them is.
    Struck {
        verdict: Verdict,
        own: Option<Struck>,
    },
}

/// What the transport has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum HostOutput {
    /// To be sent in its order and surely.
    Message { conn: ConnId, bytes: Vec<u8> },
    /// To be sent at once or not at all.
    Packet { conn: ConnId, bytes: Vec<u8> },
    /// To be closed once everything before has gone out.
    Close { conn: ConnId, reason: CloseReason },
}
