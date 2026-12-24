// SPDX-License-Identifier: MPL-2.0
//! The simulation of the machine which leads a session: it has the events, the weather, the drivers of the program and every train
//! nobody drives, and tells the others of all of them.

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, PlayerId, TrackId, VehicleId};
use rsz_events::Contents;
use rsz_net::HOST;
use rsz_net::channel::ChannelId;
use rsz_net::crew::Seat;
use rsz_net::host::{HostEvent, HostSession};
use rsz_net::message::{
    CouplingChange, LeaveMode, Operation, OrderRefusal, RadioSignal, TakeResult, WorldChange,
};
use rsz_net::roles::{Permission, Permissions};
use rsz_net::state::WorldState;
use rsz_net::weather::WeatherKeeper;
use rsz_scenery::TrackKind;

use super::MOST_FRAMES;
use super::line::{Told, fleet_of, fleet_vehicle, follow_change, give_up, pack, set_coupling, show, take};
use super::parcel::{
    ASKING, OfVehicles, Parcel, Terms, ToHost, ToPlayer, VERSION, motion_of, read, walk_state, write,
};
use crate::action::{Action, Leaving, Refusal, Right, Rights};
use crate::happening::Happening;
use crate::people::{Player, walker_of};
use crate::sim::Simulation;

/// So long a train waits for its state from the machine which had it, before it goes on as it was shown \[s\].
const STATE_WITHIN: f64 = 3.0;

/// Joins a simulation to the session it leads.
pub struct HostBridge {
    terms: Terms,
    /// Where new players come into the world.
    start: (DVec3, f64),
    pub(super) told: Told,
    pub(super) cells: Vec<Option<Contents>>,
    pub(super) switches: Vec<(TrackId, u8)>,
    pub(super) parts: BTreeMap<rsz_core::InstanceId, bool>,
    /// Couplings with a train which is only on its way to its new machine.
    couplings: Vec<CouplingChange>,
    /// Trains which wait here for their state, since when \[s\].
    waiting: Vec<(Vec<VehicleId>, f64)>,
    /// When a player was last seen where \[s\].
    seen: BTreeMap<PlayerId, f64>,
    /// The cab the host's own player has asked for.
    wanted: Option<(VehicleId, u8)>,
    pub(super) happenings: Vec<Happening>,
    others: Vec<HostEvent>,
}

/// The rights which go with the permissions of a session.
pub fn rights_of(permissions: Permissions) -> Rights {
    [
        (Permission::Drive, Right::Drive),
        (Permission::Doors, Right::Doors),
        (Permission::Couple, Right::Couple),
        (Permission::Switches, Right::Switches),
        (Permission::Events, Right::Events),
        (Permission::Time, Right::Time),
        (Permission::Weather, Right::Weather),
        (Permission::Spawn, Right::Spawn),
    ]
    .into_iter()
    .filter(|(permission, _)| permissions.has(*permission))
    .fold(Rights::NONE, |all, (_, right)| all.with(right))
}

impl HostBridge {
    /// Begins the session with this simulation, which may have run before. `terms` are those the session was told as its settings,
    /// `start` is where people come into the world.
    pub fn new(
        simulation: &mut Simulation,
        session: &mut HostSession,
        terms: Terms,
        start: (DVec3, f64),
    ) -> Self {
        session.set_fleet(fleet_of(simulation.vehicles()));
        // the weather goes on from here by the steps of the session
        let mut weather =
            rsz_weather::World::new(&simulation.content.weather, rsz_weather::Stations::builtin()).0;
        if weather.restore(simulation.sky.snapshot()).is_err() {
            tracing::error!("the weather can't be taken over by the session");
        }
        let keeper = WeatherKeeper::new(weather, 0);
        session.set_weather(simulation.content.weather.clone(), keeper.state());
        simulation.sky.join(keeper, u64::from(crate::STEPS) * terms.begun);
        simulation.rail.told = Some(Vec::new());
        let network = simulation.network();
        let switches = (0_usize..)
            .map(TrackId::from)
            .zip(network.tracks())
            .filter(|(_, track)| matches!(track.kind, TrackKind::Switch | TrackKind::Table))
            .map(|(id, _)| (id, network.state(id).set))
            .collect();
        let count = simulation.content.program.cell_count();
        let cells = (0..count)
            .map(|cell| simulation.events.cell(MemCellId::from(cell)).cloned())
            .collect();
        Self {
            terms,
            start,
            told: Told::default(),
            cells,
            switches,
            parts: BTreeMap::new(),
            couplings: Vec::new(),
            waiting: Vec::new(),
            seen: BTreeMap::new(),
            wanted: None,
            happenings: Vec::new(),
            others: Vec::new(),
        }
    }

