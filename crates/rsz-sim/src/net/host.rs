// SPDX-License-Identifier: MPL-2.0
//! The simulation of the machine which leads a session: it has the events, the weather, the drivers of the program and every train
//! nobody drives, and tells the others of all of them.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::glam::DVec3;
use rsz_core::{Frame, MemCellId, PlayerId, TrackId, VehicleId};
use rsz_events::Contents;
use rsz_net::HOST;
use rsz_net::channel::ChannelId;
use rsz_net::crew::Seat;
use rsz_net::host::{HostEvent, HostSession};
use rsz_net::message::{
    CouplingChange, LeaveMode, Operation, OrderRefusal, RadioSignal, TakeResult, WorldChange,
};
use rsz_net::roles::{Permission, Permissions, Role};
use rsz_net::weather::WeatherKeeper;
use rsz_scenery::TrackKind;
use rsz_walk::{Posture, WalkState};

use super::MOST_FRAMES;
use super::commands::can_take;
use super::contact::{carry_out, tell_strikes, verdict};
use super::line::{
    Told, drives_only, fleet_of, fleet_vehicle, follow_change, give_up, pack, set_coupling, show, take,
    tell_person,
};
use super::parcel::{
    ASKING, OfVehicles, Parcel, Terms, ToHost, ToPlayer, fit_seat, motion_of, read, walk_state, write,
};
use crate::action::{Action, Conducting, Leaving, Refusal, Right, Rights};
use crate::happening::Happening;
use crate::people::{Player, walker_of};
use crate::rules::Rules;
use crate::sim::{Simulation, moves_the_clock};

/// So long a train waits for its state from the machine which had it, before it goes on as it was shown \[s\].
const STATE_WITHIN: f64 = 3.0;

/// Whoever isn't believed where they are is told so once in so long \[s\]: the word has to come to them and theirs back.
const BACK_AGAIN: f64 = 0.4;
/// Somebody who was put into a vehicle knows of it after so long at the latest \[s\].
const SEATED_WITHIN: f64 = 10.0;
/// A train is taken over from the list of trains from this near \[m\]. The game offers it from 50 on, by where the player looks from.
const TAKEN_OVER_FROM: f64 = 75.0;
/// Whoever is in a cab without a seat stands so near to its middle \[m\].
const AT_THE_MIDDLE: f64 = 0.5;
/// Somebody is put back after an accident once in so long \[s\].
const HURT_AGAIN: f64 = 2.0;

/// Trains other machines move, as they told of them last: a part of a saved session.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Elsewhere {
    /// The time of the session it was gathered at \[s\].
    at: f64,
    /// The vehicles, and the bytes of their [`Parcel`].
    trains: Vec<(Vec<VehicleId>, Vec<u8>)>,
}

/// Gets a simulation ready for others, if it was begun for a player alone: nothing goes by who is near then. [`HostBridge::new`] does it;
/// before that the [`Terms`] need the rules which come of it.
pub fn share(simulation: &mut Simulation) {
    let rules = simulation.rules.clone().for_session();
    let mut settings = *simulation.vehicles().settings();
    settings.networked = rules.vehicles.networked;
    settings.coarse_roads = rules.vehicles.coarse_roads;
    settings.kinematic_radius = rules.vehicles.kinematic_radius;
    simulation.rail.vehicles.set_settings(settings);
    simulation.rules = rules;
}

/// Makes a drive of `me` alone of the state of a session: the others are gone, and all trains move here from now on. Those somebody else
/// drove go on from what their machine told last, and are `left` to the program or braked.
pub fn settle(simulation: &mut Simulation, me: PlayerId, elsewhere: &Elsewhere, left: Leaving) {
    let others: Vec<PlayerId> = simulation.folk().players().map(|player| player.id).collect();
    for player in others.into_iter().filter(|player| *player != me) {
        simulation.leave(player);
    }
    let mut told = Told::default();
    for (vehicles, bytes) in &elsewhere.trains {
        let known: Vec<VehicleId> = vehicles
            .iter()
            .copied()
            .filter(|id| simulation.vehicles().vehicle(*id).is_some())
            .collect();
        if !known.is_empty() {
            take(simulation, &known, Parcel::read(bytes), elsewhere.at, &mut told);
        }
    }
    let ids = simulation.vehicles().ids();
    for id in &ids {
        simulation.rail.vehicles.set_replica(*id, false);
    }
    for id in ids {
        // whoever drove is gone, but for the one who plays on
        let is_driven = simulation.driver(id).is_some_and(|driver| driver.person);
        let is_mine = simulation
            .desks()
            .of_player(me)
            .is_some_and(|own| simulation.vehicles().same_train(own, id));
        if is_driven && !is_mine {
            simulation.release_train(id, left);
        }
    }
}

