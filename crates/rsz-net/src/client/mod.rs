// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/client_session.cpp
//! The client's side of a session, as a machine of states without sockets, threads and clocks: bytes and the time go in,
//! bytes and events come out. It also comes back by itself after the connection was lost.

mod receiving;
mod telling;
mod wishes;

use crate::blob::{BlobPiece, BlobReceiver, BlobSender};
use crate::bounded::Line;
use crate::channel::{ChannelId, ChannelRule};
use crate::clock::{SessionClock, WorldClock};
use crate::contact::{Contacts, Struck, Verdict};
use crate::content::Manifest;
use crate::crew::{Crew, HOST, Seat};
use crate::fleet::Fleet;
use crate::message::*;
use crate::motion::Playout;
use crate::packet::{Packet, TrainMotion, Voice};
use crate::session::{CloseReason, Inbox, Replicas, walker_of};
use crate::state::{StateProgress, StateReceiver, WorldState};
use crate::stream::{AckKeeper, Board, PeerStream, StreamRequest};
use crate::text::{Language, Sentence};
use crate::weather::WeatherNews;
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use std::collections::{BTreeSet, VecDeque};

/// Nothing at all came from the host for this long: the line is broken, s.
const SILENCE: f64 = 15.0;
/// The first pings come quickly, so that the clock is right at once, and then regularly, s.
const QUICK_PINGS: u32 = 8;
const PING_QUICKLY: f64 = 0.1;
const PING_EVERY: f64 = 0.5;
/// Parts of large things go out while less than this waits, bytes.
const PART_BACKLOG: usize = 64 * 1024;
/// How long to wait before each further try to come back, s; the last one again and again.
const RETRIES: [f64; 4] = [0.2, 1.0, 2.0, 4.0];
/// Trying to come in for the first time isn't repeated more often.
const FIRST_TRIES: u32 = 2;
/// Things which stand are told again after this time, s, in case the host couldn't make anything of them the first time.
const REFRESH: f64 = 1.0;

/// How somebody joins.
#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// The version of the game, for the player to read.
    pub build: String,
    pub name: String,
    pub password: Option<String>,
    /// The public keys of this game and of the host.
    pub identity: [u8; 32],
    pub host: [u8; 32],
    pub playout: Playout,
    /// Bytes in a second of what moves, to the host.
    pub upload_rate: f64,
    /// The channels this build of the game knows.
    pub channels: Vec<ChannelRule>,
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self {
            build: env!("CARGO_PKG_VERSION").to_owned(),
            name: String::new(),
            password: None,
            identity: [0; 32],
            host: [0; 32],
            playout: Playout::default(),
            upload_rate: 32.0 * 1024.0,
            channels: ChannelRule::usual(),
        }
    }
}

/// Why the session is over for this player.
#[derive(Clone, Debug, PartialEq)]
pub enum Ended {
    /// The player has left.
    Left,
    Refused(Refusal),
    /// The host sent something which can't have been meant.
    HostNonsense,
    /// No way to the host was found.
    Unreachable,
    /// The host is there and doesn't answer.
    NoAnswer,
    /// The place where the codes are kept can't be asked.
    NoDirectory,
    /// The connection was lost and couldn't be made again in time.
    Lost,
    /// The same player has come in once more, from another game: that one has the place now.
    Replaced,
    /// At the same address there is another session by now.
    AnotherSession,
    /// The host speaks a channel in another version which the game can't do without: `build` is its version.
    AnotherChannel {
        channel: ChannelId,
        build: Line<64>,
    },
}

impl Ended {
    /// What to say to the player. None if they have left on purpose.
    pub fn sentence(&self, own_build: &str, language: Language) -> Option<Sentence> {
        Some(Sentence::new(match self {
            Ended::Left => return None,
            Ended::Refused(refusal) => return Some(refusal.sentence(own_build, language)),
            Ended::HostNonsense => "net.ended.host_nonsense",
            Ended::Unreachable => "net.ended.unreachable",
            Ended::NoAnswer => "net.ended.no_answer",
            Ended::NoDirectory => "net.ended.no_directory",
            Ended::Lost => "net.ended.lost",
            Ended::Replaced => "net.ended.replaced",
            Ended::AnotherSession => "net.ended.another_session",
            Ended::AnotherChannel { build, .. } => {
                return Some(
                    Sentence::new("net.ended.channel")
                        .with("host_build", build)
                        .with("own_build", own_build),
                );
            }
        }))
    }
}

