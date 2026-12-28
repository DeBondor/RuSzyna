// SPDX-License-Identifier: MPL-2.0
// Ported from the multiplayer branch of MaSzyna (MPL-2.0, not in its repository yet): network/host_session.cpp (claims, crews, handing over)
//! Whose a train is: taking it, leaving it, handing it over, losing the driver.
//!
//! The seats say who simulates what (`Crew`). A seat is given only when the state of the train is there, so between two
//! machines nothing is simulated twice, and the time between is as short as the state takes on the line; the others see the
//! train go on by its speed meanwhile.

use super::*;
use crate::packet::TrainMotion;
use std::collections::BTreeMap;

/// The state of a train which is wanted has to come within this time, s.
const STATE_WITHIN: f64 = 10.0;
/// Whoever has lost vehicles may send their state for so long, s: it may still have been on its way to them. Once only.
const MOVED_KEPT: f64 = 60.0;

/// A train which is to go over as soon as its state is there.
#[derive(Clone, Copy, Debug)]
pub(super) struct Wanted {
    player: PlayerId,
    pub(super) vehicle: VehicleId,
    /// Whose machine has the state.
    from: PlayerId,
    since: f64,
}

/// Vehicles which have gone from a player to somebody else, and whose state may still be with the one who had them.
#[derive(Clone, Debug)]
pub(super) struct Moved {
    vehicles: Vec<VehicleId>,
    from: PlayerId,
    since: f64,
}

impl HostSession {
    /// Somebody wants to sit down in the cab of a vehicle.
    pub(super) fn take(&mut self, player: PlayerId, vehicle: VehicleId) {
        let result = if self.within(player, |limits| &mut limits.takes) {
            self.try_take(player, vehicle)
        } else {
            Some(TakeResult::TooOften)
        };
        if let Some(result) = result {
            self.answer_take(player, vehicle, result);
        }
    }

    /// None if the state of the train has to come first.
    fn try_take(&mut self, player: PlayerId, vehicle: VehicleId) -> Option<TakeResult> {
        let Some(known) = self.fleet.get(vehicle) else {
            return Some(TakeResult::UnknownVehicle);
        };
        if !known.cab {
            return Some(TakeResult::NoCab);
        }
        if !self.may(player, Permission::Drive) {
            return Some(TakeResult::NotAllowed);
        }
        if self
            .wanted
            .iter()
            .any(|one| one.player == player || self.fleet.are_together(one.vehicle, vehicle))
        {
            return Some(TakeResult::NotReady);
        }
        let is_aboard = self.crew.is_aboard(&self.fleet, player, vehicle);
        // the train they have now would be left without a state: it has to be left first
        if let Some(seat) = self.crew.seat_of(player)
            && !is_aboard
            && self.driver_of(seat.vehicle) == Some(player)
        {
            return Some(TakeResult::NotReady);
        }
        let Some(driver) = self.crew.driver(&self.fleet, vehicle) else {
            return self.want(player, vehicle, HOST);
        };
        let offered = self
            .member(driver.player)
            .is_some_and(|member| member.offer == Some(player));
        if driver.player != player && (offered || (driver.absent && is_aboard)) {
            return self.want(player, vehicle, self.simulator(vehicle));
        }
        if !is_aboard {
            if !driver.open || driver.absent {
                return Some(TakeResult::Taken);
            }
            if self.crew.aboard(&self.fleet, vehicle).len() >= self.config.crew {
                return Some(TakeResult::Full);
            }
        }
        self.crew.sit(&self.fleet, player, vehicle);
        self.publish_seats();
        Some(TakeResult::Aboard)
    }

    fn driver_of(&self, vehicle: VehicleId) -> Option<PlayerId> {
        self.crew.driver(&self.fleet, vehicle).map(|seat| seat.player)
    }

    fn want(&mut self, player: PlayerId, vehicle: VehicleId, from: PlayerId) -> Option<TakeResult> {
        if player == HOST && from == HOST {
            // it's all here already
            self.give(player, vehicle);
            return Some(TakeResult::Granted);
        }
        self.wanted.push(Wanted {
            player,
            vehicle,
            from,
            since: self.now,
        });
        if from == HOST {
            self.events.add(HostEvent::TrainWanted { player, vehicle });
        } else {
            self.send_to(from, HostMessage::HandOver { vehicle, to: player });
        }
        None
    }

