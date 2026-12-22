// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0): network/host_session.cpp
//! The host's side of a session, as a machine of states without sockets, threads and clocks: bytes and the time go in,
//! bytes and events come out.
//!
//! The host decides who is in and what they may do, whose a train is, and passes on what one tells to the others. What a
//! train or the world does is decided by the simulation of whoever has it: this machine has no opinion on it, but it checks
//! that the one who tells it is the one who has it.

mod api;
mod joining;
mod moving;
mod trains;
mod world;

use crate::blob::{BlobPiece, BlobReceiver, BlobSender};
use crate::bounded::{Bytes, Line, List, Text};
use crate::clock::{SessionClock, WorldClock};
use crate::content::Manifest;
use crate::crew::{Crew, HOST, Seat};
use crate::fleet::{Fleet, FleetVehicle};
use crate::message::*;
use crate::packet::{Packet, Voice};
use crate::radio::RadioSet;
use crate::rate::RateLimit;
use crate::roles::{Permission, Permissions, Role};
use crate::session::{CloseReason, ConnId, Inbox, PeerAddress, Replicas};
use crate::stream::{AckKeeper, Board, PeerStream};
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use std::collections::{BTreeMap, HashMap, VecDeque};

pub use api::{HostConfig, HostEvent, HostOutput, TrainState};
pub use joining::{Ban, JoinRequest};

/// More than this waiting to be sent to one player, and the connection is given up, bytes.
const MOST_BACKLOG: usize = 16 * 1024 * 1024;
/// Parts of large things go out while less than this waits, bytes.
const PART_BACKLOG: usize = 64 * 1024;
/// Messages kept for somebody whose world is on its way.
const MOST_HELD: usize = 50_000;
/// How often everybody is told the pings, and the clock and the weather, s.
const PLAYERS_EVERY: f64 = 2.0;
const STATE_EVERY: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Nothing but a hello may come.
    Hello,
    /// The host is asked.
    Asking {
        request: u32,
    },
    /// Let in, loads.
    Loading,
    /// Loaded, waits for the world.
    Waiting,
    /// The world of a certain moment is being packed for them; what changes after it is kept.
    Packing,
    /// ... and is on its way.
    Receiving,
    Playing,
}

struct Connection {
    peer: PeerAddress,
    stage: Stage,
    since: f64,
    /// When anything came last.
    heard: f64,
    hello: Option<Hello>,
    player: Option<PlayerId>,
    greeted: bool,
    outgoing: BlobSender,
    incoming: BlobReceiver,
    held: Vec<HostMessage>,
    stream: PeerStream,
    acks: AckKeeper,
    view: Option<DVec3>,
    backlog: usize,
    round_trip: f64,
    messages: RateLimit,
    bytes: RateLimit,
    packets: RateLimit,
}

struct Limits {
    chat: RateLimit,
    takes: RateLimit,
    orders: RateLimit,
    changes: RateLimit,
    couplings: RateLimit,
    asked: RateLimit,
    operations: RateLimit,
    signals: RateLimit,
    voices: RateLimit,
}

impl Limits {
    fn new() -> Self {
        Self {
            chat: RateLimit::new(1.0, 5.0),
            takes: RateLimit::new(1.0, 4.0),
            orders: RateLimit::new(5.0, 20.0),
            changes: RateLimit::new(100.0, 500.0),
            couplings: RateLimit::new(5.0, 60.0),
            asked: RateLimit::new(50.0, 300.0),
            operations: RateLimit::new(30.0, 100.0),
            // a second one right after the first is somebody who isn't sure, more of them stop nobody who isn't stopped already
            signals: RateLimit::new(0.2, 3.0),
            voices: RateLimit::new(60.0, 120.0),
        }
    }
}

struct Member {
    id: PlayerId,
    peer: Option<PeerAddress>,
    name: Name,
    role: Role,
    permissions: Permissions,
    muted: bool,
    conn: Option<ConnId>,
    /// Has been in the world.
    played: bool,
    lost_at: Option<f64>,
    ping: u16,
    radio: RadioSet,
    /// Controls held at the moment.
    held: Vec<Operation>,
    /// Whom the train is offered to.
    offer: Option<PlayerId>,
    checkpoint: Option<(Vec<VehicleId>, TrainState)>,
    train_guard: moving::Guard,
    walker_guard: moving::Guard,
    limits: Limits,
}