/// What the game of a client has to know.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientEvent {
    /// The host is being asked whether to let the player in.
    Asking,
    /// Let in: this is what is played. When the scenery is loaded, `ClientSession::ready()`.
    Welcome(Box<Welcome>),
    /// The state of the world: everything which was there before is replaced by it, also what was `Shown`. The changes since follow as
    /// events. The weather has come right before it.
    World(WorldState),
    /// The connection is lost, and is being made again. The train of the player is simulated by the host meanwhile.
    ConnectionLost,
    /// Back again, and the state of the world is coming anew. `kept`: with the place in the session, and the train comes too.
    Returned { player: PlayerId, kept: bool },
    /// Something about the players has changed: `players()`.
    Players,
    /// This machine simulates these vehicles from now on: they were at the time `at` of the world as `state` says, and go on from
    /// there. It may tell of more vehicles: they are simulated elsewhere. `motion` is how the train moved then, for `travelled` to go on from.
    /// An empty state: nobody has one, so they go on from how they are shown here.
    TrainGranted {
        vehicles: Vec<VehicleId>,
        at: f64,
        motion: Option<TrainMotion>,
        state: Vec<u8>,
    },
    /// What came of the wish to take a train.
    SeatAnswer { vehicle: VehicleId, result: TakeResult },
    /// The player's train is wanted by somebody else who may have it: `hand_over()` with all of `own_vehicles()`.
    HandOver { vehicle: VehicleId, to: PlayerId },
    /// These vehicles are somebody else's by a coupling or because the host has decided so, and aren't simulated here any more:
    /// `hand_over()` with their last state.
    TrainLost { vehicles: Vec<VehicleId>, to: PlayerId },
    /// Somebody lets the player take their train: `take_train()`.
    Offered { vehicle: VehicleId, by: PlayerId },
    /// The host hasn't done what was asked for with `ClientSession::change()`.
    OrderRefused { change: WorldChange, why: OrderRefusal },
    /// Somebody wants to couple on to the player's train and may not: `ClientSession::allow_coupling()` lets them, and they try again.
    CouplingAsked {
        by: PlayerId,
        /// Theirs, and the player's.
        vehicle: VehicleId,
        other: VehicleId,
    },
    /// Two trains of two machines have run into each other. `own`: what is still to be done to the own train, if it's one of them.
    Struck { verdict: Verdict, own: Option<Struck> },
    /// The weather: for a `WeatherKeeper`. With a setup a new one is to be made.
    Weather(WeatherNews),
    /// Bytes of a channel, in the order of everything else.
    Note { channel: ChannelId, data: Vec<u8> },
    /// The newest of something of a channel. None: it isn't there any more.
    Shown {
        channel: ChannelId,
        key: u32,
        data: Option<Vec<u8>>,
    },
    /// Something has changed in the world. One by the host itself about the own train says how it really is.
    Changed { by: PlayerId, change: WorldChange },
    /// Somebody works a control of a train which is simulated here.
    Operate { by: PlayerId, operation: Operation },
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
    /// It's over; nothing comes any more.
    Ended(Ended),
}

/// What the transport has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum ClientOutput {
    /// To connect to the host, and to tell with `connected()` or `connect_failed()` what came of it.
    Connect,
    /// To be sent in its order and surely.
    Message(Vec<u8>),
    /// To be sent at once or not at all.
    Packet(Vec<u8>),
    /// To be closed once everything before has gone out.
    Close(CloseReason),
}

/// How far the client is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientStage {
    Connecting,
    /// Has said hello and waits for an answer.
    Asking,
    /// Let in, the game loads the scenery.
    Loading,
    /// The state of the world is on its way.
    Receiving,
    Playing,
    /// The connection is lost and is being made again.
    Reconnecting,
    Ended,
}

/// What belongs to one connection.
struct Connection {
    /// The first message of the host has come.
    greeted: bool,
    heard: f64,
    outgoing: BlobSender,
    incoming: BlobReceiver,
    stream: PeerStream,
    acks: AckKeeper,
    backlog: usize,
    pings: u32,
    next_ping: f64,
}

impl Connection {
    fn new(now: f64) -> Self {
        Self {
            greeted: false,
            heard: now,
            outgoing: BlobSender::default(),
            incoming: BlobReceiver::default(),
            stream: PeerStream::default(),
            acks: AckKeeper::default(),
            backlog: 0,
            pings: 0,
            next_ping: now,
        }
    }
}

