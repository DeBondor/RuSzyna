// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): network/client_session.cpp (the multiplayer branch: what the host says)
//! What comes from the host.

use super::*;
use crate::bounded::List;
use crate::packet::Record;
use crate::session::player_of;
use std::collections::BTreeMap;

/// The state of a train which has become the player's has to come within this time, s.
const STATE_WITHIN: f64 = 8.0;

impl ClientSession {
    /// None if the host may not say this now.
    pub(super) fn handle(&mut self, message: HostMessage) -> Option<()> {
        // the first word is one of these three
        if !self.is_in() {
            match message {
                HostMessage::Pending if self.stage == ClientStage::Asking => {
                    self.events.add(ClientEvent::Asking)
                }
                HostMessage::Refused(refusal) => self.end(Ended::Refused(refusal)),
                HostMessage::Welcome(welcome) => self.on_welcome(*welcome),
                _ => return None,
            }
            return Some(());
        }
        match message {
            HostMessage::Pending | HostMessage::Welcome(_) => return None,
            HostMessage::Refused(refusal) => self.end(Ended::Refused(refusal)),
            HostMessage::Players(players) => {
                self.players = players.into_vec();
                let gone: Vec<_> = self
                    .replicas
                    .walkers()
                    .filter_map(|(walker, _)| Some((walker, player_of(walker)?)))
                    .filter(|(_, player)| {
                        !self
                            .players
                            .iter()
                            .any(|one| one.id == *player && one.presence != Presence::Away)
                    })
                    .map(|(walker, _)| walker)
                    .collect();
                for walker in gone {
                    self.replicas.forget_walker(walker);
                    self.board.remove_walker(walker);
                }
                self.events.add(ClientEvent::Players);
            }
            HostMessage::Fleet { first, vehicles } => {
                if first {
                    self.fleet.replace(vehicles.into_vec());
                } else {
                    self.fleet.extend(vehicles.into_vec());
                }
                // the seats come right after the last ones
            }
            HostMessage::Seats(seats) => {
                self.crew.adopt(seats.into_vec());
                self.settle();
            }
            HostMessage::TakeAnswer { vehicle, result } => {
                self.events.add(ClientEvent::SeatAnswer { vehicle, result });
            }
            HostMessage::HandOver { vehicle, to } => self.events.add(ClientEvent::HandOver { vehicle, to }),
            HostMessage::Offered { vehicle, by } => self.events.add(ClientEvent::Offered { vehicle, by }),
            HostMessage::Change { by, change } => self.on_change(by, change),
            HostMessage::Operate { by, operation } => self.events.add(ClientEvent::Operate { by, operation }),
            HostMessage::Clock(world) => self.world = world,
            HostMessage::Weather(news) => self.events.add(ClientEvent::Weather(news)),
            HostMessage::Note { channel, data } => self.on_note(channel, data),
            HostMessage::StateOffer(offer) => self.on_offer(offer)?,
            HostMessage::StatePart(part) => self.on_part(part)?,
            HostMessage::OrderRefused { change, why } => {
                self.events.add(ClientEvent::OrderRefused { change, why });
            }
            HostMessage::CouplingAsked { by, vehicle, other } => {
                self.events.add(ClientEvent::CouplingAsked { by, vehicle, other });
            }
            HostMessage::Struck { verdict, felt } => self.on_struck(verdict, felt),
            HostMessage::Chat { from, scope, text } => {
                if !self.ignores(from) {
                    self.events.add(ClientEvent::Chat { from, scope, text });
                }
            }
            HostMessage::RadioSignal {
                from,
                channel,
                distance,
                signal,
            } => {
                self.events.add(ClientEvent::RadioSignal {
                    from,
                    channel,
                    distance,
                    signal,
                });
            }
            HostMessage::BlobBegin(begin) => {
                let whole = self.line.as_mut()?.incoming.begin(begin).ok()?;
                if let Some((kind, bytes)) = whole {
                    self.on_blob(kind, bytes)?;
                }
            }
            HostMessage::BlobPart(part) => {
                let whole = self.line.as_mut()?.incoming.part(&part).ok()?;
                if let Some((kind, bytes)) = whole {
                    self.on_blob(kind, bytes)?;
                }
            }
        }
        Some(())
    }