/// See the documentation of the module.
pub struct HostSession {
    config: HostConfig,
    now: f64,
    clock: SessionClock,
    world: WorldClock,
    weather: Weather,
    fleet: Fleet,
    crew: Crew,
    board: Board,
    replicas: Replicas,
    members: Vec<Member>,
    next_player: u16,
    connections: BTreeMap<ConnId, Connection>,
    outputs: VecDeque<HostOutput>,
    events: Inbox<HostEvent>,
    voices: Inbox<Voice>,
    requests: u32,
    state_limit: RateLimit,
    bans: Vec<Ban>,
    strikes: joining::Tries,
    /// The game was asked for the world and hasn't begun, or packs it.
    world_asked: bool,
    world_packing: bool,
    wanted: Vec<trains::Wanted>,
    moved: Vec<trains::Moved>,
    /// Who simulates the vehicles which aren't simulated here.
    simulators: HashMap<VehicleId, PlayerId>,
    told_seats: Vec<Seat>,
    told_players: Vec<Player>,
    players_at: f64,
    state_at: f64,
    closed: bool,
}

impl HostSession {
    /// Opens a session at the moment `now`.
    pub fn new(mut config: HostConfig, now: f64) -> Self {
        config.players = config.players.clamp(2, MAX_PLAYERS);
        let mut clock = SessionClock::default();
        clock.start(0.0, now);
        let mut session = Self {
            now,
            clock,
            world: WorldClock {
                calendar_ms: config.calendar_ms,
                ..WorldClock::default()
            },
            weather: Weather {
                visibility: 20_000.0,
                temperature: 15.0,
                ..Weather::default()
            },
            fleet: Fleet::default(),
            crew: Crew::default(),
            board: Board::default(),
            replicas: Replicas::new(config.playout),
            members: Vec::new(),
            next_player: 1,
            connections: BTreeMap::new(),
            outputs: VecDeque::new(),
            events: Inbox::new(65_536),
            voices: Inbox::new(512),
            requests: 0,
            state_limit: RateLimit::new(
                config.state_rate,
                (0.1 * config.state_rate).max(2.0 * BLOB_PART as f64),
            ),
            bans: std::mem::take(&mut config.bans),
            strikes: joining::Tries::default(),
            world_asked: false,
            world_packing: false,
            wanted: Vec::new(),
            moved: Vec::new(),
            simulators: HashMap::new(),
            told_seats: Vec::new(),
            told_players: Vec::new(),
            players_at: now,
            state_at: now,
            closed: false,
            config,
        };
        if let Some(name) = session.config.player.clone() {
            let name = session.free_name(&name, HOST);
            session
                .members
                .push(Member::new(HOST, None, name, Role::Moderator));
        }
        session
    }

    // --- the transport ---------------------------------------------------------------------------------------------

    /// Somebody has connected.
    pub fn connected(&mut self, conn: ConnId, peer: PeerAddress, now: f64) {
        self.set_now(now);
        if self.closed {
            self.outputs.push_back(HostOutput::Close {
                conn,
                reason: CloseReason::Goodbye,
            });
            return;
        }
        self.make_room_for_stranger();
        self.connections.insert(conn, Connection::new(peer, now));
    }

    /// A connection is gone. `reason`: `Goodbye` if the other side closed it on purpose.
    pub fn disconnected(&mut self, conn: ConnId, reason: CloseReason, now: f64) {
        self.set_now(now);
        let Some(connection) = self.connections.remove(&conn) else {
            return;
        };
        let Some(player) = connection.player else {
            return;
        };
        if reason == CloseReason::Goodbye {
            self.remove(player);
        } else {
            self.lose(player);
        }
    }

    /// A message has come. What can't be right closes the connection.
    pub fn receive(&mut self, conn: ConnId, bytes: &[u8], now: f64) {
        self.set_now(now);
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        connection.heard = now;
        let first = connection.stage == Stage::Hello;
        let allowed = connection.messages.take(now, 1.0) && connection.bytes.take(now, bytes.len() as f64);
        let message = match ClientMessage::decode(bytes, first) {
            Ok(message) if allowed => message,
            Err(crate::wire::WireError::Version(_)) if first => {
                let build = Line::tidy(&self.config.build);
                self.refuse(
                    conn,
                    Refusal::Version {
                        host: PROTOCOL_VERSION,
                        build,
                    },
                );
                return;
            }
            Ok(_) => return self.misbehaved(conn, "too many messages"),
            Err(error) => return self.misbehaved(conn, &error.to_string()),
        };
        if self.handle(conn, message).is_none() {
            self.misbehaved(conn, "a message out of its order");
        }
    }