/// Joins a simulation to the session it leads.
pub struct HostBridge {
    terms: Terms,
    /// Where new players come into the world.
    start: (DVec3, f64),
    pub(super) told: Told,
    pub(super) cells: Vec<Option<Contents>>,
    pub(super) switches: Vec<(TrackId, u8)>,
    pub(super) parts: BTreeMap<rsz_core::InstanceId, bool>,
    pub(super) movements: BTreeMap<rsz_core::InstanceId, crate::movement::Movement>,
    /// What was told of the timetables of the trains, by the vehicles they are led from.
    pub(super) duties: BTreeMap<VehicleId, super::telling::ToldDuty>,
    /// The conductors as they were told last.
    pub(super) conductors: Vec<rsz_ai::service::Conductor>,
    /// The routes and the obstacles as they were told last. Nothing: somebody has to be told all of them.
    pub(super) dispatch: Option<crate::signals::Dispatch>,
    /// Couplings with a train which is only on its way to its new machine.
    couplings: Vec<CouplingChange>,
    /// Trains which wait here for their state, since when \[s\].
    waiting: Vec<(Vec<VehicleId>, f64)>,
    /// The world for who joins.
    packing: super::world::Packing,
    /// When a player was last seen where \[s\].
    seen: BTreeMap<PlayerId, f64>,
    /// Who has said already where they begin.
    began: BTreeSet<PlayerId>,
    /// Whom this machine has put into a vehicle, and when \[s\]: what they said of themselves before they knew is still on its way.
    seated: BTreeMap<PlayerId, (VehicleId, f64)>,
    /// When a player was last told that their person is somewhere else than they say \[s\].
    told_back: BTreeMap<PlayerId, f64>,
    /// When a player was last put back after an accident \[s\].
    hurt: BTreeMap<PlayerId, f64>,
    /// Who wants to be what, and may not by themselves.
    wishes: Vec<(PlayerId, Role)>,
    /// What becomes of the train of a driver whose connection is lost.
    of_lost: Leaving,
    /// The cab the host's own player has asked for.
    wanted: Option<(VehicleId, u8)>,
    pub(super) happenings: Vec<Happening>,
    others: Vec<HostEvent>,
    /// Who looks at the panels of vehicles.
    pub(super) inspecting: super::inspecting::Inspecting,
    /// What is heard of the trains, for those near them.
    pub(super) heard: super::heard::Passing,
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
        (Permission::Signals, Right::Signals),
    ]
    .into_iter()
    .filter(|(permission, _)| permissions.has(*permission))
    .fold(Rights::NONE, |all, (_, right)| all.with(right))
}

impl HostBridge {
    /// From now on the world for who joins is made at once and not beside the game: for a session which is played faster than the clock on the
    /// wall, as in a test, so that it is the same each time.
    pub fn pack_at_once(&mut self) {
        self.packing.at_once = true;
    }