    /// The host has let us in on this connection.
    fn is_in(&self) -> bool {
        matches!(
            self.stage,
            ClientStage::Loading | ClientStage::Receiving | ClientStage::Playing
        )
    }

    fn on_welcome(&mut self, welcome: Welcome) {
        self.clock.start(welcome.time, self.now);
        self.world = welcome.world;
        self.lost_at = None;
        self.tries = 0;
        let known = self.welcome.replace(welcome.clone());
        let Some(known) = known else {
            self.stage = ClientStage::Loading;
            self.events.add(ClientEvent::Welcome(Box::new(welcome)));
            return;
        };
        if known.session != welcome.session {
            return self.end(Ended::AnotherSession);
        }
        self.stage = ClientStage::Loading;
        self.events.add(ClientEvent::Returned {
            player: welcome.player,
            kept: welcome.returned,
        });
        // the scenery is loaded already, or the game is still at it
        if let Some(manifest) = self.manifest.clone() {
            self.ready(manifest);
        }
        if let Some(radio) = self.radio {
            self.send(ClientMessage::Radio(radio));
        }
    }

    fn on_change(&mut self, by: PlayerId, change: WorldChange) {
        let mut trains_changed = false;
        match &change {
            WorldChange::Coupling(coupling) => {
                if !self.fleet.couple(coupling) && by != HOST {
                    tracing::warn!(?coupling, "a coupling which doesn't fit");
                }
                trains_changed = true;
            }
            WorldChange::Added { vehicle, .. } => {
                self.fleet.extend([vehicle.clone()]);
                trains_changed = true;
            }
            WorldChange::Removed { vehicle } => {
                self.fleet.remove(*vehicle);
                self.crew.drop_homeless(&self.fleet);
                trains_changed = true;
            }
            _ => {}
        }
        if trains_changed {
            self.settle();
        }
        // what the own simulation has done comes back only to be entered in its order
        if by != self.player() {
            self.events.add(ClientEvent::Changed { by, change });
        }
    }

