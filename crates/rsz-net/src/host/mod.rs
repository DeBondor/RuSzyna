// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/host_session.cpp
//! The host's side of a session, as a machine of states without sockets, threads and clocks: bytes and the time go in,
//! bytes and events come out.
//!
//! The host decides who is in and what they may do, whose a train is, and passes on what one tells to the others. What a
//! train or the world does is decided by the simulation of whoever has it: this machine has no opinion on it, but it checks
//! that the one who tells it is the one who has it.

mod api;
mod channels;
mod contacts;
mod joining;
mod limits;
mod moving;
mod trains;
mod tries;
mod watch;
mod world;

use crate::blob::{BlobPiece, BlobReceiver, BlobSender};
use crate::bounded::{Bytes, Line, List, Text};
use crate::clock::{SessionClock, WorldClock};
use crate::contact::Contacts;
use crate::content::Manifest;
use crate::crew::{Crew, HOST, Seat};
use crate::fleet::{Fleet, FleetVehicle};
use crate::message::*;
use crate::packet::{Packet, Voice};
use crate::radio::RadioSet;
use crate::rate::RateLimit;
use crate::roles::{Permission, Permissions, Role};
use crate::session::{CloseReason, ConnId, Inbox, PeerAddress, Replicas};
use crate::state::{PackedState, StateSender};
use crate::stream::{AckKeeper, Board, PeerStream};
use crate::weather::WeatherLog;
use rsz_core::glam::DVec3;
use rsz_core::{EventId, PlayerId, VehicleId};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

pub use api::{HostConfig, HostEvent, HostOutput, Route, TrainState};
pub(crate) use contacts::struck;
pub use joining::{Ban, JoinRequest};
use limits::Limits;

/// More than this waiting to be sent to one player, and the connection is given up, bytes.
const MOST_BACKLOG: usize = 16 * 1024 * 1024;
/// Parts of large things go out while less than this waits, bytes.
const PART_BACKLOG: usize = 64 * 1024;
/// The part of the rate through the relays which the state of the world gets while others behind them play.
const STATE_SHARE: f64 = 0.6;
/// Messages kept for somebody whose world is on its way.
const MOST_HELD: usize = 50_000;
/// How often everybody is told the pings, and the clock and the weather, s.
const PLAYERS_EVERY: f64 = 2.0;
const STATE_EVERY: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// Nothing but a hello may come.
    Hello,
    /// Too many wrong passwords came from places nobody knows: this one is looked at when it's their turn.
    Queued,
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
    /// They have the list of what there is, and are to say what they need.
    Offered,
    /// ... and that is on its way.
    Receiving,
    Playing,
}

impl Stage {
    /// What changes now is kept for them until the state is there.
    fn is_behind(self) -> bool {
        matches!(self, Stage::Packing | Stage::Offered | Stage::Receiving)
    }
}