    fn answer_take(&mut self, player: PlayerId, vehicle: VehicleId, result: TakeResult) {
        if player == HOST {
            self.events.add(HostEvent::SeatAnswer { vehicle, result });
        } else {
            self.send_to(player, HostMessage::TakeAnswer { vehicle, result });
        }
    }

    /// The seat of the one who has the train goes to the player, or an empty one.
    fn give(&mut self, player: PlayerId, vehicle: VehicleId) {
        match self.driver_of(vehicle) {
            Some(driver) if driver == player => self.crew.set_absent(player, false),
            Some(driver) => {
                self.crew.hand_over(driver, player, vehicle);
                if let Some(member) = self.member_mut(driver) {
                    member.offer = None;
                }
            }
            None => self.crew.sit(&self.fleet, player, vehicle),
        }
        self.settle_simulators();
    }

    /// The state of vehicles which were simulated here, of the moment `world_time()`: for a player who wants the train
    /// (`HostEvent::TrainWanted`), or who has got it already (`HostEvent::TrainMoved`). From this moment on they aren't simulated
    /// here any more, but only those of which `simulator()` says so afterwards. `motion` is how the train moves at this moment,
    /// so that the way it has travelled goes on. False if they all stay here.
    pub fn grant_train(
        &mut self,
        vehicles: &[VehicleId],
        motion: Option<TrainMotion>,
        state: Vec<u8>,
    ) -> bool {
        let at = self.world_time();
        if let Some(place) = self
            .wanted
            .iter()
            .position(|one| one.from == HOST && vehicles.contains(&one.vehicle))
        {
            let wanted = self.wanted.remove(place);
            if self.simulator(wanted.vehicle) == HOST && self.fleet.get(wanted.vehicle).is_some() {
                self.answer_take(wanted.player, wanted.vehicle, TakeResult::Granted);
                self.give(wanted.player, wanted.vehicle);
            } else {
                self.answer_take(wanted.player, wanted.vehicle, TakeResult::NotReady);
            }
        }
        let motion = motion.or_else(|| {
            let train = self.fleet.train_of(*vehicles.first()?)?;
            self.board.train(train).copied()
        });
        self.deliver(HOST, vehicles, motion, TrainState { at, state })
    }

    /// Brings the state of vehicles to whoever simulates them now. False if that's only the one it comes from.
    fn deliver(
        &mut self,
        from: PlayerId,
        vehicles: &[VehicleId],
        motion: Option<TrainMotion>,
        state: TrainState,
    ) -> bool {
        let mut parts: BTreeMap<PlayerId, Vec<VehicleId>> = BTreeMap::new();
        for vehicle in vehicles
            .iter()
            .filter(|vehicle| self.fleet.get(**vehicle).is_some())
        {
            let to = self.simulator(*vehicle);
            // whoever has brought the state of their train back themselves doesn't want an older one
            if from != HOST || !self.is_brought(*vehicle, to) {
                parts.entry(to).or_default().push(*vehicle);
            }
        }
        parts.remove(&from);
        let goes = !parts.is_empty();
        for (to, vehicles) in parts {
            if to == HOST {
                self.events.add(HostEvent::TrainState {
                    vehicles,
                    state: state.clone(),
                });
            } else {
                self.send_state(to, vehicles, motion, &state);
            }
        }
        goes
    }

    pub(super) fn send_state(
        &mut self,
        player: PlayerId,
        vehicles: Vec<VehicleId>,
        motion: Option<TrainMotion>,
        state: &TrainState,
    ) {
        if let Some(member) = self.member_mut(player) {
            member
                .train_guard
                .start(motion.map(|motion| (motion.time, motion.position)));
        }
        let kind = BlobKind::TrainGranted {
            vehicles: List::first(vehicles),
            at: state.at,
            motion: motion.map(Into::into),
        };
        let Some(connection) = self
            .member(player)
            .and_then(|member| member.conn)
            .and_then(|conn| self.connections.get_mut(&conn))
        else {
            return;
        };
        if !connection.outgoing.add(kind, &state.state) {
            tracing::error!(player = player.0, "the state of a train can't be sent");
        }
    }

    /// The train isn't given away: it can't be at the moment.
    pub fn refuse_train(&mut self, vehicle: VehicleId) {
        if let Some(place) = self
            .wanted
            .iter()
            .position(|one| one.from == HOST && one.vehicle == vehicle)
        {
            let wanted = self.wanted.remove(place);
            self.fail_wanted(wanted);
        }
    }