    fn on_blob(&mut self, kind: BlobKind, state: Vec<u8>) -> Option<()> {
        match kind {
            BlobKind::TrainGranted { vehicles, at, motion } => {
                let (own, others): (Vec<VehicleId>, Vec<VehicleId>) = vehicles
                    .into_vec()
                    .into_iter()
                    .filter(|vehicle| self.fleet.get(*vehicle).is_some() && !self.own.contains(vehicle))
                    .partition(|vehicle| self.is_players(*vehicle));
                // what has gone on to somebody else before it came: they wait for it now
                if !others.is_empty()
                    && let Some(line) = &mut self.line
                {
                    let kind = BlobKind::TrainHanded {
                        vehicles: List::first(others),
                        at,
                    };
                    line.outgoing.add(kind, &state);
                }
                if !own.is_empty() {
                    self.begin_with(own, at, motion.map(TrainMotion::from), state);
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Whether a vehicle is this player's by the seats.
    fn is_players(&self, vehicle: VehicleId) -> bool {
        self.player() != HOST && self.simulator(vehicle) == self.player()
    }

    /// From now on these vehicles are simulated here.
    fn begin_with(&mut self, vehicles: Vec<VehicleId>, at: f64, motion: Option<TrainMotion>, state: Vec<u8>) {
        for vehicle in &vehicles {
            self.own.insert(*vehicle);
            self.replicas.forget_train(*vehicle);
        }
        self.awaited = None;
        self.events.add(ClientEvent::TrainGranted {
            vehicles,
            at,
            motion,
            state,
        });
        self.settle();
    }

    /// The one who had the state of vehicles is gone, and it doesn't come any more: then it goes on without one.
    pub(super) fn do_without_state(&mut self) {
        let is_coming = self.line.as_ref().is_some_and(|line| line.incoming.is_busy());
        if is_coming || self.awaited.is_none_or(|since| self.now - since < STATE_WITHIN) {
            return;
        }
        let missing = self.missing();
        let motion = missing
            .first()
            .and_then(|one| self.board.train(self.fleet.train_of(*one)?))
            .copied();
        let at = self.world_time();
        if !missing.is_empty() {
            self.begin_with(missing, at, motion, Vec::new());
        }
    }

    /// The vehicles which are this player's by the seats, but whose state isn't here.
    fn missing(&self) -> Vec<VehicleId> {
        self.crew
            .seat_of(self.player())
            .map(|seat| self.fleet.members(seat.vehicle))
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(|vehicle| self.is_players(*vehicle) && !self.own.contains(vehicle))
            .collect()
    }

    /// After a change of the seats or of the consists.
    pub(super) fn settle(&mut self) {
        let world = self.world_time();
        self.board.follow(&self.fleet);
        self.replicas.follow(&self.fleet, world, self.clock.time());
        let lost: Vec<VehicleId> = self
            .own
            .iter()
            .copied()
            .filter(|vehicle| !self.is_players(*vehicle))
            .collect();
        self.go_on_without(&lost);
        let mut told: BTreeMap<PlayerId, Vec<VehicleId>> = BTreeMap::new();
        for vehicle in lost
            .into_iter()
            .filter(|vehicle| self.fleet.get(*vehicle).is_some())
        {
            told.entry(self.simulator(vehicle)).or_default().push(vehicle);
        }
        for (to, vehicles) in told {
            self.events.add(ClientEvent::TrainLost { vehicles, to });
        }
        self.awaited = if self.missing().is_empty() {
            None
        } else {
            self.awaited.or(Some(self.now))
        };
    }

    /// These vehicles aren't simulated here any more: they are shown to go on from where they were, until the other machine
    /// tells of them.
    pub(super) fn go_on_without(&mut self, vehicles: &[VehicleId]) {
        let world = self.world_time();
        for vehicle in vehicles {
            if self.own.remove(vehicle)
                && self.fleet.train_of(*vehicle) == Some(*vehicle)
                && let Some(motion) = self.board.train(*vehicle).copied()
            {
                self.replicas.go_on_from(motion, world);
            }
        }
    }

    pub(super) fn handle_packet(&mut self, packet: Packet) {
        let now = self.now;
        match packet {
            Packet::Pong { sent, session } => {
                if (now - SILENCE..=now).contains(&sent) {
                    self.clock.sample(sent, session, now);
                }
            }
            Packet::Ack(ack) => {
                if let Some(line) = &mut self.line {
                    line.stream.acknowledge(&ack);
                }
            }
            // one which has overtaken the state of the world isn't acknowledged, so what is in it comes again
            Packet::Snapshot(snapshot) if self.stage == ClientStage::Playing => {
                if !self
                    .line
                    .as_mut()
                    .is_some_and(|line| line.acks.came(snapshot.number))
                {
                    return;
                }
                let world = self.world_time();
                for record in snapshot.records {
                    self.on_record(record, world);
                }
            }
            Packet::Voice(voice) if self.stage == ClientStage::Playing => {
                if !self.ignores(voice.from) {
                    self.voices.add(voice);
                }
            }
            Packet::Snapshot(_) | Packet::Voice(_) | Packet::Ping { .. } => {}
        }
    }

    fn on_record(&mut self, record: Record, world: f64) {
        match record {
            Record::Train(motion) => {
                // one about a train which has just become ours is late
                if !self.is_own(motion.train) {
                    self.board.set_train(motion, HOST);
                    self.replicas.train_came(motion, world);
                }
            }
            Record::Levels(levels) => {
                if !self.is_own(levels.vehicle) {
                    self.board
                        .set_levels(levels.vehicle, levels.time, &levels.values, HOST);
                }
            }
            Record::Piece(piece) => self.on_piece(piece),
            Record::Walker(motion) => {
                if motion.walker != walker_of(self.player()) {
                    self.board.set_walker(motion, HOST);
                    self.replicas.walker_came(motion, self.clock.time());
                }
            }
        }
    }
}