    /// A datagram has come. A strange one is dropped: anything can happen to them on the way.
    pub fn receive_packet(&mut self, conn: ConnId, bytes: &[u8], now: f64) {
        self.set_now(now);
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        if !connection.packets.take(now, 1.0) || connection.stage == Stage::Hello {
            return;
        }
        if let Ok(packet) = Packet::decode(bytes) {
            connection.heard = now;
            self.handle_packet(conn, packet);
        }
    }

    /// How the line is: the bytes of messages which haven't gone out yet, and the seconds there and back.
    pub fn set_line(&mut self, conn: ConnId, backlog: usize, round_trip: Option<f64>) {
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        connection.backlog = backlog;
        if let Some(round_trip) = round_trip {
            connection.round_trip = round_trip;
        }
        let ping = (connection.round_trip * 1000.0).clamp(0.0, 60_000.0) as u16;
        if let Some(player) = connection.player
            && let Some(member) = self.member_mut(player)
        {
            member.ping = ping;
        }
        if backlog > MOST_BACKLOG {
            self.close(conn, CloseReason::Lost);
        }
    }

    /// The players who are connected.
    pub fn connections(&self) -> Vec<(ConnId, PlayerId)> {
        self.connections
            .iter()
            .filter_map(|(conn, one)| Some((*conn, one.player?)))
            .collect()
    }

    /// What the transport has to do next.
    pub fn next_output(&mut self) -> Option<HostOutput> {
        self.outputs.pop_front()
    }

    /// Goes on to the moment `now`. To be called often, 50 times in a second or more.
    pub fn update(&mut self, now: f64) {
        self.set_now(now);
        if self.closed {
            return;
        }
        self.replicas.advance(self.world.world_at(self.clock.time()));
        self.update_joining();
        self.update_wanted();
        if now - self.players_at >= PLAYERS_EVERY {
            self.publish_players(true);
        }
        if now - self.state_at >= STATE_EVERY {
            self.publish_state();
        }
        self.send_parts();
        self.send_snapshots();
    }

    fn set_now(&mut self, now: f64) {
        self.now = self.now.max(now);
        self.clock.advance(self.now);
    }

    // --- how it stands ---------------------------------------------------------------------------------------------

    /// The next thing the game has to know. All of them have to be taken in every frame.
    pub fn next_event(&mut self) -> Option<HostEvent> {
        self.events.take()
    }

    /// The next frame of a voice which is heard at the host's own place.
    pub fn next_voice(&mut self) -> Option<Voice> {
        self.voices.take()
    }

    /// How many events were lost because the game didn't take them.
    pub fn dropped_events(&self) -> u64 {
        self.events.dropped()
    }

    /// The time of the session, s.
    pub fn time(&self) -> f64 {
        self.clock.time()
    }

    /// The time of the world, s: the stamp for everything which moves.
    pub fn world_time(&self) -> f64 {
        self.world.world_at(self.clock.time())
    }

    /// How the time of the world goes.
    pub fn world_clock(&self) -> WorldClock {
        self.world
    }