/// See the documentation of the module.
pub struct ClientSession {
    config: ClientConfig,
    now: f64,
    stage: ClientStage,
    line: Option<Connection>,
    welcome: Option<Welcome>,
    manifest: Option<Manifest>,
    lost_at: Option<f64>,
    tries: u32,
    next_try: Option<f64>,
    clock: SessionClock,
    world: WorldClock,
    /// Keeps what has come of a state over a lost connection.
    state: StateReceiver,
    contacts: Contacts,
    /// Whom the player doesn't want to hear or read.
    ignored: BTreeSet<PlayerId>,
    players: Vec<Player>,
    fleet: Fleet,
    crew: Crew,
    board: Board,
    replicas: Replicas,
    /// The vehicles whose state is here, so that they are simulated here.
    own: BTreeSet<VehicleId>,
    /// Since when vehicles are this player's by the seats without their state having come.
    awaited: Option<f64>,
    /// What the player looks from, if not from their own person.
    view: Option<DVec3>,
    checkpoint_at: f64,
    radio: Option<crate::radio::RadioSet>,
    outputs: VecDeque<ClientOutput>,
    events: Inbox<ClientEvent>,
    voices: Inbox<Voice>,
}

impl ClientSession {
    /// Begins to connect at the moment `now`.
    pub fn new(config: ClientConfig, now: f64) -> Self {
        Self {
            now,
            stage: ClientStage::Connecting,
            line: None,
            welcome: None,
            manifest: None,
            lost_at: None,
            tries: 1,
            next_try: None,
            clock: SessionClock::default(),
            world: WorldClock::default(),
            state: StateReceiver::default(),
            contacts: Contacts::default(),
            ignored: BTreeSet::new(),
            players: Vec::new(),
            fleet: Fleet::default(),
            crew: Crew::default(),
            board: Board::default(),
            replicas: Replicas::new(config.playout),
            own: BTreeSet::new(),
            awaited: None,
            view: None,
            checkpoint_at: f64::NEG_INFINITY,
            radio: None,
            outputs: VecDeque::from([ClientOutput::Connect]),
            events: Inbox::new(65_536),
            voices: Inbox::new(512),
            config,
        }
    }

    // --- the transport ---------------------------------------------------------------------------------------------

    /// The public key of the host, if it wasn't known before: it has to be told before `connected()`.
    pub fn set_host(&mut self, host: [u8; 32]) {
        self.config.host = host;
    }

    /// The connection to the host is there.
    pub fn connected(&mut self, now: f64) {
        self.set_now(now);
        if !matches!(self.stage, ClientStage::Connecting | ClientStage::Reconnecting) || self.line.is_some() {
            return;
        }
        self.line = Some(Connection::new(now));
        self.next_try = None;
        if self.stage == ClientStage::Connecting {
            self.stage = ClientStage::Asking;
        }
        let password = self
            .config
            .password
            .as_deref()
            .map(|one| password_proof(one, &self.config.host, &self.config.identity));
        self.send(ClientMessage::Hello(Hello {
            build: Line::tidy(&self.config.build),
            name: Line::tidy(&self.config.name),
            password,
            resume: self.welcome.as_ref().map(|welcome| welcome.session),
        }));
    }

    /// No connection could be made. `why`: what it means if it was the last try.
    pub fn connect_failed(&mut self, why: Ended, now: f64) {
        self.set_now(now);
        match self.stage {
            ClientStage::Connecting if self.tries >= FIRST_TRIES => self.end(why),
            ClientStage::Connecting | ClientStage::Reconnecting => self.try_again(),
            _ => {}
        }
    }

    /// The connection is gone.
    pub fn disconnected(&mut self, reason: CloseReason, now: f64) {
        self.set_now(now);
        if self.line.take().is_none() {
            return;
        }
        match reason {
            CloseReason::Lost => self.lose(),
            CloseReason::Goodbye => self.end(Ended::Refused(Refusal::Closing)),
            CloseReason::Refused => self.end(Ended::Refused(Refusal::Unavailable)),
            CloseReason::Misbehaviour => self.end(Ended::Refused(Refusal::Misbehaviour)),
            // coming back would push the other game out, which would push this one out, and so on without an end
            CloseReason::Replaced => self.end(Ended::Replaced),
        }
    }