    fn fail_wanted(&mut self, wanted: Wanted) {
        self.answer_take(wanted.player, wanted.vehicle, TakeResult::NotReady);
        // somebody who came back and doesn't get their train is without one
        if self.crew.seat_of(wanted.player).is_some_and(|seat| seat.absent) && self.is_playing(wanted.player)
        {
            self.leave(wanted.player, LeaveMode::Braked);
        }
    }

    /// The state of a train has come from a player. None if it's something a player has no business to send.
    pub(super) fn on_blob(&mut self, player: PlayerId, kind: BlobKind, state: Vec<u8>) -> Option<()> {
        match kind {
            BlobKind::TrainGranted { .. } => return None,
            BlobKind::TrainLeft { vehicles, at, mode } => {
                self.on_left(player, &vehicles, mode, TrainState { at, state })
            }
            BlobKind::Checkpoint { vehicles, at } => {
                // it is kept for the vehicles they have, whatever else is named
                let own = vehicles.into_vec().into_iter();
                let own: Vec<VehicleId> = own.filter(|one| self.simulator(*one) == player).collect();
                if let Some(member) = self.member_mut(player)
                    && !own.is_empty()
                {
                    member.checkpoint = Some((own, TrainState { at, state }));
                }
            }
            BlobKind::TrainHanded { vehicles, at } => {
                self.on_handed(player, &vehicles, TrainState { at, state })
            }
        }
        Some(())
    }

    /// Only what a player had a moment ago can come from them.
    fn had(&self, player: PlayerId, vehicles: &[VehicleId]) -> Vec<VehicleId> {
        let had = |vehicle: &VehicleId| {
            self.simulator(*vehicle) == player
                || self
                    .moved
                    .iter()
                    .any(|one| one.from == player && one.vehicles.contains(vehicle))
        };
        vehicles.iter().copied().filter(had).collect()
    }

    /// The state of vehicles has come from somebody who has them no longer. Another one may come only if they had them once more
    /// meanwhile: who has left a train doesn't move it any more. `own`: those they had until this very state came, so that nothing of
    /// before is still to come.
    fn state_came(&mut self, player: PlayerId, own: &[VehicleId], gone: &[VehicleId]) {
        for vehicle in own.iter().chain(gone) {
            let mut left = if own.contains(vehicle) { usize::MAX } else { 1 };
            for one in self.moved.iter_mut().filter(|one| one.from == player) {
                if left > 0 && one.vehicles.contains(vehicle) {
                    one.vehicles.retain(|other| other != vehicle);
                    left -= 1;
                }
            }
        }
        self.moved.retain(|one| !one.vehicles.is_empty());
    }

    fn on_handed(&mut self, player: PlayerId, vehicles: &[VehicleId], state: TrainState) {
        let vehicles = self.had(player, vehicles);
        if self.brings_back(player, &vehicles, &state) {
            return self.state_came(player, &vehicles, &[]);
        }
        let is_own = |vehicle: &VehicleId| self.simulator(*vehicle) == player;
        let (own, gone): (Vec<VehicleId>, Vec<VehicleId>) = vehicles.iter().partition(|one| is_own(one));
        let wanted = self
            .wanted
            .iter()
            .position(|one| one.from == player && own.contains(&one.vehicle));
        if let Some(place) = wanted {
            let wanted = self.wanted.remove(place);
            self.answer_take(wanted.player, wanted.vehicle, TakeResult::Granted);
            self.give(wanted.player, wanted.vehicle);
        }
        // what nobody waits for any more goes back
        let back: Vec<VehicleId> = own
            .iter()
            .copied()
            .filter(|vehicle| self.simulator(*vehicle) == player)
            .collect();
        if !back.is_empty() {
            self.send_state(player, back, None, &state);
        }
        self.deliver(player, &vehicles, None, state);
        self.state_came(player, &own, &gone);
    }

    fn on_left(&mut self, player: PlayerId, vehicles: &[VehicleId], mode: LeaveMode, state: TrainState) {
        let vehicles = self.had(player, vehicles);
        let is_aboard = vehicles
            .iter()
            .any(|vehicle| self.crew.is_aboard(&self.fleet, player, *vehicle));
        let is_own = |vehicle: &VehicleId| self.simulator(*vehicle) == player;
        let (own, gone): (Vec<VehicleId>, Vec<VehicleId>) = vehicles.iter().partition(|one| is_own(one));
        if is_aboard {
            self.leave_with(player, mode, Some((own.clone(), state.clone())));
        }
        if !gone.is_empty() {
            // by a coupling a moment ago somebody else has them
            self.deliver(player, &gone, None, state);
        }
        self.state_came(player, &own, &gone);
    }

