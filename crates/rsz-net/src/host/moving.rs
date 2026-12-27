// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/host_session.cpp (snapshots, plausibility, voices)
//! What moves, and what is said: everything which comes and goes in datagrams.

use super::*;
use crate::packet::{Levels, Record, TrainMotion, VoiceWay, WalkerMotion};
use crate::radio::{RadioKind, RadioSet};
use crate::session::{player_of, walker_of};
use crate::stream::StreamRequest;
use rsz_core::{Frame, WalkerId};

/// Reports from further in the past or in the future than this aren't taken, s of the session.
const LATE: f64 = 10.0;
const EARLY: f64 = 1.0;
/// Nobody walks or runs faster, m/s, and nobody is further from the middle of the vehicle they are in, m.
const WALKER_SPEED: f64 = 12.0;
const IN_VEHICLE: f64 = 60.0;
/// Something which can't have moved like that is taken for true after all when it's told for so long, s ...
const INSISTS: f64 = 1.0;
/// ... but for this long nothing is believed which depends on where it is, s.
const DOUBTED: f64 = 10.0;
/// Things which stand are told again after this time, s, in case the other side couldn't make anything of them the first time.
const REFRESH: f64 = 20.0;
/// How far a voice carries through the air, and a written word to those who stand near, m.
pub(super) const VOICE_NEAR: f64 = 60.0;
/// Told of a voice by the radio somewhat further than it reaches: the last bit of it is noise which the listener's machine makes.
const RADIO_SPARE: f64 = 500.0;

/// Watches whether something can have moved as it's told.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Guard {
    known: Option<(f64, DVec3)>,
    refused_since: Option<f64>,
    jumped: Option<f64>,
}

impl Guard {
    /// `reach`: how far it can have come since it was known. False if it isn't to be believed.
    fn accepts(&mut self, time: f64, place: DVec3, reach: impl Fn(f64) -> f64, now: f64) -> bool {
        let fits = self
            .known
            .is_none_or(|(then, was)| was.distance(place) <= reach((time - then).max(0.0)));
        if !fits {
            let since = *self.refused_since.get_or_insert(now);
            if now - since < INSISTS {
                return false;
            }
            self.jumped = Some(now);
        }
        self.refused_since = None;
        self.known = Some((time, place));
        true
    }

    /// Begins anew from a place which is known.
    pub(super) fn start(&mut self, known: Option<(f64, DVec3)>) {
        *self = Self {
            known,
            jumped: self.jumped,
            refused_since: None,
        };
    }

    pub(super) fn is_doubted(&self, now: f64) -> bool {
        self.refused_since.is_some() || self.jumped.is_some_and(|jumped| now - jumped < DOUBTED)
    }
}

impl HostSession {
    pub(super) fn handle_packet(&mut self, conn: ConnId, packet: Packet) {
        let session = self.clock.time();
        let Some(connection) = self.connections.get_mut(&conn) else {
            return;
        };
        // whoever still waits to be let in hears by it that the host is there
        if let Packet::Ping { sent } = packet {
            let bytes = Packet::Pong { sent, session }.encode();
            self.outputs.push_back(HostOutput::Packet { conn, bytes });
            return;
        }
        let Some(player) = connection.player else {
            return;
        };
        let is_playing = connection.stage == Stage::Playing;
        match packet {
            Packet::Ack(ack) => {
                connection.stream.acknowledge(&ack);
                connection.view = ack.view.map(|view| DVec3::from_array(view.map(f64::from)));
            }
            Packet::Snapshot(snapshot) if is_playing => {
                if !connection.acks.came(snapshot.number) {
                    return;
                }
                for record in snapshot.records {
                    self.on_record(player, record);
                }
            }
            Packet::Voice(voice) if is_playing => {
                if self.within(player, |limits| &mut limits.voices) {
                    self.relay_voice(player, voice);
                }
            }
            Packet::Snapshot(_) | Packet::Voice(_) | Packet::Ping { .. } | Packet::Pong { .. } => {}
        }
    }