    /// A message has come from the host.
    pub fn receive(&mut self, bytes: &[u8], now: f64) {
        self.set_now(now);
        let Some(line) = &mut self.line else {
            return;
        };
        line.heard = now;
        let first = !std::mem::replace(&mut line.greeted, true);
        let nonsense = match HostMessage::decode(bytes, first) {
            Ok(message) => self.handle(message).is_none(),
            Err(crate::wire::WireError::Version(host)) => {
                self.end(Ended::Refused(Refusal::Version {
                    host,
                    build: Line::default(),
                }));
                return;
            }
            Err(error) => {
                tracing::warn!(%error, "the host has sent something strange");
                true
            }
        };
        if nonsense {
            self.end(Ended::HostNonsense);
        }
    }

    /// A datagram has come from the host.
    pub fn receive_packet(&mut self, bytes: &[u8], now: f64) {
        self.set_now(now);
        let Some(line) = &mut self.line else {
            return;
        };
        if let Ok(packet) = Packet::decode(bytes) {
            line.heard = now;
            self.handle_packet(packet);
        }
    }

    /// The bytes of messages which haven't gone out yet.
    pub fn set_backlog(&mut self, backlog: usize) {
        if let Some(line) = &mut self.line {
            line.backlog = backlog;
        }
    }

    /// What the transport has to do next.
    pub fn next_output(&mut self) -> Option<ClientOutput> {
        self.outputs.pop_front()
    }

    /// Goes on to the moment `now`. To be called often, 50 times in a second or more.
    pub fn update(&mut self, now: f64) {
        self.set_now(now);
        let world = self.world_time();
        self.replicas.advance(world, self.clock.time());
        self.see_near();
        if self.stage == ClientStage::Reconnecting {
            let kept = self.welcome.as_ref().map_or(0.0, |welcome| welcome.kept_for);
            // the host may have noticed the loss some seconds later than this side
            if self.lost_at.is_some_and(|lost| now - lost > kept + SILENCE) {
                self.end(Ended::Lost);
                return;
            }
        }
        if self.next_try.is_some_and(|next| now >= next) {
            self.next_try = None;
            self.tries += 1;
            self.outputs.push_back(ClientOutput::Connect);
        }
        if self.line.as_ref().is_some_and(|line| now - line.heard > SILENCE) {
            self.line = None;
            self.outputs.push_back(ClientOutput::Close(CloseReason::Lost));
            self.lose();
        }
        self.do_without_state();
        self.send_all();
    }

    fn set_now(&mut self, now: f64) {
        self.now = self.now.max(now);
        self.clock.advance(self.now);
    }

    fn lose(&mut self) {
        if self.stage == ClientStage::Ended {
            return;
        }
        if self.welcome.is_none() {
            // it had never got so far
            return self.end(Ended::NoAnswer);
        }
        self.state.interrupted();
        if self.stage != ClientStage::Reconnecting {
            self.stage = ClientStage::Reconnecting;
            self.lost_at = Some(self.now);
            self.tries = 0;
            self.own.clear();
            self.awaited = None;
            self.events.add(ClientEvent::ConnectionLost);
        }
        self.try_again();
    }

    fn try_again(&mut self) {
        let wait = RETRIES[(self.tries as usize).min(RETRIES.len() - 1)];
        self.next_try = Some(self.now + wait);
    }

    fn end(&mut self, why: Ended) {
        if self.stage == ClientStage::Ended {
            return;
        }
        if self.line.take().is_some() {
            let reason = match why {
                Ended::HostNonsense => CloseReason::Misbehaviour,
                _ => CloseReason::Goodbye,
            };
            self.outputs.push_back(ClientOutput::Close(reason));
        }
        self.stage = ClientStage::Ended;
        self.next_try = None;
        self.events.add(ClientEvent::Ended(why));
    }

    fn send(&mut self, message: ClientMessage) {
        if self.line.is_some() {
            self.outputs.push_back(ClientOutput::Message(message.encode()));
        }
    }