struct Connection {
    peer: PeerAddress,
    stage: Stage,
    since: f64,
    /// When anything came last.
    heard: f64,
    hello: Option<Hello>,
    /// What the host was asked about them on an older connection, and when.
    request: Option<(u32, f64)>,
    player: Option<PlayerId>,
    greeted: bool,
    outgoing: BlobSender,
    /// The state of the world which was offered, and what of it is on its way.
    offered: Option<Arc<PackedState>>,
    state: Option<StateSender>,
    incoming: BlobReceiver,
    held: Vec<HostMessage>,
    stream: PeerStream,
    acks: AckKeeper,
    view: Option<DVec3>,
    backlog: usize,
    route: Route,
    round_trip: f64,
    messages: RateLimit,
    bytes: RateLimit,
    packets: RateLimit,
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
    /// The state of the world was on its way to them already: what has come is worth keeping their place for.
    offered: bool,
    lost_at: Option<f64>,
    ping: u16,
    radio: RadioSet,
    /// Controls held at the moment.
    held: Vec<Operation>,
    /// Whom the train is offered to.
    offer: Option<PlayerId>,
    /// Who may couple on to their train.
    coupling: Option<PlayerId>,
    /// The train was taken over because nothing came from them, while the connection is still there.
    away: Option<watch::Away>,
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
    weather: WeatherLog,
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
    /// The same for those behind a public relay, and behind one of ours.
    relay_limits: [RateLimit; 2],
    bans: Vec<Ban>,
    strikes: tries::Tries,
    guesses: tries::Guesses,
    restricted: VecDeque<joining::Restricted>,
    /// The keys of those who came in once more with a game begun anew, the last ones: their older game may still be there.
    begun_anew: VecDeque<[u8; 32]>,
    /// The game was asked for the world and hasn't begun, or packs it.
    world_asked: bool,
    world_packing: bool,
    wanted: Vec<trains::Wanted>,
    moved: Vec<trains::Moved>,
    /// Who simulates the vehicles which aren't simulated here.
    simulators: HashMap<VehicleId, PlayerId>,
    /// Vehicles a driver has brought back with their state a moment ago: the state of this machine isn't wanted.
    brought: Vec<(VehicleId, PlayerId, f64)>,
    contacts: Contacts,
    cases: Vec<contacts::Case>,
    case_number: u32,
    /// Events which need another permission than the others.
    event_rights: HashMap<EventId, Option<Permission>>,
    faltering: Vec<PlayerId>,
    watched_at: f64,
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
            weather: WeatherLog::default(),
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
                // a chunk of the state has to fit in
                (0.1 * config.state_rate).max(4.0 * BLOB_PART as f64),
            ),
            relay_limits: [config.relay_rate, config.own_relay_rate].map(state_of_relay),
            bans: std::mem::take(&mut config.bans),
            strikes: tries::Tries::default(),
            begun_anew: VecDeque::new(),
            guesses: tries::Guesses::default(),
            restricted: VecDeque::new(),
            world_asked: false,
            world_packing: false,
            wanted: Vec::new(),
            moved: Vec::new(),
            simulators: HashMap::new(),
            brought: Vec::new(),
            contacts: Contacts::default(),
            cases: Vec::new(),
            case_number: 0,
            event_rights: HashMap::new(),
            faltering: Vec::new(),
            watched_at: now,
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
        tracing::info!(player = player.0, ?reason, "the connection of a player is over");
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

    /// How somebody is reached: through a relay they get less, see [`HostConfig::relay_rate`].
    pub fn set_route(&mut self, conn: ConnId, route: Route) {
        if let Some(connection) = self.connections.get_mut(&conn) {
            connection.route = route;
        }
    }

    /// Those on such a way who play, and whether the state of the world is on its way to one.
    fn on_route(&self, route: Route) -> (usize, bool) {
        let all = self.connections.values().filter(|one| one.route == route);
        all.fold((0, false), |(playing, coming), one| {
            let plays = usize::from(one.stage == Stage::Playing);
            (playing + plays, coming || one.state.is_some())
        })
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
        let session = self.clock.time();
        self.replicas.advance(self.world.world_at(session), session);
        self.see_near();
        self.update_joining();
        self.watch();
        self.update_wanted();
        self.update_contacts();
        if now - self.players_at >= PLAYERS_EVERY {
            self.publish_players(true);
        }
        if now - self.state_at >= STATE_EVERY {
            self.publish_clock();
            self.board.expire_pieces(now);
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

    /// What the session was opened with, and what has been changed since.
    pub fn config(&self) -> &HostConfig {
        &self.config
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

    /// The public key of the game of a player: by it they are known again. None for the host's own player, and for nobody.
    pub fn identity(&self, player: PlayerId) -> Option<[u8; 32]> {
        Some(self.member(player)?.peer?.identity)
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
            Some(connection) if connection.stage == Stage::Playing => {
                if self.now - connection.heard > watch::FALTERING || member.away.is_some() {
                    Presence::Faltering
                } else {
                    Presence::Playing
                }
            }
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
        let holds = connection.stage.is_behind();
        // these say nothing of the world
        let is_free = matches!(
            message,
            HostMessage::Players(_)
                | HostMessage::Chat { .. }
                | HostMessage::Refused(_)
                | HostMessage::Clock(_)
                | HostMessage::StateOffer(_)
                | HostMessage::StatePart(_)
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
            .filter(|(_, one)| one.stage.is_behind() || one.stage == Stage::Playing)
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

    fn publish_clock(&mut self) {
        self.state_at = self.now;
        self.broadcast(&HostMessage::Clock(self.world), None);
    }

    fn publish_seats(&mut self) {
        if self.told_seats != self.crew.seats() {
            self.told_seats = self.crew.seats().to_vec();
            self.broadcast(&HostMessage::Seats(List::first(self.told_seats.clone())), None);
        }
    }

    fn send_parts(&mut self) {
        for (place, route) in [Route::Public, Route::Own].into_iter().enumerate() {
            let (playing, _) = self.on_route(route);
            let share = if playing > 0 { STATE_SHARE } else { 1.0 };
            let rate = share * self.config.rate_of(route);
            self.relay_limits[place].set(rate, state_burst(rate));
        }
        let all: Vec<ConnId> = self.connections.keys().copied().collect();
        for conn in all {
            let Some(connection) = self.connections.get_mut(&conn) else {
                continue;
            };
            let mut room = PART_BACKLOG.saturating_sub(connection.backlog);
            let mut pieces = Vec::new();
            while room > 0 {
                // the state of a train doesn't wait for that of the world; both at once are never on their way to somebody
                let (piece, size) = if let Some(piece) = connection.outgoing.next_piece() {
                    match piece {
                        BlobPiece::Begin(begin) => (HostMessage::BlobBegin(begin), 100),
                        BlobPiece::Part(part) => {
                            let size = part.len();
                            (HostMessage::BlobPart(part), size)
                        }
                    }
                } else if let Some(state) = &mut connection.state
                    && let Some(size) = state.next_size()
                    && match connection.route {
                        Route::Straight => &mut self.state_limit,
                        Route::Public => &mut self.relay_limits[0],
                        Route::Own => &mut self.relay_limits[1],
                    }
                    .take(self.now, size as f64)
                    && let Some(part) = state.next_part()
                {
                    (HostMessage::StatePart(part), size)
                } else {
                    break;
                };
                room = room.saturating_sub(size);
                // so that the next call doesn't take the same room again before the transport has told how the line is
                connection.backlog += size;
                pieces.push(piece);
            }
            let arrived = connection.stage == Stage::Receiving
                && connection.state.as_ref().is_none_or(StateSender::is_done);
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
            .is_some_and(|member| matches!(self.presence(member), Presence::Playing | Presence::Faltering))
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
            ClientMessage::StateWanted(ranges) => self.on_state_wanted(conn, &ranges)?,
            // whoever comes back says at once how their radio is set
            ClientMessage::Radio(set) => self.on_radio(player, set),
            _ if !playing => return None,
            ClientMessage::TakeTrain(vehicle) => self.take(player, vehicle),
            ClientMessage::LeaveSeat(mode) => self.leave(player, mode),
            ClientMessage::OpenTrain(open) => self.set_open(player, open),
            ClientMessage::OfferTrain(to) => self.offer(player, to),
            ClientMessage::Change(change) => self.on_change(player, change),
            ClientMessage::Operate(operation) => self.operate(player, operation),
            ClientMessage::RadioSignal(signal) => self.on_radio_signal(player, signal),
            ClientMessage::Moderate(wish) => self.on_moderation(player, wish),
            ClientMessage::AllowCoupling(to) => self.allow(player, to),
            ClientMessage::Contact(contact) => self.on_contact(player, contact),
            ClientMessage::Note { channel, data } => self.on_note(player, channel, data),
            ClientMessage::AskWeather => self.on_ask_weather(conn, player),
            ClientMessage::BlobBegin(begin) => {
                // the parts count as they come: what they grow by when they are unpacked is work and memory as well
                let grows = begin.whole.saturating_sub(begin.size);
                let now = self.now;
                if !self.connections.get_mut(&conn)?.bytes.take(now, f64::from(grows)) {
                    self.misbehaved(conn, "too much to unpack");
                    return Some(());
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

/// The state of the world goes out in chunks: one of them has to fit in.
fn state_burst(rate: f64) -> f64 {
    (0.1 * rate).max(crate::state::MOST_CHUNK as f64)
}

fn state_of_relay(rate: f64) -> RateLimit {
    RateLimit::new(rate, state_burst(rate))
}

impl Connection {
    fn new(peer: PeerAddress, now: f64) -> Self {
        Self {
            peer,
            stage: Stage::Hello,
            since: now,
            heard: now,
            hello: None,
            request: None,
            player: None,
            greeted: false,
            outgoing: BlobSender::default(),
            offered: None,
            state: None,
            incoming: BlobReceiver::default(),
            held: Vec::new(),
            stream: PeerStream::default(),
            acks: AckKeeper::default(),
            view: None,
            backlog: 0,
            route: Route::Straight,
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
            offered: false,
            lost_at: None,
            ping: 0,
            radio: RadioSet::default(),
            held: Vec::new(),
            offer: None,
            coupling: None,
            away: None,
            checkpoint: None,
            train_guard: moving::Guard::default(),
            walker_guard: moving::Guard::default(),
            limits: Limits::new(),
        }
    }
}