    fn on_record(&mut self, player: PlayerId, record: Record) {
        let (world, session) = (self.world_time(), self.clock.time());
        let speed = self.world.rate().max(1.0);
        let is_timely = if matches!(record, Record::Walker(_)) {
            (session - LATE..=session + EARLY).contains(&record.time())
        } else {
            (world - LATE * speed..=world + EARLY * speed).contains(&record.time())
        };
        if !is_timely {
            return;
        }
        match record {
            Record::Train(motion) => self.on_train(player, motion, world),
            Record::Levels(Levels {
                vehicle,
                time,
                values,
            }) => {
                if self.simulator(vehicle) == player {
                    self.board.set_levels(vehicle, time, &values, player);
                }
            }
            Record::Walker(motion) => self.on_walker(player, motion, session),
            // the host alone tells of those
            Record::Piece(_) => {}
        }
    }

    fn on_train(&mut self, player: PlayerId, motion: TrainMotion, world: f64) {
        // right after a coupling the machines don't agree yet on who has what: that isn't bad will
        if self.fleet.train_of(motion.train) != Some(motion.train) || self.simulator(motion.train) != player {
            return;
        }
        let known = self.board.train(motion.train).copied();
        if known.is_some_and(|known| motion.time <= known.time - LATE) {
            return;
        }
        let now = self.now;
        let faster = known
            .map_or(0.0, |known| known.speed.abs())
            .max(motion.speed.abs());
        let Some(member) = self.member_mut(player) else {
            return;
        };
        let reach = |passed: f64| 50.0 + (1.2 * faster + 5.0) * passed;
        if !member
            .train_guard
            .accepts(motion.time, motion.position, reach, now)
        {
            return;
        }
        self.board.set_train(motion, player);
        self.replicas.train_came(motion, world);
    }

    fn on_walker(&mut self, player: PlayerId, motion: WalkerMotion, session: f64) {
        let now = self.now;
        if player_of(motion.walker) != Some(player) {
            return;
        }
        let place = match motion.frame {
            Frame::World => Some(motion.position),
            Frame::Vehicle(vehicle) => {
                if self.fleet.get(vehicle).is_none() || motion.position.length() > IN_VEHICLE {
                    return;
                }
                self.board.place_of_vehicle(&self.fleet, vehicle)
            }
        };
        if let Some(place) = place {
            // where a vehicle is, is only known by the reference vehicle of its train; and who rides goes as fast as it does
            let slack = match motion.frame {
                Frame::World => 60.0,
                Frame::Vehicle(vehicle) => 60.0 + self.fleet.length(vehicle),
            };
            let was_riding = self
                .board
                .walker(motion.walker)
                .and_then(|known| match known.frame {
                    Frame::Vehicle(vehicle) => Some((self.fleet.length(vehicle), self.speed_of(vehicle))),
                    Frame::World => None,
                });
            let speed = match motion.frame {
                Frame::Vehicle(vehicle) => self.speed_of(vehicle),
                Frame::World => 0.0,
            };
            let (length, rode) = was_riding.unwrap_or_default();
            // who rides goes with the time of the world, which may be faster than that of the session
            let fastest = WALKER_SPEED + 1.5 * speed.max(rode) * self.world.rate().max(1.0);
            let Some(member) = self.member_mut(player) else {
                return;
            };
            if !member.walker_guard.accepts(
                motion.time,
                place,
                |passed| slack + length + fastest * passed,
                now,
            ) {
                return;
            }
        }
        self.board.set_walker(motion, player);
        self.replicas.walker_came(motion, session);
    }

    pub(super) fn speed_of(&self, vehicle: VehicleId) -> f64 {
        self.fleet
            .train_of(vehicle)
            .and_then(|train| self.board.train(train))
            .map_or(0.0, |motion| motion.speed.abs())
    }

    // --- what the host's own machine tells --------------------------------------------------------------------------

    /// How a train moves which is simulated here. To be told in every step of the simulation, or some twenty times in a second; what of
    /// it goes to whom is decided here. The time is that of `world_time()`. False if somebody else simulates it, or if it isn't
    /// named by its reference vehicle.
    pub fn report_train(&mut self, motion: TrainMotion) -> bool {
        let is_own =
            self.fleet.train_of(motion.train) == Some(motion.train) && self.simulator(motion.train) == HOST;
        if is_own {
            self.replicas.forget_train(motion.train);
            self.board.set_train(motion, HOST);
        }
        is_own
    }