    fn send_all(&mut self) {
        let now = self.now;
        let (world, session) = (self.world_time(), self.clock.time());
        let playing = self.stage == ClientStage::Playing;
        let Some(line) = &mut self.line else {
            return;
        };
        if now >= line.next_ping {
            line.pings += 1;
            line.next_ping = now
                + if line.pings < QUICK_PINGS {
                    PING_QUICKLY
                } else {
                    PING_EVERY
                };
            self.outputs
                .push_back(ClientOutput::Packet(Packet::Ping { sent: now }.encode()));
        }
        while line.backlog < PART_BACKLOG
            && let Some(piece) = line.outgoing.next_piece()
        {
            let message = match piece {
                BlobPiece::Begin(begin) => ClientMessage::BlobBegin(begin),
                BlobPiece::Part(part) => ClientMessage::BlobPart(part),
            };
            let bytes = message.encode();
            line.backlog += bytes.len();
            self.outputs.push_back(ClientOutput::Message(bytes));
        }
        if !playing {
            return;
        }
        let request = StreamRequest {
            now,
            world,
            session,
            peer: HOST,
            points: &[],
            backlog: line.backlog,
            round_trip: self.clock.round_trip().unwrap_or(0.1),
            limit: self.config.upload_rate,
            refresh: REFRESH,
        };
        for bytes in line.stream.take(&request, &self.board, &self.fleet) {
            self.outputs.push_back(ClientOutput::Packet(bytes));
        }
        let view = self
            .view
            .map(|view| view.to_array().map(|value| value.round() as i32));
        if let Some(ack) = line.acks.take(view) {
            self.outputs
                .push_back(ClientOutput::Packet(Packet::Ack(ack).encode()));
        }
    }

    // --- how it stands ---------------------------------------------------------------------------------------------

    /// The next thing the game has to know. All of them have to be taken in every frame.
    pub fn next_event(&mut self) -> Option<ClientEvent> {
        self.events.take()
    }

    /// The next frame of a voice which is heard here: into a `VoiceBuffer`.
    pub fn next_voice(&mut self) -> Option<Voice> {
        self.voices.take()
    }

    /// How many events were lost because the game didn't take them.
    pub fn dropped_events(&self) -> u64 {
        self.events.dropped()
    }

    /// How far the client is.
    pub fn stage(&self) -> ClientStage {
        self.stage
    }

    /// The number of this player. The host's before anything is known.
    pub fn player(&self) -> PlayerId {
        self.welcome.as_ref().map_or(HOST, |welcome| welcome.player)
    }

    /// What the host has said about the session.
    pub fn welcome(&self) -> Option<&Welcome> {
        self.welcome.as_ref()
    }

    /// How much of the state of the world has come. None as long as it isn't known how much there is.
    pub fn progress(&self) -> Option<StateProgress> {
        self.state.progress()
    }

    /// For how long nothing has come from the host, s: from two or three on the player should see that the line falters.
    pub fn silence(&self) -> Option<f64> {
        self.line.as_ref().map(|line| self.now - line.heard)
    }

    /// The time of the session, s.
    pub fn time(&self) -> f64 {
        self.clock.time()
    }

    /// Seconds there and back.
    pub fn round_trip(&self) -> Option<f64> {
        self.clock.round_trip()
    }

    /// The time of the world, s: the stamp for everything which moves.
    pub fn world_time(&self) -> f64 {
        self.world.world_at(self.clock.time())
    }

    /// How the time of the world goes.
    pub fn world_clock(&self) -> WorldClock {
        self.world
    }

    /// The players, as the host has told them.
    pub fn players(&self) -> &[Player] {
        &self.players
    }

    /// The vehicles and the consists.
    pub fn fleet(&self) -> &Fleet {
        &self.fleet
    }

    /// Who sits where.
    pub fn seats(&self) -> &[Seat] {
        self.crew.seats()
    }

    /// The newest told places and levels of everything which moves.
    pub fn board(&self) -> &Board {
        &self.board
    }

    /// The trains and people of all the other machines, as they are to be shown here.
    pub fn replicas(&self) -> &Replicas {
        &self.replicas
    }

    /// To choose how a train is shown, and to ask for its leaps.
    pub fn replicas_mut(&mut self) -> &mut Replicas {
        &mut self.replicas
    }

    /// The player whose machine simulates a vehicle: 0 for the host.
    pub fn simulator(&self, vehicle: VehicleId) -> PlayerId {
        self.crew.simulator(&self.fleet, vehicle)
    }

    /// Whether this machine simulates a vehicle: it's the player's, and its state is here.
    pub fn is_own(&self, vehicle: VehicleId) -> bool {
        self.own.contains(&vehicle)
    }

    /// The vehicles this machine simulates.
    pub fn own_vehicles(&self) -> Vec<VehicleId> {
        self.own.iter().copied().collect()
    }
}