    pub(super) fn leave(&mut self, player: PlayerId, mode: LeaveMode) {
        self.leave_with(player, mode, None);
    }

    /// Gets up from the seat. With the state of the train, if it was theirs.
    fn leave_with(&mut self, player: PlayerId, mode: LeaveMode, state: Option<(Vec<VehicleId>, TrainState)>) {
        let Some(seat) = self.crew.seat_of(player).copied() else {
            return;
        };
        let was_theirs = self.simulator(seat.vehicle) == player && player != HOST;
        let state = state.or_else(|| self.checkpoint_of(player, seat.vehicle));
        self.release_controls(player);
        self.crew.leave(player);
        if let Some(member) = self.member_mut(player) {
            member.offer = None;
            member.coupling = None;
            member.away = None;
        }
        self.settle_simulators();
        if !was_theirs {
            return;
        }
        if self.simulator(seat.vehicle) == HOST {
            let state = state.map(|(_, state)| state);
            self.events.add(HostEvent::TrainLeft {
                player,
                vehicle: seat.vehicle,
                mode,
                state,
            });
        } else if let Some((vehicles, state)) = state {
            // somebody was in the cab beside them, who drives on
            self.deliver(player, &vehicles, None, state);
        }
    }

    fn checkpoint_of(
        &mut self,
        player: PlayerId,
        vehicle: VehicleId,
    ) -> Option<(Vec<VehicleId>, TrainState)> {
        let (vehicles, state) = self.member_mut(player)?.checkpoint.take()?;
        vehicles
            .iter()
            .any(|one| self.fleet.are_together(*one, vehicle))
            .then_some((vehicles, state))
    }

    /// The last state each player's machine sent of the train it has, with the vehicles it is of: for whoever saves the drive of all.
    pub fn checkpoints(&self) -> impl Iterator<Item = (PlayerId, &[VehicleId], &TrainState)> {
        self.members.iter().filter_map(|member| {
            let (vehicles, state) = member.checkpoint.as_ref()?;
            Some((member.id, vehicles.as_slice(), state))
        })
    }

    /// Takes the train from a player, or the seat beside the driver.
    pub fn unseat(&mut self, player: PlayerId) {
        self.leave(player, LeaveMode::Braked);
    }

    /// The connection of somebody is lost who perhaps drives: the seat is kept, and this machine has the train.
    pub(super) fn lose_driver(&mut self, player: PlayerId) {
        self.cancel_wanted(player);
        let Some(seat) = self.crew.seat_of(player).copied() else {
            return;
        };
        let was_theirs = self.simulator(seat.vehicle) == player;
        self.crew.set_absent(player, true);
        self.settle_simulators();
        if was_theirs {
            let state = self.checkpoint_of(player, seat.vehicle).map(|(_, state)| state);
            self.events.add(HostEvent::DriverLost {
                player,
                vehicle: seat.vehicle,
                state,
            });
        }
    }

    /// Somebody who was lost is back, and gets their train again as soon as its state is there.
    pub(super) fn give_seat_back(&mut self, player: PlayerId) {
        let Some(seat) = self.crew.seat_of(player).copied().filter(|seat| seat.absent) else {
            return;
        };
        if self.driver_of(seat.vehicle) != Some(player) {
            self.crew.set_absent(player, false);
            self.publish_seats();
        } else if self
            .wanted
            .iter()
            .any(|one| self.fleet.are_together(one.vehicle, seat.vehicle))
        {
            // somebody beside them takes over just now
            self.crew.leave(player);
            self.settle_simulators();
        } else {
            self.wanted.push(Wanted {
                player,
                vehicle: seat.vehicle,
                from: HOST,
                since: self.now,
            });
            self.events.add(HostEvent::TrainWanted {
                player,
                vehicle: seat.vehicle,
            });
        }
    }

    pub(super) fn cancel_wanted(&mut self, player: PlayerId) {
        let gone: Vec<Wanted> = self
            .wanted
            .extract_if(.., |one| one.player == player || one.from == player)
            .collect();
        for wanted in gone.into_iter().filter(|wanted| wanted.player != player) {
            self.fail_wanted(wanted);
        }
    }