    /// Values of a vehicle which is simulated here and which change bit by bit: pressures, currents, the throttle. What the numbers
    /// mean is known to the simulation alone.
    pub fn report_levels(&mut self, vehicle: VehicleId, values: &[(u8, i32)]) -> bool {
        let is_own = self.fleet.get(vehicle).is_some() && self.simulator(vehicle) == HOST;
        if is_own {
            self.board.set_levels(vehicle, self.world_time(), values, HOST);
        }
        is_own
    }

    /// The host's own person, or one of those nobody plays (`WalkerId`s above 65535). The time is filled in here: they walk while the
    /// world stands, too.
    pub fn report_walker(&mut self, motion: WalkerMotion) -> bool {
        let is_own = player_of(motion.walker).is_none_or(|player| player == HOST);
        if is_own {
            let time = self.clock.time();
            self.board.set_walker(WalkerMotion { time, ..motion }, HOST);
        }
        is_own
    }

    /// A person of the host isn't there any more.
    pub fn remove_walker(&mut self, walker: WalkerId) {
        if player_of(walker).is_none_or(|player| player == HOST) {
            self.board.remove_walker(walker);
        }
    }

    // --- sending ---------------------------------------------------------------------------------------------------

    pub(super) fn send_snapshots(&mut self) {
        let playing: Vec<(ConnId, PlayerId)> = self
            .connections
            .iter()
            .filter(|(_, one)| one.stage == Stage::Playing)
            .filter_map(|(conn, one)| Some((*conn, one.player?)))
            .collect();
        let limit = self
            .config
            .player_rate
            .min(self.config.upload_rate / playing.len().max(1) as f64);
        let through = |route| {
            let (behind, is_coming) = self.on_route(route);
            let share = if is_coming { 1.0 - STATE_SHARE } else { 1.0 };
            limit.min(share * self.config.rate_of(route) / behind.max(1) as f64)
        };
        let (public_limit, own_limit) = (through(Route::Public), through(Route::Own));
        let (world, session) = (self.world_time(), self.clock.time());
        for (conn, player) in playing {
            let mut points: Vec<DVec3> = [self.place_of(player), self.place_of_seat(player)]
                .into_iter()
                .flatten()
                .collect();
            let Some(connection) = self.connections.get_mut(&conn) else {
                continue;
            };
            points.extend(connection.view);
            let request = StreamRequest {
                now: self.now,
                world,
                session,
                peer: player,
                points: &points,
                backlog: connection.backlog,
                round_trip: connection.round_trip,
                limit: match connection.route {
                    Route::Straight => limit,
                    Route::Public => public_limit,
                    Route::Own => own_limit,
                },
                refresh: REFRESH,
            };
            for bytes in connection.stream.take(&request, &self.board, &self.fleet) {
                self.outputs.push_back(HostOutput::Packet { conn, bytes });
            }
            if let Some(ack) = connection.acks.take(None) {
                self.outputs.push_back(HostOutput::Packet {
                    conn,
                    bytes: Packet::Ack(ack).encode(),
                });
            }
        }
    }

    /// Where the person of a player is.
    pub(super) fn place_of(&self, player: PlayerId) -> Option<DVec3> {
        self.board
            .place_of_walker(&self.fleet, walker_of(player))
            .or_else(|| self.place_of_seat(player))
    }

    fn place_of_seat(&self, player: PlayerId) -> Option<DVec3> {
        self.board
            .place_of_vehicle(&self.fleet, self.crew.seat_of(player)?.vehicle)
    }

    /// Whether the person of a player is aboard the train of a vehicle or right beside it.
    pub(super) fn is_at(&self, player: PlayerId, vehicle: VehicleId) -> bool {
        if self.crew.is_aboard(&self.fleet, player, vehicle) {
            return true;
        }
        let walker = walker_of(player);
        match self.board.walker(walker).map(|motion| motion.frame) {
            None => false,
            Some(Frame::Vehicle(own)) if self.fleet.are_together(own, vehicle) => true,
            Some(_) => {
                let places = (
                    self.board.place_of_walker(&self.fleet, walker),
                    self.board.place_of_vehicle(&self.fleet, vehicle),
                );
                matches!(places, (Some(own), Some(place)) if own.distance(place) <= self.fleet.length(vehicle) + 30.0)
            }
        }
    }