    /// The weather as the host has it.
    pub fn weather(&self) -> Weather {
        self.weather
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

    /// The trains and people of the players, as they are to be shown here.
    pub fn replicas(&self) -> &Replicas {
        &self.replicas
    }

    /// To choose how a train is shown, and to ask for its leaps.
    pub fn replicas_mut(&mut self) -> &mut Replicas {
        &mut self.replicas
    }

    /// The player whose machine simulates a vehicle: 0 for this one.
    pub fn simulator(&self, vehicle: VehicleId) -> PlayerId {
        self.crew.simulator(&self.fleet, vehicle)
    }

    /// The players, as everybody sees them.
    pub fn players(&self) -> Vec<Player> {
        self.members
            .iter()
            .map(|member| Player {
                id: member.id,
                name: member.name.clone(),
                role: member.role,
                permissions: member.permissions,
                presence: self.presence(member),
                muted: member.muted,
                ping: member.ping,
            })
            .collect()
    }

    fn presence(&self, member: &Member) -> Presence {
        if member.id == HOST {
            return Presence::Playing;
        }
        match member.conn.and_then(|conn| self.connections.get(&conn)) {
            None => Presence::Away,
            Some(connection) if connection.stage == Stage::Playing => Presence::Playing,
            Some(_) => Presence::Loading,
        }
    }

    /// Ends the session: everybody is told.
    pub fn close_session(&mut self) {
        let all: Vec<ConnId> = self.connections.keys().copied().collect();
        for conn in all {
            self.send(conn, HostMessage::Refused(Refusal::Closing));
            self.outputs.push_back(HostOutput::Close {
                conn,
                reason: CloseReason::Goodbye,
            });
        }
        self.connections.clear();
        self.closed = true;
    }

    // --- sending ---------------------------------------------------------------------------------------------------

    /// To one connection, as soon as the world it's of is there.
    fn send(&mut self, conn: ConnId, message: HostMessage) {
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        let holds = matches!(connection.stage, Stage::Packing | Stage::Receiving);
        // these say nothing of the world
        let is_free = matches!(
            message,
            HostMessage::Players(_)
                | HostMessage::Chat { .. }
                | HostMessage::Refused(_)
                | HostMessage::State { .. }
                | HostMessage::BlobBegin(_)
                | HostMessage::BlobPart(_)
        );
        if holds && !is_free {
            if connection.held.len() < MOST_HELD {
                connection.held.push(message);
            } else {
                self.refuse(conn, Refusal::Unavailable);
            }
            return;
        }
        let bytes = message.encode(!connection.greeted);
        connection.greeted = true;
        self.outputs.push_back(HostOutput::Message { conn, bytes });
    }

    fn send_to(&mut self, player: PlayerId, message: HostMessage) {
        if let Some(conn) = self.member(player).and_then(|member| member.conn) {
            self.send(conn, message);
        }
    }

    /// To everybody who knows the world, or is about to. `except`: the one it came from.
    fn broadcast(&mut self, message: &HostMessage, except: Option<PlayerId>) {
        let to: Vec<ConnId> = self
            .connections
            .iter()
            .filter(|(_, one)| matches!(one.stage, Stage::Packing | Stage::Receiving | Stage::Playing))
            .filter(|(_, one)| except.is_none() || one.player != except)
            .map(|(conn, _)| *conn)
            .collect();
        for conn in to {
            self.send(conn, message.clone());
        }
    }

    /// To everybody who has been let in.
    fn broadcast_to_all(&mut self, message: &HostMessage) {
        let to: Vec<ConnId> = self
            .connections
            .iter()
            .filter(|(_, one)| one.player.is_some())
            .map(|(conn, _)| *conn)
            .collect();
        for conn in to {
            self.send(conn, message.clone());
        }
    }

    fn publish_players(&mut self, pings: bool) {
        self.players_at = self.now;
        let players = self.players();
        let quiet = |list: &[Player]| {
            list.iter()
                .map(|one| Player {
                    ping: 0,
                    ..one.clone()
                })
                .collect::<Vec<_>>()
        };
        if players == self.told_players || (!pings && quiet(&players) == quiet(&self.told_players)) {
            return;
        }
        self.told_players = players.clone();
        self.broadcast_to_all(&HostMessage::Players(List::first(players)));
    }

    fn publish_state(&mut self) {
        self.state_at = self.now;
        let state = HostMessage::State {
            world: self.world,
            weather: self.weather,
        };
        self.broadcast(&state, None);
    }

    fn publish_seats(&mut self) {
        if self.told_seats != self.crew.seats() {
            self.told_seats = self.crew.seats().to_vec();
            self.broadcast(&HostMessage::Seats(List::first(self.told_seats.clone())), None);
        }
    }

    fn send_parts(&mut self) {
        let all: Vec<ConnId> = self.connections.keys().copied().collect();
        for conn in all {
            let Some(connection) = self.connections.get_mut(&conn) else {
                continue;
            };
            let mut room = PART_BACKLOG.saturating_sub(connection.backlog);
            let mut pieces = Vec::new();
            while room > 0 {
                if connection.outgoing.is_at_world() && !self.state_limit.take(self.now, BLOB_PART as f64) {
                    break;
                }
                let Some(piece) = connection.outgoing.next_piece() else {
                    break;
                };
                room = room.saturating_sub(BLOB_PART);
                pieces.push(match piece {
                    BlobPiece::Begin(begin) => HostMessage::BlobBegin(begin),
                    BlobPiece::Part(part) => HostMessage::BlobPart(part),
                });
            }
            let arrived = connection.stage == Stage::Receiving && connection.outgoing.is_empty();
            // so that the next call doesn't take the same room again before the transport has told how the line is
            connection.backlog += pieces.len() * BLOB_PART;
            for piece in pieces {
                self.send(conn, piece);
            }
            if arrived {
                self.world_has_gone(conn);
            }
        }
    }

    // --- helpers ---------------------------------------------------------------------------------------------------

    fn member(&self, player: PlayerId) -> Option<&Member> {
        self.members.iter().find(|member| member.id == player)
    }

    fn member_mut(&mut self, player: PlayerId) -> Option<&mut Member> {
        self.members.iter_mut().find(|member| member.id == player)
    }

    fn may(&self, player: PlayerId, what: Permission) -> bool {
        self.member(player)
            .is_some_and(|member| member.permissions.has(what))
    }

    fn is_playing(&self, player: PlayerId) -> bool {
        self.member(player)
            .is_some_and(|member| self.presence(member) == Presence::Playing)
    }

    /// Asks one of the limits of a player.
    fn within(&mut self, player: PlayerId, limit: impl FnOnce(&mut Limits) -> &mut RateLimit) -> bool {
        let now = self.now;
        // the host itself presses no faster than a person either, and what its game publishes doesn't come here
        self.member_mut(player)
            .is_some_and(|member| limit(&mut member.limits).take(now, 1.0))
    }

    /// None if the message may not come in this stage.
    fn handle(&mut self, conn: ConnId, message: ClientMessage) -> Option<()> {
        let connection = self.connections.get(&conn)?;
        let stage = connection.stage;
        let playing = stage == Stage::Playing;
        // whoever has no number yet may say hello, and nothing after it
        let Some(player) = connection.player else {
            return match (stage, message) {
                (Stage::Hello, ClientMessage::Hello(hello)) => {
                    self.on_hello(conn, hello);
                    Some(())
                }
                (_, ClientMessage::Goodbye) => {
                    self.close(conn, CloseReason::Goodbye);
                    Some(())
                }
                _ => None,
            };
        };
        match message {
            ClientMessage::Hello(_) => return None,
            ClientMessage::Goodbye => self.close(conn, CloseReason::Goodbye),
            ClientMessage::Chat { scope, text } => self.on_chat(player, scope, text),
            ClientMessage::Ready(manifest) if stage == Stage::Loading => self.on_ready(conn, &manifest),
            ClientMessage::Ready(_) => return None,
            _ if !playing => return None,
            ClientMessage::TakeTrain(vehicle) => self.take(player, vehicle),
            ClientMessage::LeaveSeat(mode) => self.leave(player, mode),
            ClientMessage::OpenTrain(open) => self.set_open(player, open),
            ClientMessage::OfferTrain(to) => self.offer(player, to),
            ClientMessage::Change(change) => self.on_change(player, change),
            ClientMessage::Operate(operation) => self.operate(player, operation),
            ClientMessage::Radio(set) => self.on_radio(player, set),
            ClientMessage::RadioSignal(signal) => self.on_radio_signal(player, signal),
            ClientMessage::Moderate(wish) => self.on_moderation(player, wish),
            ClientMessage::BlobBegin(begin) => {
                if begin.kind == BlobKind::World {
                    return None;
                }
                let whole = self.connections.get_mut(&conn)?.incoming.begin(begin).ok()?;
                if let Some((kind, bytes)) = whole {
                    self.on_blob(player, kind, bytes)?;
                }
            }
            ClientMessage::BlobPart(part) => {
                let whole = self.connections.get_mut(&conn)?.incoming.part(&part).ok()?;
                if let Some((kind, bytes)) = whole {
                    self.on_blob(player, kind, bytes)?;
                }
            }
        }
        Some(())
    }
}

impl Connection {
    fn new(peer: PeerAddress, now: f64) -> Self {
        Self {
            peer,
            stage: Stage::Hello,
            since: now,
            heard: now,
            hello: None,
            player: None,
            greeted: false,
            outgoing: BlobSender::default(),
            incoming: BlobReceiver::default(),
            held: Vec::new(),
            stream: PeerStream::default(),
            acks: AckKeeper::default(),
            view: None,
            backlog: 0,
            round_trip: 0.1,
            messages: RateLimit::new(500.0, 2000.0),
            // the state of a train has to pass at once
            bytes: RateLimit::new(512.0 * 1024.0, 4.0 * 1024.0 * 1024.0),
            packets: RateLimit::new(200.0, 400.0),
        }
    }
}

impl Member {
    fn new(id: PlayerId, peer: Option<PeerAddress>, name: Name, role: Role) -> Self {
        Self {
            id,
            peer,
            name,
            role,
            permissions: role.permissions(),
            muted: false,
            conn: None,
            played: false,
            lost_at: None,
            ping: 0,
            radio: RadioSet::default(),
            held: Vec::new(),
            offer: None,
            checkpoint: None,
            train_guard: moving::Guard::default(),
            walker_guard: moving::Guard::default(),
            limits: Limits::new(),
        }
    }
}