    /// Begins the session with this simulation, which may have run before. `terms` are those the session was told as its settings,
    /// `start` is where people come into the world.
    pub fn new(
        simulation: &mut Simulation,
        session: &mut HostSession,
        terms: Terms,
        start: (DVec3, f64),
    ) -> Self {
        share(simulation);
        let mut settings = *simulation.vehicles().settings();
        settings.replicas_collide = session.config().collisions;
        simulation.rail.vehicles.set_settings(settings);
        session.set_fleet(fleet_of(simulation.vehicles()));
        // the weather goes on from here by the steps of the session
        let mut weather = rsz_weather::World::new(
            &simulation.content.weather,
            simulation.content.land.stations.clone(),
        )
        .0;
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
            movements: BTreeMap::new(),
            duties: BTreeMap::new(),
            conductors: Vec::new(),
            dispatch: None,
            couplings: Vec::new(),
            waiting: Vec::new(),
            packing: Default::default(),
            seen: BTreeMap::new(),
            hurt: BTreeMap::new(),
            began: BTreeSet::new(),
            seated: BTreeMap::new(),
            told_back: BTreeMap::new(),
            wishes: Vec::new(),
            of_lost: Leaving::Braked,
            wanted: None,
            happenings: Vec::new(),
            others: Vec::new(),
            inspecting: Default::default(),
            heard: Default::default(),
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

    /// What becomes of the train of a driver whose connection is lost: it is braked, unless this says otherwise.
    pub fn set_of_lost(&mut self, leaving: Leaving) {
        self.of_lost = leaving;
    }

    /// Who asked for a role with more permissions than they have, since this was asked last. Whoever leads the session gives it, or
    /// doesn't: `HostSession::set_role`. A role with no more than they have is given at once.
    pub fn take_role_wishes(&mut self) -> Vec<(PlayerId, Role)> {
        std::mem::take(&mut self.wishes)
    }

    /// Where new players come into the world from now on: the place and where they look.
    pub fn set_start(&mut self, start: (DVec3, f64)) {
        self.start = start;
    }

    /// The trains the players' machines move, as they told of them last, for [`settle`]: in the state of this simulation they are only as
    /// they are seen here.
    pub fn elsewhere(session: &HostSession) -> Elsewhere {
        let trains = session.checkpoints().map(|(player, vehicles, state)| {
            let vehicles = vehicles.iter().copied();
            // what a coupling has given to somebody else since isn't theirs any more
            let own = vehicles.filter(|id| session.simulator(*id) == player);
            (own.collect(), state.state.clone())
        });
        Elsewhere {
            at: session.world_time(),
            trains: trains
                .filter(|(vehicles, _): &(Vec<_>, _)| !vehicles.is_empty())
                .collect(),
        }
    }

    /// What everybody plays by.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// Other rules for everybody from the next frame on.
    pub fn set_rules(&mut self, simulation: &mut Simulation, session: &mut HostSession, rules: Rules) {
        simulation.set_rules(rules.for_session());
        self.terms.rules = simulation.rules().clone();
        let news = OfVehicles::Rules(Box::new(self.terms.rules.clone()));
        session.tell(ChannelId::VEHICLES, write(&news));
    }

    /// Takes what came from the players, takes the simulation on to the time of the session, and tells of it. To be called often: at
    /// least as often as the simulation has frames. Returns how many it did.
    pub fn step(&mut self, simulation: &mut Simulation, session: &mut HostSession) -> u32 {
        self.step_to(simulation, session, |_, due| due)
    }

    /// The same for a game with a beat of its own: it is told the frame which is done and the one which is due by the clock of the
    /// session, and says up to which one it is to go.
    pub fn step_to(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        wanted: impl FnOnce(u64, u64) -> u64,
    ) -> u32 {
        self.hear_session(simulation, session);
        self.show_panels(simulation, session);
        let wanted = wanted(simulation.frames(), self.terms.frame_at(session.world_time()));
        let mut done = 0;
        while simulation.frames() < wanted && done < MOST_FRAMES {
            let time = self.terms.world_time(simulation.frames() + 1);
            show(simulation, session, time);
            self.show_people(simulation, session);
            simulation.step();
            let time = self.terms.world_time(simulation.frames());
            self.tell(simulation, session, time);
            tell_strikes(simulation, time, |contact| session.report_contact(contact));
            done += 1;
        }
        if done == 0 {
            // people walk while the world stands, too
            self.show_people(simulation, session);
            tell_person(simulation, session);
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
        if let Action::Cab { command, phase, .. } = action
            && let Some(meant) = simulation.meant_on_foot(HOST, *command, *phase)
        {
            return self.act(simulation, session, &meant);
        }
        simulation.may(HOST, action)?;
        simulation.can_reach(HOST, action)?;
        match action {
            Action::TakeCab { vehicle, cab } => {
                self.wanted = Some((*vehicle, *cab));
                session.take_train(*vehicle);
                // a train which moves here needs no word from anybody: the player has it before the next frame, as alone
                self.hear_session(simulation, session);
                Ok(())
            }
            Action::LeaveCab(_) => {
                self.wanted = None;
                let vehicle = simulation.desks().of_player(HOST).ok_or(Refusal::NoCab)?;
                session.leave_seat();
                if session.simulator(vehicle) == HOST {
                    return simulation.act(HOST, action);
                }
                // from the place beside a driver whose machine moves the train
                simulation.desks.drop_desk(vehicle);
                simulation.rail.out.push(Happening::CabLeft {
                    player: HOST,
                    vehicle,
                });
                Ok(())
            }
            Action::Cab {
                command,
                phase,
                value,
            } => match simulation.desks().of_player(HOST) {
                Some(vehicle) if session.simulator(vehicle) != HOST && !moves_the_clock(*command) => {
                    session.operate_as_host(super::operation_of(vehicle, *command, *phase, *value));
                    Ok(())
                }
                _ => simulation.act_from_afar(HOST, action),
            },
            Action::Weather(command) => {
                if simulation.locks(command) {
                    Err(Refusal::Locked)
                } else if session.publish(WorldChange::Weather((**command).clone())) {
                    Ok(())
                } else {
                    Err(Refusal::Impossible)
                }
            }
            _ => self.pass(simulation, session, HOST, action),
        }
    }

    /// The host's own player orders something without being there: from a map, or a list.
    pub fn order(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        action: &Action,
    ) -> Result<(), Refusal> {
        simulation.may(HOST, action)?;
        match action {
            // these go by a seat, and by the weather of all
            Action::TakeCab { .. } | Action::LeaveCab(_) | Action::Weather(_) => {
                self.act(simulation, session, action)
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
        self.packing.go_on(session);
        let now = session.world_time();
        let late: Vec<_> = self
            .waiting
            .extract_if(.., |(_, since)| now - *since > STATE_WITHIN)
            .collect();
        for (vehicles, _) in late {
            tracing::warn!("the state of a train didn't come, it goes on as it was seen");
            take(simulation, &vehicles, None, now, &mut self.told);
            self.join_what_waits(simulation);
            self.sit_down(simulation, session);
        }
        self.follow_players(simulation, session);
        self.follow_seats(simulation, session.seats().to_vec(), session);
    }

    fn take_event(&mut self, simulation: &mut Simulation, session: &mut HostSession, event: HostEvent) {
        match event {
            HostEvent::PlayerJoined { player } => {
                self.enter(simulation, session, player);
                self.others.push(event);
            }
            HostEvent::PlayerLeft { player, .. } => {
                self.others.push(event);
                simulation.leave(player);
                session.remove_walker(walker_of(player));
                self.seen.remove(&player);
                self.hurt.remove(&player);
                self.told_back.remove(&player);
                self.began.remove(&player);
            }
            HostEvent::WorldWanted => {
                // the routes aren't in the state of the world, for a game of before couldn't read it then
                self.dispatch = None;
                self.packing.begin(simulation, session);
            }
            HostEvent::TrainWanted { player, vehicle } => self.grant(simulation, session, player, vehicle),
            HostEvent::TrainMoved { vehicles, from, to } => {
                // what waited here for its state and has gone on to somebody else waits there
                self.wait_no_more(&vehicles);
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
                simulation.release_train(vehicle, self.of_lost);
            }
            HostEvent::TrainState { vehicles, state } => {
                // one which goes on here already isn't written over by who had it once
                let is_meant =
                    |(waiting, _): &mut (Vec<VehicleId>, f64)| waiting.iter().any(|id| vehicles.contains(id));
                let trains = self.waiting.extract_if(.., is_meant);
                let ready: Vec<VehicleId> = trains.flat_map(|(waiting, _)| waiting).collect();
                if ready.is_empty() {
                    tracing::debug!("the state of a train which waits for none");
                    return;
                }
                let parcel = Parcel::read(&state.state);
                let now = session.world_time();
                take(simulation, &ready, parcel, now, &mut self.told);
                self.join_what_waits(simulation);
                self.sit_down(simulation, session);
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
            HostEvent::Operate { by, operation } => {
                // whoever has just sat down is of the crew before their first word counts
                self.follow_seats(simulation, session.seats().to_vec(), session);
                self.operate(simulation, by, operation);
            }
            HostEvent::SeatAnswer { vehicle, result } => {
                self.wanted = self.wanted.filter(|(wanted, _)| *wanted == vehicle);
                match result {
                    TakeResult::Granted | TakeResult::Aboard => self.sit_down(simulation, session),
                    _ => {
                        self.wanted = None;
                        let why = Refusal::Taken;
                        simulation.rail.out.push(Happening::Refused { player: HOST, why });
                    }
                }
            }
            HostEvent::Contact { number, contact, .. } => {
                session.decide_contact(number, verdict(simulation, &contact));
            }
            HostEvent::Struck { verdict, own } => {
                if let Some(struck) = own {
                    carry_out(simulation, &verdict, struck);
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

    /// The host's own player has the seat they asked for, and sits down at the desk once the train is here, or beside its driver.
    fn sit_down(&mut self, simulation: &mut Simulation, session: &mut HostSession) {
        let Some((vehicle, cab)) = self.wanted else { return };
        if session.simulator(vehicle) != HOST {
            self.wanted = None;
            simulation.look_on(HOST, vehicle, cab);
            return;
        }
        let is_here = |known: &rsz_vehicle::world::WorldVehicle| !known.is_replica();
        if !simulation.vehicles().vehicle(vehicle).is_some_and(is_here) {
            // the state of the train is on its way
            return;
        }
        self.wanted = None;
        if let Err(why) = simulation.act_from_afar(HOST, &Action::TakeCab { vehicle, cab }) {
            session.leave_seat();
            simulation.rail.out.push(Happening::Refused { player: HOST, why });
        }
    }

    fn enter(&mut self, simulation: &mut Simulation, session: &HostSession, player: PlayerId) {
        let known = session.players().into_iter().find(|known| known.id == player);
        let Some(known) = known else { return };
        if simulation.folk().player(player).is_none() {
            let (position, yaw) = self.start_of(player);
            simulation.enter(
                Player {
                    id: player,
                    name: known.name.to_string(),
                    rights: rights_of(known.permissions),
                    outfit: player.0.into(),
                    remote: player != HOST,
                    keys: Default::default(),
                },
                position,
                yaw,
            );
        }
    }

    /// Where a player comes into the world: not into each other.
    fn start_of(&self, player: PlayerId) -> (DVec3, f64) {
        let (position, yaw) = self.start;
        // side by side as they look
        let aside = DVec3::new(-rsz_core::math::cos(yaw), 0.0, rsz_core::math::sin(yaw));
        (position + aside * 0.7 * f64::from(player.0 % 8), yaw)
    }

    /// Whoever comes in may begin in the cab of a vehicle nobody drives, once, instead of beside the track.
    fn begin_in_cab(
        &mut self,
        simulation: &mut Simulation,
        session: &mut HostSession,
        player: PlayerId,
        name: &str,
    ) {
        // once they may begin anywhere, and later take over what stands beside them
        let is_first = self.began.insert(player);
        let vehicle = simulation.vehicles().vehicles().find(|vehicle| {
            let known = vehicle.name();
            known.eq_ignore_ascii_case(name)
        });
        let vehicle = vehicle.map(|vehicle| vehicle.id());
        if !is_first && !vehicle.is_some_and(|vehicle| is_beside(simulation, session, player, vehicle)) {
            let refused = ToPlayer::Refused(Refusal::TooFar);
            session.tell_player(player, ASKING, write(&refused));
            return;
        }
        let is_free = |vehicle: VehicleId| {
            let mut seats = session.seats().iter();
            !seats.any(|seat| session.fleet().are_together(seat.vehicle, vehicle))
        };
        let cabs = [1, 2, 0].into_iter();
        let done = vehicle.filter(|vehicle| is_free(*vehicle)).and_then(|vehicle| {
            // the one somebody of the program drives from comes first
            let driven = simulation.vehicles().fleet().vehicle(vehicle)?.state.cab.occupied;
            let first = if driven < 0 { 2 } else { 1 };
            let cab = std::iter::once(first).chain(cabs).find(|cab| {
                let action = Action::TakeCab { vehicle, cab: *cab };
                simulation.may(player, &action).is_ok() && simulation.has_cab(vehicle, *cab)
            })?;
            let is_seated = simulation.seat_person(walker_of(player), vehicle, cab);
            is_seated.then_some((vehicle, cab))
        });
        let message = match done {
            Some((vehicle, cab)) => {
                // where they were before is of no interest any more
                self.seen.insert(player, session.time());
                self.seated.insert(player, (vehicle, session.time()));
                ToPlayer::Seated { vehicle, cab }
            }
            None => ToPlayer::Refused(Refusal::Taken),
        };
        session.tell_player(player, ASKING, write(&message));
    }

    /// Somebody had an accident and goes back to where they came in. Not again and again, or it would be a way to leap about.
    fn put_back(&mut self, simulation: &mut Simulation, session: &mut HostSession, player: PlayerId) {
        let now = session.time();
        if self.hurt.get(&player).is_some_and(|last| now - last < HURT_AGAIN) {
            return;
        }
        self.hurt.insert(player, now);
        let id = walker_of(player);
        let (position, yaw) = self.start_of(player);
        simulation.place_person(id, Frame::World, position, yaw);
        // what was on its way from the place of the accident is of no interest any more
        self.seen.insert(player, now);
        simulation.rail.out.push(Happening::Hurt(id));
        let back = ToPlayer::Back {
            frame: Frame::World,
            position,
            yaw,
        };
        session.tell_player(player, ASKING, write(&back));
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
            if let Some((vehicle, since)) = self.seated.get(&player).copied() {
                if motion.frame != Frame::Vehicle(vehicle) && now - since < SEATED_WITHIN {
                    // they said so before they heard that they sit there now
                    continue;
                }
                self.seated.remove(&player);
            }
            let state = walk_state(
                motion.frame,
                motion.position,
                DVec3::ZERO,
                (motion.yaw, motion.pitch),
                (motion.posture, motion.action),
            );
            let Some(mut state) = state else { continue };
            fit_seat(simulation.folk().world(), &mut state);
            // the first word of somebody is taken as it is: they were put there by this machine
            let passed = last.map_or(1.0, |last| motion.time - last).clamp(0.0, 2.0);
            self.seen.insert(player, motion.time.min(now + 1.0));
            if let Err(why) = simulation.folk.show(id, &state, passed) {
                if let Some((vehicle, cab)) = came_to_cab(simulation, session, player, &state)
                    && simulation.seat_person(id, vehicle, cab)
                {
                    continue;
                }
                tracing::debug!(player = player.0, "a person isn't believed: {why:?}");
                // once, and then again only when it can have come to them
                let told = self.told_back.get(&player).copied();
                if told.is_none_or(|told| now - told > BACK_AGAIN)
                    && let Some(walker) = simulation.folk().walker(id)
                {
                    tracing::warn!(player = player.0, "a person isn't believed: {why:?}");
                    self.told_back.insert(player, now);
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
        self.wait_no_more(&members);
        take(simulation, &members, parcel, session.world_time(), &mut self.told);
        self.join_what_waits(simulation);
    }

    /// These vehicles don't wait for their state any more. Others of their train still do.
    fn wait_no_more(&mut self, vehicles: &[VehicleId]) {
        for (waiting, _) in &mut self.waiting {
            waiting.retain(|id| !vehicles.contains(id));
        }
        self.waiting.retain(|(waiting, _)| !waiting.is_empty());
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
                let locked = match change {
                    WorldChange::Weather(command) => simulation.locks(command),
                    _ => false,
                };
                if !locked && session.publish(change.clone()) {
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
                // a role given since the last frame is known to who has it already
                self.follow_players(simulation, session);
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
                let is_theirs = |id| session.simulator(id) == by;
                if driver.vehicle == vehicle && drives_only(&driver, is_theirs) {
                    simulation.put_driver(vehicle, *driver);
                }
            }
            ToHost::ClickFromAfar(model, shift) => {
                let action = Action::Click { model, shift };
                let done = (simulation.may(by, &action))
                    .and_then(|()| simulation.is_near_anybody(model))
                    .and_then(|()| self.pass(simulation, session, by, &action));
                if let Err(why) = done {
                    session.tell_player(by, ASKING, write(&ToPlayer::Refused(why)));
                }
            }
            ToHost::Hurt => self.put_back(simulation, session, by),
            ToHost::Role(role) => {
                let known = session.players().into_iter().find(|player| player.id == by);
                match known {
                    Some(known) if known.role == role => {}
                    Some(known) if known.permissions.covers(role.permissions()) => session.set_role(by, role),
                    Some(_) => {
                        // the last word counts, and nobody fills the list
                        self.wishes.retain(|(player, _)| *player != by);
                        self.wishes.push((by, role));
                    }
                    None => {}
                }
            }
            ToHost::Begin(name) => self.begin_in_cab(simulation, session, by, &name),
            ToHost::Inspect(vehicle) => self.inspecting.look(by, vehicle, session.time()),
            ToHost::Inspected(vehicle, inspection) => {
                self.pass_inspection(simulation, session, by, vehicle, *inspection);
            }
            // of their own train only
            ToHost::Desk(vehicle, news) if session.simulator(vehicle) == by => {
                self.heard.hear(simulation, by, vehicle, news);
            }
            ToHost::Said(telling) if session.simulator(telling.by) == by => {
                self.happenings.extend(self.heard.hear_driver(by, *telling));
            }
            ToHost::Desk(..) | ToHost::Said(_) => {}
            ToHost::Took(cell) => {
                if can_take(simulation, session, by, cell) {
                    simulation.take_cell(cell);
                } else {
                    tracing::debug!(
                        player = by.0,
                        cell = cell.0,
                        "a command isn't taken from so far away"
                    );
                }
            }
        }
    }
}

/// The cab somebody is in who didn't walk there: the keys for another cab, or the computer they look on at, took the desk they have along, and
/// them with it. Only within the train they have a desk of.
fn came_to_cab(
    simulation: &Simulation,
    session: &HostSession,
    player: PlayerId,
    state: &WalkState,
) -> Option<(VehicleId, u8)> {
    let Frame::Vehicle(vehicle) = state.frame else {
        return None;
    };
    let Frame::Vehicle(before) = simulation.folk().walker(walker_of(player))?.frame else {
        return None;
    };
    let has_desk =
        session.simulator(vehicle) == player || simulation.desks().of_player(player) == Some(vehicle);
    if !has_desk || !simulation.vehicles().same_train(before, vehicle) {
        return None;
    }
    let form = simulation.folk().world().vehicle(vehicle)?.walk();
    match state.posture {
        Posture::Sitting(seat) => Some((vehicle, form.seats.get(usize::from(seat))?.driver.unwrap_or(0))),
        // one without any seat has them stand in the middle
        _ => {
            let middle = form.place_for(0)?;
            (middle.distance(state.position) < AT_THE_MIDDLE).then_some((vehicle, 0))
        }
    }
}

/// Whether a player on foot is near enough to a vehicle to take its train over from the list of trains.
fn is_beside(simulation: &Simulation, session: &HostSession, player: PlayerId, vehicle: VehicleId) -> bool {
    let drives = session.seats().iter().any(|seat| seat.player == player);
    let place = || {
        let motion = session.board().walker(walker_of(player))?;
        let pose = simulation.view().frame(motion.frame)?;
        Some(pose.0.to_parent(motion.position))
    };
    let train = || Some(simulation.vehicles().vehicle(vehicle)?.state.frame.position);
    !drives
        && place()
            .zip(train())
            .is_some_and(|(place, train)| place.distance(train) <= TAKEN_OVER_FROM)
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
        | Action::Faults { vehicle, .. }
        | Action::RepairCoupler { vehicle, .. }
        | Action::Tend { vehicle, .. } => Some(*vehicle),
        Action::Instruct(what) => what.vehicle(),
        // who serves a train is known to the machine which leads, wherever the train moves
        Action::Conduct { vehicle, what } => {
            matches!(what, Conducting::OpenDoors(_) | Conducting::CloseDoors).then_some(*vehicle)
        }
        _ => None,
    }
}