    // --- voices and the radio --------------------------------------------------------------------------------------

    pub(super) fn on_radio(&mut self, player: PlayerId, set: RadioSet) {
        if !self.within(player, |limits| &mut limits.orders) {
            return;
        }
        self.set_radio_of(player, set);
    }

    fn set_radio_of(&mut self, player: PlayerId, set: RadioSet) {
        let may_have = set.kind != RadioKind::Station || self.may(player, Permission::Station);
        if let Some(member) = self.member_mut(player)
            && may_have
            && (!set.on || crate::radio::CHANNELS.contains(&set.channel))
        {
            member.radio = set;
        }
    }

    /// Switches the radio of the host's own player.
    pub fn set_radio(&mut self, set: RadioSet) {
        self.set_radio_of(HOST, set);
    }

    /// The set of a player which is on, and where it is. None if it can't be used.
    fn radio_of(&self, player: PlayerId) -> Option<(RadioSet, DVec3)> {
        let set = self.member(player)?.radio;
        let place = match set.kind {
            RadioKind::Cab => self.place_of_seat(player),
            RadioKind::Handheld | RadioKind::Station => self.place_of(player),
        };
        Some((set, place?)).filter(|(set, _)| set.on)
    }

    /// Everybody else who hears this player's radio, and how far away it is for them.
    pub(super) fn listeners(&self, player: PlayerId) -> Vec<(PlayerId, f64)> {
        let Some((own, place)) = self.radio_of(player) else {
            return Vec::new();
        };
        self.audience(player, |other| {
            let (set, there) = self.radio_of(other)?;
            let distance = place.distance(there);
            let reach = own.kind.reach_to(set.kind).lost + RADIO_SPARE;
            (set.channel == own.channel && distance <= reach).then_some(distance)
        })
    }

    /// Everybody else who stands within so many metres.
    pub(super) fn neighbours(&self, player: PlayerId, reach: f64) -> Vec<(PlayerId, f64)> {
        let Some(place) = self.place_of(player) else {
            return Vec::new();
        };
        self.audience(player, |other| {
            Some(place.distance(self.place_of(other)?)).filter(|distance| *distance <= reach)
        })
    }

    /// The vehicle a player is in: as a person, or else by the seat.
    fn vehicle_of(&self, player: PlayerId) -> Option<VehicleId> {
        match self.board.walker(walker_of(player)).map(|motion| motion.frame) {
            Some(Frame::Vehicle(vehicle)) => Some(vehicle),
            Some(Frame::World) => None,
            None => self.crew.seat_of(player).map(|seat| seat.vehicle),
        }
    }

    /// Everybody else aboard the same train, wherever in it.
    fn fellow_travellers(&self, player: PlayerId) -> Vec<(PlayerId, f64)> {
        let Some(vehicle) = self.vehicle_of(player) else {
            return Vec::new();
        };
        self.audience(player, |other| {
            let is_aboard = self.fleet.are_together(self.vehicle_of(other)?, vehicle);
            is_aboard.then_some(0.0)
        })
    }

    fn audience(&self, player: PlayerId, distance: impl Fn(PlayerId) -> Option<f64>) -> Vec<(PlayerId, f64)> {
        self.members
            .iter()
            .filter(|member| member.id != player && self.is_playing(member.id))
            .filter_map(|member| Some((member.id, distance(member.id)?)))
            .collect()
    }

    fn relay_voice(&mut self, player: PlayerId, mut voice: Voice) {
        if self
            .member(player)
            .is_none_or(|member| member.muted || !member.permissions.has(Permission::Voice))
        {
            return;
        }
        let to = match voice.way {
            VoiceWay::Near => self.neighbours(player, VOICE_NEAR),
            VoiceWay::Train => self.fellow_travellers(player),
            VoiceWay::Radio { channel } => {
                if self
                    .radio_of(player)
                    .is_none_or(|(set, _)| set.channel != channel)
                {
                    return;
                }
                self.listeners(player)
            }
        };
        voice.from = player;
        for (listener, distance) in to {
            voice.distance = distance as u32;
            if listener == HOST {
                self.voices.add(voice.clone());
            } else if let Some(conn) = self.member(listener).and_then(|member| member.conn) {
                self.outputs.push_back(HostOutput::Packet {
                    conn,
                    bytes: Packet::Voice(voice.clone()).encode(),
                });
            }
        }
    }