    /// What happened since this was asked last.
    pub fn take_happenings(&mut self) -> Vec<Happening> {
        std::mem::take(&mut self.happenings)
    }

    /// What came from the session and isn't for the simulation: who wants to come in, the talk, the radio.
    pub fn take_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.others)
    }

    /// What everybody plays by.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// Takes what came from the players, takes the simulation on to the time of the session, and tells of it. To be called often: at
    /// least as often as the simulation has frames. Returns how many it did.
    pub fn step(&mut self, simulation: &mut Simulation, session: &mut HostSession) -> u32 {
        self.hear_session(simulation, session);
        let mut done = 0;
        while simulation.frames() < self.terms.frame_at(session.world_time()) && done < MOST_FRAMES {
            show(simulation, session);
            self.show_people(simulation, session);
            simulation.step();
            let time = self.terms.world_time(simulation.frames());
            self.tell(simulation, session, time);
            done += 1;
        }
        done
    }

    /// The host's own player does something.
    pub fn act(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        action: &Action,
    ) -> Result<(), Refusal> {
        simulation.may(HOST, action)?;
        simulation.can_reach(HOST, action)?;
        match action {
            Action::TakeCab { vehicle, cab } => {
                self.wanted = Some((*vehicle, *cab));
                session.take_train(*vehicle);
                Ok(())
            }
            Action::LeaveCab(_) => {
                session.leave_seat();
                simulation.act(HOST, action)
            }
            Action::Weather(command) => {
                if session.publish(WorldChange::Weather((**command).clone())) {
                    Ok(())
                } else {
                    Err(Refusal::Impossible)
                }
            }
            _ => self.pass(simulation, session, HOST, action),
        }
    }

    /// Does what somebody asked for and may, here or on the machine which moves the train.
    fn pass(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        by: PlayerId,
        action: &Action,
    ) -> Result<(), Refusal> {
        if let Some(vehicle) = vehicle_of(action) {
            let simulator = session.simulator(vehicle);
            if simulator != HOST {
                if simulator == by {
                    // their own machine does that by itself
                    return Ok(());
                }
                let message = write(&ToPlayer::Do(action.clone()));
                return if session.tell_player(simulator, ASKING, message) {
                    Ok(())
                } else {
                    Err(Refusal::Elsewhere)
                };
            }
        }
        if let Action::Spawn(text) = action {
            return self.spawn(simulation, session, text);
        }
        simulation.act_from_afar(by, action)
    }

    /// Everybody puts the same trains down, one after another, so they get the same numbers.
    fn spawn(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        text: &str,
    ) -> Result<(), Refusal> {
        let action = Action::Spawn(text.to_owned());
        simulation.act_from_afar(HOST, &action)?;
        session.tell(ChannelId::VEHICLES, write(&OfVehicles::Placed(text.to_owned())));
        let known: Vec<VehicleId> = session.fleet().iter().map(|vehicle| vehicle.id).collect();
        for id in simulation.vehicles().ids() {
            if known.binary_search(&id).is_ok() {
                continue;
            }
            if let Some(mut vehicle) = fleet_vehicle(simulation.vehicles(), id) {
                // the one it is coupled to may not be there yet: that is told as they are all known
                vehicle.ends = Default::default();
                session.publish(WorldChange::Added {
                    vehicle,
                    data: Default::default(),
                });
            }
        }
        Ok(())
    }

    // --- from the session --------------------------------------------------------------------------------------------

    fn hear_session(&mut self, simulation: &mut Simulation, session: &mut HostSession) {
        while let Some(event) = session.next_event() {
            self.take_event(simulation, session, event);
        }
        let now = session.world_time();
        for (vehicles, _) in self
            .waiting
            .extract_if(.., |(_, since)| now - *since > STATE_WITHIN)
        {
            tracing::warn!("the state of a train didn't come, it goes on as it was seen");
            take(simulation, &vehicles, None, now, &mut self.told);
        }
        self.follow_players(simulation, session);
        self.follow_seats(simulation, session.seats().to_vec(), session);
    }

    fn take_event(&mut self, simulation: &mut Simulation, session: &mut HostSession, event: HostEvent) {
        match event {
            HostEvent::PlayerJoined { player } => self.enter(simulation, session, player),
            HostEvent::PlayerLeft { player, .. } => {
                simulation.leave(player);
                session.remove_walker(walker_of(player));
                self.seen.remove(&player);
            }
            HostEvent::WorldWanted => {
                if session.begin_world() {
                    match simulation
                        .state(false)
                        .map_err(|error| error.to_string())
                        .and_then(|state| state.to_bytes().map_err(|error| error.to_string()))
                    {
                        Ok(bytes) => {
                            let state = WorldState::default().with(ChannelId::WORLD, VERSION, bytes);
                            session.finish_world(state);
                        }
                        Err(error) => tracing::error!("the world can't be sent: {error}"),
                    }
                }
            }
            HostEvent::TrainWanted { player, vehicle } => self.grant(simulation, session, player, vehicle),
            HostEvent::TrainMoved { vehicles, from, to } => {
                if to == HOST {
                    self.waiting.push((vehicles, session.world_time()));
                } else if from == HOST {
                    let is_here = |id: &VehicleId| {
                        let known = simulation.vehicles().vehicle(*id);
                        known.is_some_and(|vehicle| !vehicle.is_replica())
                    };
                    if vehicles.iter().any(is_here) {
                        self.hand_over(simulation, session, &vehicles);
                    }
                } else {
                    give_up(simulation, &vehicles, &mut self.told);
                }
                self.join_what_waits(simulation);
            }
            HostEvent::TrainLeft {
                vehicle, mode, state, ..
            } => {
                let parcel = state.and_then(|state| Parcel::read(&state.state));
                self.take_back(simulation, session, vehicle, parcel);
                self.after_leaving(simulation, vehicle, mode);
            }
            HostEvent::DriverLost { vehicle, state, .. } => {
                let parcel = state.and_then(|state| Parcel::read(&state.state));
                self.take_back(simulation, session, vehicle, parcel);
                self.after_leaving(simulation, vehicle, LeaveMode::Braked);
            }
            HostEvent::TrainState { vehicles, state } => {
                let parcel = Parcel::read(&state.state);
                self.waiting
                    .retain(|(waiting, _)| !waiting.iter().any(|id| vehicles.contains(id)));
                take(
                    simulation,
                    &vehicles,
                    parcel,
                    session.world_time(),
                    &mut self.told,
                );
            }
            HostEvent::Changed { change, .. } => {
                if let WorldChange::Coupling(coupling) = change {
                    self.couplings.push(coupling);
                    self.join_what_waits(simulation);
                } else {
                    follow_change(simulation, &change);
                }
            }
            HostEvent::Asked { by, change } => {
                if let Err(why) = self.grant_wish(simulation, session, by, &change) {
                    session.refuse_order(by, change, why);
                }
            }
            HostEvent::Operate { by, operation } => self.operate(simulation, by, operation),
            HostEvent::SeatAnswer { vehicle, result } => {
                let wanted = self.wanted.take().filter(|(wanted, _)| *wanted == vehicle);
                match (result, wanted) {
                    (TakeResult::Granted | TakeResult::Aboard, Some((vehicle, cab))) => {
                        let action = Action::TakeCab { vehicle, cab };
                        if session.simulator(vehicle) == HOST
                            && let Err(why) = simulation.act_from_afar(HOST, &action)
                        {
                            session.leave_seat();
                            simulation.rail.out.push(Happening::Refused { player: HOST, why });
                        }
                    }
                    (TakeResult::Granted | TakeResult::Aboard, None) => {}
                    _ => simulation.rail.out.push(Happening::Refused {
                        player: HOST,
                        why: Refusal::Taken,
                    }),
                }
            }
            HostEvent::Weather(news) => simulation.sky.take(&news),
            HostEvent::Note { by, channel, data } if channel == ASKING => {
                if let Some(message) = read::<ToHost>(&data) {
                    self.hear(simulation, session, by, message);
                }
            }
            HostEvent::RadioSignal {
                signal: RadioSignal::Stop,
                place: Some(place),
                ..
            } => simulation.rail.hear_radio_stop(&mut simulation.events, place),
            // of the talk the game takes care
            other => self.others.push(other),
        }
    }

    fn enter(&mut self, simulation: &mut Simulation, session: &HostSession, player: PlayerId) {
        let known = session.players().into_iter().find(|known| known.id == player);
        let Some(known) = known else { return };
        if simulation.folk().player(player).is_none() {
            let (position, yaw) = self.start;
            // not into each other
            let beside = DVec3::new(0.6, 0.0, 0.0) * f64::from(player.0 % 8);
            simulation.enter(
                Player {
                    id: player,
                    name: known.name.to_string(),
                    rights: rights_of(known.permissions),
                    outfit: player.0.into(),
                    remote: player != HOST,
                    keys: Default::default(),
                },
                position + beside,
                yaw,
            );
        }
    }

    fn follow_players(&mut self, simulation: &mut Simulation, session: &HostSession) {
        for known in session.players() {
            let rights = if known.id == HOST {
                Rights::ALL
            } else {
                rights_of(known.permissions)
            };
            if let Some(player) = simulation.player_mut(known.id)
                && player.rights != rights
            {
                player.rights = rights;
            }
        }
    }

    /// Who sits beside the driver at a desk here may work it too.
    fn follow_seats(&self, simulation: &mut Simulation, seats: Vec<Seat>, session: &HostSession) {
        super::follow_seats(simulation, &seats, session.fleet(), |id| {
            session.simulator(id) == HOST
        });
    }

    fn show_people(&mut self, simulation: &mut Simulation, session: &mut HostSession) {
        let now = session.time();
        let remote: Vec<PlayerId> = simulation
            .folk()
            .players()
            .filter(|player| player.remote)
            .map(|player| player.id)
            .collect();
        for player in remote {
            let id = walker_of(player);
            let Some(motion) = session.board().walker(id).copied() else {
                continue;
            };
            let last = self.seen.get(&player).copied();
            if last.is_some_and(|last| motion.time <= last) {
                continue;
            }
            let state = walk_state(
                motion.frame,
                motion.position,
                DVec3::ZERO,
                (motion.yaw, motion.pitch),
                (motion.posture, motion.action),
            );
            let Some(state) = state else { continue };
            // the first word of somebody is taken as it is: they were put there by this machine
            let passed = last.map_or(1.0, |last| motion.time - last).clamp(0.0, 2.0);
            self.seen.insert(player, motion.time.min(now + 1.0));
            if let Err(why) = simulation.folk.show(id, &state, passed) {
                tracing::debug!(player = player.0, "a person isn't believed: {why:?}");
                if let Some(walker) = simulation.folk().walker(id) {
                    let back = ToPlayer::Back {
                        frame: walker.frame,
                        position: walker.position,
                        yaw: walker.yaw,
                    };
                    session.tell_player(player, ASKING, write(&back));
                }
            }
        }
    }

    // --- trains ------------------------------------------------------------------------------------------------------

    /// A player wants to drive a train which moves here.
    fn grant(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        player: PlayerId,
        vehicle: VehicleId,
    ) {
        // they have to be there, as far as this machine knows
        let cabs = [1, 2, 0].map(|cab| Action::TakeCab { vehicle, cab });
        let is_there = cabs
            .iter()
            .any(|action| simulation.can_reach(player, action).is_ok());
        if !is_there {
            tracing::debug!(player = player.0, "a train is wanted by somebody who isn't in it");
            session.refuse_train(vehicle);
            let message = write(&ToPlayer::Refused(Refusal::TooFar));
            session.tell_player(player, ASKING, message);
            return;
        }
        let members = session.fleet().members(vehicle).to_vec();
        self.hand_over(simulation, session, &members);
    }

    /// Sends the state of vehicles which move here to whoever has them from now on.
    fn hand_over(&mut self, simulation: &mut Simulation, session: &mut HostSession, vehicles: &[VehicleId]) {
        let Some(first) = vehicles.first().copied() else {
            return;
        };
        let time = self.terms.world_time(simulation.frames());
        let reference = session.fleet().train_of(first).unwrap_or(first);
        let motion = simulation
            .vehicles()
            .train_place(reference, simulation.network())
            .map(|place| motion_of(reference, time, &place));
        let Some(parcel) = pack(simulation, first, time) else {
            session.refuse_train(first);
            return;
        };
        session.grant_train(vehicles, motion, write(&parcel));
        let gone: Vec<VehicleId> = vehicles
            .iter()
            .copied()
            .filter(|id| session.simulator(*id) != HOST)
            .collect();
        for id in &gone {
            simulation.desks.drop_desk(*id);
        }
        give_up(simulation, &gone, &mut self.told);
    }

    fn take_back(
        &mut self,
        simulation: &mut Simulation,
        session: &HostSession,
        vehicle: VehicleId,
        parcel: Option<Parcel>,
    ) {
        let members: Vec<VehicleId> = session
            .fleet()
            .members(vehicle)
            .iter()
            .copied()
            .filter(|id| session.simulator(*id) == HOST)
            .collect();
        self.waiting
            .retain(|(waiting, _)| !waiting.iter().any(|id| members.contains(id)));
        take(simulation, &members, parcel, session.world_time(), &mut self.told);
    }

    fn after_leaving(&mut self, simulation: &mut Simulation, vehicle: VehicleId, mode: LeaveMode) {
        let leaving = match mode {
            LeaveMode::ToComputer => Leaving::ToComputer,
            LeaveMode::Braked => Leaving::Braked,
        };
        simulation.release_train(vehicle, leaving);
    }

    /// Couples and parts what another machine did, once no train of it is on its way any more.
    fn join_what_waits(&mut self, simulation: &mut Simulation) {
        let is_here = |id: VehicleId| {
            let known = simulation.vehicles().vehicle(id);
            known.is_some_and(|vehicle| !vehicle.is_replica())
        };
        let (ready, waiting): (Vec<_>, Vec<_>) = self.couplings.drain(..).partition(|change| match change {
            CouplingChange::Joined { vehicle, with, .. } => is_here(*vehicle) == is_here(with.other),
            CouplingChange::Parted { .. } => true,
        });
        self.couplings = waiting;
        for change in ready {
            let vehicles = &mut simulation.rail.vehicles;
            match change {
                CouplingChange::Joined { vehicle, end, with } => {
                    set_coupling(vehicles, vehicle, end, Some(with));
                }
                CouplingChange::Parted { vehicle, end, .. } => set_coupling(vehicles, vehicle, end, None),
            }
        }
    }

    // --- wishes ------------------------------------------------------------------------------------------------------

    fn grant_wish(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        by: PlayerId,
        change: &WorldChange,
    ) -> Result<(), OrderRefusal> {
        match change {
            WorldChange::Switch { track, position } => {
                let action = Action::Switch {
                    track: *track,
                    path: *position,
                };
                simulation.act_from_afar(HOST, &action).map_err(|why| match why {
                    Refusal::Occupied => OrderRefusal::Occupied,
                    _ => OrderRefusal::Impossible,
                })
            }
            WorldChange::Event { event, activator, .. } => {
                if activator.is_some() {
                    // the train sets it off here as it goes by
                    return Ok(());
                }
                let action = Action::Event(*event);
                simulation
                    .act_from_afar(HOST, &action)
                    .map_err(|_| OrderRefusal::Impossible)
            }
            WorldChange::MemCell { cell, text, values } => {
                let text = rsz_scenery::Name::from(&**text);
                let is_there = simulation.events.write_cell(*cell, Some(&text), values.map(Some));
                is_there.then_some(()).ok_or(OrderRefusal::Impossible)
            }
            WorldChange::Weather(_) | WorldChange::Clock(_) => {
                if session.publish(change.clone()) {
                    Ok(())
                } else {
                    Err(OrderRefusal::Impossible)
                }
            }
            WorldChange::Removed { vehicle } => self
                .pass(simulation, session, by, &Action::Remove(*vehicle))
                .map_err(|_| OrderRefusal::Impossible),
            WorldChange::Moved {
                vehicle,
                track,
                along,
                ..
            } => {
                let action = Action::Move {
                    vehicle: *vehicle,
                    track: *track,
                    offset: *along,
                };
                self.pass(simulation, session, by, &action)
                    .map_err(|_| OrderRefusal::Impossible)
            }
            WorldChange::StopAll => {
                let places: Vec<DVec3> = simulation
                    .vehicles()
                    .vehicles()
                    .map(|vehicle| vehicle.state.frame.position)
                    .collect();
                if let Some(place) = places.first() {
                    let _ = simulation.act_from_afar(HOST, &Action::RadioStop(*place));
                }
                session.publish(WorldChange::StopAll);
                Ok(())
            }
            _ => Err(OrderRefusal::Impossible),
        }
    }

    /// Somebody works a control of a train which moves here.
    fn operate(&mut self, simulation: &mut Simulation, by: PlayerId, operation: Operation) {
        super::operate(simulation, by, &operation);
    }

    fn hear(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        by: PlayerId,
        message: ToHost,
    ) {
        match message {
            ToHost::Act(action) => {
                // what goes by the seats of the session isn't asked for this way
                let is_seat = matches!(action, Action::TakeCab { .. } | Action::LeaveCab(_));
                let done = if is_seat {
                    Err(Refusal::Impossible)
                } else {
                    simulation
                        .may(by, &action)
                        .and_then(|()| simulation.can_reach(by, &action))
                        .and_then(|()| self.pass(simulation, session, by, &action))
                };
                if let Err(why) = done {
                    session.tell_player(by, ASKING, write(&ToPlayer::Refused(why)));
                }
            }
            ToHost::Driver(vehicle, driver) => {
                // of their own train only
                if session.simulator(vehicle) == by && driver.vehicle == vehicle {
                    simulation.put_driver(vehicle, *driver);
                }
            }
            ToHost::Took(cell) => {
                let is_driver = session.seats().iter().any(|seat| seat.player == by);
                if is_driver {
                    simulation.take_cell(cell);
                }
            }
        }
    }
}

/// The vehicle something is done to, where the machine which moves it has to do it.
pub(super) fn vehicle_of(action: &Action) -> Option<VehicleId> {
    match action {
        Action::TakeCab { vehicle, .. }
        | Action::Door { vehicle, .. }
        | Action::Couple { vehicle, .. }
        | Action::Uncouple { vehicle, .. }
        | Action::Disconnect { vehicle, .. }
        | Action::Adapter { vehicle, .. }
        | Action::HandBrake { vehicle, .. }
        | Action::Releaser { vehicle, .. }
        | Action::CutOutBrake { vehicle, .. }
        | Action::BrakeSetting { vehicle, .. }
        | Action::Lamps { vehicle, .. }
        | Action::AlarmChain { vehicle, .. }
        | Action::Order { vehicle, .. }
        | Action::Remove(vehicle)
        | Action::Move { vehicle, .. }
        | Action::Repair(vehicle)
        | Action::Faults { vehicle, .. } => Some(*vehicle),
        _ => None,
    }
}