    pub(super) fn update_wanted(&mut self) {
        let now = self.now;
        self.moved.retain(|one| now - one.since < MOVED_KEPT);
        let late: Vec<Wanted> = self
            .wanted
            .extract_if(.., |one| now - one.since > STATE_WITHIN)
            .collect();
        for wanted in late {
            self.fail_wanted(wanted);
        }
    }

    pub(super) fn set_open(&mut self, player: PlayerId, open: bool) {
        if self.within(player, |limits| &mut limits.orders) {
            self.crew.set_open(player, open);
            self.publish_seats();
        }
    }

    pub(super) fn offer(&mut self, player: PlayerId, to: Option<PlayerId>) {
        if !self.within(player, |limits| &mut limits.orders) {
            return;
        }
        let vehicle = self.crew.seat_of(player).map(|seat| seat.vehicle);
        let Some(vehicle) = vehicle.filter(|vehicle| self.driver_of(*vehicle) == Some(player)) else {
            return;
        };
        let to = to.filter(|to| *to != player && self.is_playing(*to));
        if let Some(member) = self.member_mut(player) {
            member.offer = to;
        }
        match to {
            Some(HOST) => self.events.add(HostEvent::Offered { vehicle, by: player }),
            Some(to) => self.send_to(to, HostMessage::Offered { vehicle, by: player }),
            None => {}
        }
    }

    // --- the host's own player -------------------------------------------------------------------------------------

    /// The host's own player wants to sit down in a cab. `HostEvent::SeatAnswer` tells what came of it.
    pub fn take_train(&mut self, vehicle: VehicleId) {
        self.take(HOST, vehicle);
    }

    /// ... and gets up. The train goes on being simulated here, unless somebody else is in the cab.
    pub fn leave_seat(&mut self) {
        self.leave(HOST, LeaveMode::ToComputer);
    }

    /// Lets others sit down in the cab of the host's player, or not.
    pub fn open_train(&mut self, open: bool) {
        self.set_open(HOST, open);
    }

    /// Lets a player take over the train of the host's player, or nobody any more.
    pub fn offer_train(&mut self, to: Option<PlayerId>) {
        self.offer(HOST, to);
    }

    // --- after every change of the seats and couplings -----------------------------------------------------------------

    /// Finds who simulates what now, and tells the game. The clients find it by themselves from the seats and the couplings.
    pub(super) fn settle_simulators(&mut self) {
        let mut simulators = HashMap::new();
        for seat in self.crew.seats() {
            let player = self.simulator(seat.vehicle);
            if player != HOST {
                simulators.extend(
                    self.fleet
                        .members(seat.vehicle)
                        .iter()
                        .map(|vehicle| (*vehicle, player)),
                );
            }
        }
        // by who had it and who has it now, each train by itself
        let mut moves: BTreeMap<(PlayerId, PlayerId, Option<VehicleId>), Vec<VehicleId>> = BTreeMap::new();
        for (vehicle, to) in &simulators {
            let from = self.simulators.get(vehicle).copied().unwrap_or(HOST);
            if from != *to {
                moves
                    .entry((from, *to, self.fleet.train_of(*vehicle)))
                    .or_default()
                    .push(*vehicle);
            }
        }
        for (vehicle, from) in &self.simulators {
            if !simulators.contains_key(vehicle) && self.fleet.get(*vehicle).is_some() {
                moves
                    .entry((*from, HOST, self.fleet.train_of(*vehicle)))
                    .or_default()
                    .push(*vehicle);
            }
        }
        self.simulators = simulators;
        self.publish_seats();
        for ((from, to, _), mut vehicles) in moves {
            vehicles.sort();
            if from != HOST {
                self.moved.push(Moved {
                    vehicles: vehicles.clone(),
                    from,
                    since: self.now,
                });
            }
            if let Some(member) = self.member_mut(to) {
                member.train_guard.start(None);
            }
            if from == HOST
                && let Some(motion) = vehicles
                    .first()
                    .and_then(|vehicle| self.board.train(self.fleet.train_of(*vehicle)?))
                    .copied()
            {
                // until its new machine tells of it
                let world = self.world_time();
                self.replicas.go_on_from(motion, world);
            }
            self.events.add(HostEvent::TrainMoved { vehicles, from, to });
        }
    }
}