    /// A frame of what the host's own player says. `from` and `distance` are filled in here.
    pub fn speak(&mut self, voice: Voice) {
        self.relay_voice(HOST, voice);
    }

    pub(super) fn on_radio_signal(&mut self, player: PlayerId, signal: RadioSignal) {
        if !self.within(player, |limits| &mut limits.signals) {
            return;
        }
        let now = self.now;
        let Some(((set, place), member)) = self.radio_of(player).zip(self.member(player)) else {
            return;
        };
        // a set in the hand can't send a radio-stop, and whoever has just turned up from nowhere doesn't stop the traffic here
        if signal == RadioSignal::Stop
            && (set.kind == RadioKind::Handheld || member.train_guard.is_doubted(now))
        {
            return;
        }
        if member.muted && signal != RadioSignal::Stop {
            return;
        }
        for (listener, distance) in self.listeners(player) {
            let distance = distance as u32;
            self.send_to(
                listener,
                HostMessage::RadioSignal {
                    from: player,
                    channel: set.channel,
                    distance,
                    signal,
                },
            );
        }
        self.events.add(HostEvent::RadioSignal {
            from: player,
            channel: set.channel,
            signal,
            place: Some(place),
        });
    }

    /// Sends a signal by the radio of the host's own player, or of a train nobody plays: then from `place` and as from the host.
    pub fn send_radio_signal(&mut self, channel: u8, kind: RadioKind, place: DVec3, signal: RadioSignal) {
        let to = self.audience(HOST, |other| {
            let (set, there) = self.radio_of(other)?;
            let distance = place.distance(there);
            (set.channel == channel && distance <= kind.reach_to(set.kind).lost + RADIO_SPARE)
                .then_some(distance)
        });
        for (listener, distance) in to {
            let distance = distance as u32;
            self.send_to(
                listener,
                HostMessage::RadioSignal {
                    from: HOST,
                    channel,
                    distance,
                    signal,
                },
            );
        }
    }

    pub(super) fn on_chat(&mut self, player: PlayerId, scope: ChatScope, text: ChatText) {
        if text.is_empty() || !self.within(player, |limits| &mut limits.chat) {
            return;
        }
        if self
            .member(player)
            .is_none_or(|member| member.muted || !member.permissions.has(Permission::Chat))
        {
            return;
        }
        self.relay_chat(player, scope, text);
    }

    fn relay_chat(&mut self, player: PlayerId, scope: ChatScope, text: ChatText) {
        let to: Vec<PlayerId> = match scope {
            ChatScope::Everybody => self
                .members
                .iter()
                .filter(|member| member.id != player)
                .map(|member| member.id)
                .collect(),
            ChatScope::Crew => {
                let vehicle = self.crew.seat_of(player).map(|seat| seat.vehicle);
                let aboard = vehicle
                    .map(|vehicle| self.crew.aboard(&self.fleet, vehicle))
                    .unwrap_or_default();
                aboard
                    .iter()
                    .map(|seat| seat.player)
                    .filter(|other| *other != player)
                    .collect()
            }
            ChatScope::Near => self
                .neighbours(player, VOICE_NEAR)
                .into_iter()
                .map(|(other, _)| other)
                .collect(),
            ChatScope::Radio => self
                .listeners(player)
                .into_iter()
                .map(|(other, _)| other)
                .collect(),
        };
        // the one who wrote it gets it too: then they know that it went out
        for other in to.into_iter().chain([player]) {
            if other == HOST {
                self.events.add(HostEvent::Chat {
                    from: player,
                    scope,
                    text: text.clone(),
                });
            } else {
                self.send_to(
                    other,
                    HostMessage::Chat {
                        from: player,
                        scope,
                        text: text.clone(),
                    },
                );
            }
        }
    }

    /// Something the host's own player writes, or a server without one.
    pub fn say(&mut self, scope: ChatScope, text: &str) {
        let text: ChatText = Line::tidy(text);
        if !text.is_empty() {
            self.relay_chat(HOST, scope, text);
        }
    }
}
