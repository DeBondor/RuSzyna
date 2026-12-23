// SPDX-License-Identifier: MPL-2.0
//! The simulation of a machine which plays along: it moves the train and the person of its player, and shows everything else as the
//! machine which leads tells it.

use std::sync::Arc;

use rsz_core::{InstanceId, PlayerId, VehicleId};
use rsz_events::Effect;
use rsz_net::channel::ChannelId;
use rsz_net::client::{ClientEvent, ClientSession, ClientStage};
use rsz_net::fleet::Coupling;
use rsz_net::message::{CouplingChange, LeaveMode, OrderRefusal, RadioSignal, TakeResult, WorldChange};
use rsz_net::weather::WeatherNews;
use rsz_vehicle_def::fiz::Couplings;

use super::host::{rights_of, vehicle_of};
use super::line::{Told, follow_change, give_up, pack, set_coupling, show, show_people, take};
use super::parcel::{
    ASKING, Cells, Effects, OfVehicles, PARTS, Parcel, Terms, ToHost, ToPlayer, VERSION, read, write,
};
use super::{MOST_FRAMES, operation_of};
use crate::action::{Action, Leaving, Refusal, Rights};
use crate::happening::Happening;
use crate::load::Content;
use crate::objects::PartPose;
use crate::people::{Player, walker_of};
use crate::save::{RestoreError, Saved};
use crate::sim::Simulation;
use crate::sim::railway::RADIO_STOP_REACH;

/// The machine which leads hears of the driver once in so many frames: it is what the signals and events ask him.
const DRIVER_EVERY: u64 = 25;
/// A coupling which nobody confirms is given up after so long \[s\].
const COUPLING_WITHIN: f64 = 12.0;
/// A clock which leaps farther than this is followed at once \[frames\].
const LEAP: u64 = 500;

/// How far a machine is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The state of the world isn't there yet.
    Waiting,
    /// The simulation runs.
    Playing,
}

/// Joins the simulation of a player to a session somebody else leads.
pub struct ClientBridge {
    content: Arc<Content>,
    terms: Terms,
    simulation: Option<Simulation>,
    /// News of the weather which came before the world.
    weather: Vec<WeatherNews>,
    told: Told,
    /// The cab the player has asked for.
    wanted: Option<(VehicleId, u8)>,
    /// Couplings of the own train with others which wait till all of it is here, and since when.
    couplings: Vec<(CouplingChange, f64)>,
    happenings: Vec<Happening>,
    others: Vec<ClientEvent>,
    failed: Option<RestoreError>,
}

impl ClientBridge {
    /// For the scenery of the session, read by [`Terms::wish`]. Say [`ClientSession::ready`] then, and the world comes.
    pub fn new(content: Arc<Content>, terms: Terms) -> Self {
        Self {
            content,
            terms,
            simulation: None,
            weather: Vec::new(),
            told: Told::default(),
            wanted: None,
            couplings: Vec::new(),
            happenings: Vec::new(),
            others: Vec::new(),
            failed: None,
        }
    }

    /// The simulation, once it is there.
    pub fn simulation(&self) -> Option<&Simulation> {
        self.simulation.as_ref()
    }

    /// The same, to walk and to look around in it. What changes the world has to go by [`ClientBridge::act`].
    pub fn simulation_mut(&mut self) -> Option<&mut Simulation> {
        self.simulation.as_mut()
    }

    /// How far it is.
    pub fn stage(&self) -> Stage {
        if self.simulation.is_some() {
            Stage::Playing
        } else {
            Stage::Waiting
        }
    }

    /// Why the world couldn't be made of what came, if so.
    pub fn failure(&self) -> Option<&RestoreError> {
        self.failed.as_ref()
    }

    /// What happened since this was asked last.
    pub fn take_happenings(&mut self) -> Vec<Happening> {
        std::mem::take(&mut self.happenings)
    }

    /// What came from the session and isn't for the simulation: the talk, the radio, the end.
    pub fn take_events(&mut self) -> Vec<ClientEvent> {
        std::mem::take(&mut self.others)
    }

    /// Takes what came, takes the simulation on to the time of the session, and tells of the own train. To be called often. Returns how
    /// many frames were done.
    pub fn step(&mut self, session: &mut ClientSession) -> u32 {
        while let Some(event) = session.next_event() {
            self.take_event(session, event);
        }
        if session.stage() != ClientStage::Playing {
            return 0;
        }
        let Some(mut simulation) = self.simulation.take() else {
            return 0;
        };
        self.join_what_waits(&mut simulation, session);
        super::follow_seats(&mut simulation, session.seats(), session.fleet(), |id| {
            session.is_own(id)
        });
        let wanted = self.terms.frame_at(session.world_time());
        if wanted.saturating_sub(simulation.frames()) > LEAP {
            // the machine slept, or the time went on without it
            simulation.leap_to(wanted - 1);
        }
        let mut done = 0;
        while simulation.frames() < wanted && done < MOST_FRAMES {
            show(&mut simulation, session);
            show_people(&mut simulation, session);
            simulation.step();
            self.tell(&mut simulation, session);
            self.happenings.append(&mut simulation.rail.out);
            done += 1;
        }
        self.simulation = Some(simulation);
        done
    }

    fn tell(&mut self, simulation: &mut Simulation, session: &mut ClientSession) {
        let time = self.terms.world_time(simulation.frames());
        self.told.tell(simulation, session, time);
        self.told.rerailed.clear();
        let given = |happening: &Happening| matches!(happening, Happening::RadioStop { .. });
        if simulation.rail.out.iter().any(given) {
            session.send_radio_signal(RadioSignal::Stop);
        }
        for cell in std::mem::take(&mut simulation.rail.took) {
            session.tell(ASKING, write(&ToHost::Took(cell)));
        }
        if simulation.frames().is_multiple_of(DRIVER_EVERY)
            && let Some(vehicle) = simulation.desks().of_player(session.player())
            && session.is_own(vehicle)
            && let Some(driver) = simulation.driver(vehicle)
        {
            let message = ToHost::Driver(vehicle, Box::new(driver.clone()));
            session.tell(ASKING, write(&message));
        }
        if session.wants_checkpoint()
            && let Some(first) = session.own_vehicles().first().copied()
            && let Some(parcel) = pack(simulation, first, time)
        {
            session.checkpoint(write(&parcel));
        }
        if simulation.sky.session_state().is_some() && !simulation.sky.is_in_step() {
            session.ask_weather();
        }
    }

    /// The player does something: to their own train at once, to anything else by asking the machine which leads.
    pub fn act(&mut self, session: &mut ClientSession, action: &Action) -> Result<(), Refusal> {
        let me = session.player();
        let simulation = self.simulation.as_mut().ok_or(Refusal::NoPlayer)?;
        simulation.may(me, action)?;
        simulation.can_reach(me, action)?;
        let done = match action {
            Action::TakeCab { vehicle, cab } => {
                if session.is_own(*vehicle) {
                    simulation.act(me, action)
                } else if session.take_train(*vehicle) {
                    self.wanted = Some((*vehicle, *cab));
                    Ok(())
                } else {
                    Err(Refusal::Impossible)
                }
            }
            Action::LeaveCab(leaving) => leave(simulation, session, &self.terms, *leaving, &mut self.told),
            Action::Cab {
                command,
                phase,
                value,
            } => match simulation.desks().of_player(me) {
                Some(vehicle) if !session.is_own(vehicle) => {
                    // beside somebody else: their machine works the control, and shows it back
                    let operation = operation_of(vehicle, *command, *phase, *value);
                    if session.operate(operation) {
                        Ok(())
                    } else {
                        Err(Refusal::Elsewhere)
                    }
                }
                _ => simulation.act(me, action),
            },
            Action::Couple { vehicle, end } if session.is_own(*vehicle) => {
                let body = simulation.vehicles().fleet().vehicle(*vehicle);
                let neighbour = body.and_then(|body| body.state.neighbours[*end]);
                match neighbour {
                    Some(neighbour) if !session.is_own(neighbour.vehicle) => {
                        // the others get to know of it first, and the train comes here
                        let change = CouplingChange::Joined {
                            vehicle: *vehicle,
                            end: *end,
                            with: Coupling {
                                other: neighbour.vehicle,
                                other_end: neighbour.end,
                                flags: Couplings::COUPLER.0,
                            },
                        };
                        if session.change(WorldChange::Coupling(change)) {
                            self.couplings.push((change, session.world_time()));
                            Ok(())
                        } else {
                            Err(Refusal::Elsewhere)
                        }
                    }
                    _ => simulation.act(me, action),
                }
            }
            Action::Weather(command) => {
                if session.change(WorldChange::Weather((**command).clone())) {
                    Ok(())
                } else {
                    Err(Refusal::Impossible)
                }
            }
            _ => match vehicle_of(action) {
                Some(vehicle) if session.is_own(vehicle) => simulation.act(me, action),
                _ => {
                    // doors by hand are everybody's own: they are opened here and there
                    if let Action::Door { .. } = action {
                        let _ = simulation.act(me, action);
                    }
                    session.tell(ASKING, write(&ToHost::Act(action.clone())));
                    Ok(())
                }
            },
        };
        self.happenings.append(&mut simulation.rail.out);
        done
    }

    // --- from the session --------------------------------------------------------------------------------------------

    fn take_event(&mut self, session: &mut ClientSession, event: ClientEvent) {
        match event {
            ClientEvent::World(state) => {
                self.failed = None;
                let bytes = state.section(ChannelId::WORLD, VERSION).unwrap_or_default();
                let begun =
                    Saved::from_bytes(bytes).and_then(|saved| Simulation::restore(&self.content, &saved));
                match begun {
                    Ok(simulation) => self.begin(session, simulation),
                    Err(error) => {
                        tracing::error!("the world of the session can't be made: {error}");
                        self.failed = Some(error);
                    }
                }
            }
            ClientEvent::Weather(news) => match &mut self.simulation {
                Some(simulation) => simulation.sky.take(&news),
                None => self.weather.push(news),
            },
            ClientEvent::ConnectionLost => {
                // the machine which leads has the train meanwhile
                if let Some(simulation) = &mut self.simulation {
                    let own: Vec<VehicleId> = simulation
                        .vehicles()
                        .own_vehicles()
                        .map(|vehicle| vehicle.id())
                        .collect();
                    give_up(simulation, &own, &mut self.told);
                }
                self.others.push(event);
            }
            ClientEvent::Returned { .. } => {
                // everything comes anew
                self.simulation = None;
                self.weather.clear();
                self.others.push(event);
            }
            _ => match self.simulation.take() {
                Some(mut simulation) => {
                    self.take_playing(session, &mut simulation, event);
                    self.happenings.append(&mut simulation.rail.out);
                    self.simulation = Some(simulation);
                }
                None => self.others.push(event),
            },
        }
    }

    fn begin(&mut self, session: &ClientSession, mut simulation: Simulation) {
        let me = session.player();
        simulation.play_along(me);
        for news in std::mem::take(&mut self.weather) {
            simulation.sky.take(&news);
        }
        simulation
            .sky
            .begin_at(u64::from(crate::STEPS) * self.terms.begun);
        self.told = Told::default();
        self.couplings.clear();
        self.simulation = Some(simulation);
        self.follow_players(session);
    }

    fn follow_players(&mut self, session: &ClientSession) {
        let Some(simulation) = &mut self.simulation else {
            return;
        };
        follow_players(simulation, session);
    }

    fn take_playing(&mut self, session: &mut ClientSession, simulation: &mut Simulation, event: ClientEvent) {
        match event {
            ClientEvent::Players => {
                follow_players(simulation, session);
                self.others.push(ClientEvent::Players);
            }
            ClientEvent::TrainGranted { vehicles, state, .. } => {
                let parcel = if state.is_empty() {
                    None
                } else {
                    Parcel::read(&state)
                };
                take(
                    simulation,
                    &vehicles,
                    parcel,
                    session.world_time(),
                    &mut self.told,
                );
                self.join_what_waits(simulation, session);
                self.sit_down(simulation, session);
            }
            ClientEvent::SeatAnswer { vehicle, result } => match result {
                TakeResult::Granted => {}
                TakeResult::Aboard => {
                    if let Some((vehicle, cab)) = self.wanted.take() {
                        simulation.look_on(session.player(), vehicle, cab);
                    }
                }
                _ => {
                    self.wanted = None;
                    let why = match result {
                        TakeResult::UnknownVehicle | TakeResult::NoCab => Refusal::NoSuchThing,
                        TakeResult::NotAllowed => Refusal::NotAllowed,
                        TakeResult::Taken | TakeResult::Full => Refusal::Taken,
                        _ => Refusal::Impossible,
                    };
                    self.refuse(session, why);
                    self.others.push(ClientEvent::SeatAnswer { vehicle, result });
                }
            },
            ClientEvent::HandOver { .. } => {
                let vehicles = session.own_vehicles();
                self.send_away(simulation, session, &vehicles);
            }
            ClientEvent::TrainLost { vehicles, .. } => self.send_away(simulation, session, &vehicles),
            ClientEvent::Changed { change, .. } => self.follow(simulation, &change),
            ClientEvent::OrderRefused { ref change, why } => {
                if let WorldChange::Coupling(_) = change {
                    self.couplings.clear();
                }
                let why = match why {
                    OrderRefusal::NotAllowed => Refusal::NotAllowed,
                    OrderRefusal::Occupied => Refusal::Occupied,
                    OrderRefusal::Taken => Refusal::Taken,
                    OrderRefusal::TooOften | OrderRefusal::Impossible => Refusal::Impossible,
                };
                self.refuse(session, why);
            }
            ClientEvent::Operate { by, operation } => super::operate(simulation, by, &operation),
            ClientEvent::RadioSignal {
                signal: RadioSignal::Stop,
                distance,
                ..
            } => {
                let own = simulation.desks().of_player(session.player());
                let vehicle = own.and_then(|id| simulation.vehicles().vehicle(id));
                let place = vehicle.map(|vehicle| vehicle.state.frame.position);
                if let Some(place) = place.filter(|_| f64::from(distance) <= RADIO_STOP_REACH) {
                    simulation.rail.hear_radio_stop(&mut simulation.events, place);
                }
            }
            ClientEvent::Note { channel, data } => self.hear(simulation, session, channel, &data),
            ClientEvent::Shown { channel, key, data } if channel == PARTS => {
                if let Some(parts) = data.and_then(|data| read::<Vec<PartPose>>(&data)) {
                    simulation.rail.objects.show_parts(InstanceId(key), parts);
                }
            }
            other => self.others.push(other),
        }
    }

    fn refuse(&mut self, session: &ClientSession, why: Refusal) {
        self.happenings.push(Happening::Refused {
            player: session.player(),
            why,
        });
    }

    /// The train is here: whoever asked for it sits down at its desk.
    fn sit_down(&mut self, simulation: &mut Simulation, session: &mut ClientSession) {
        let me = session.player();
        let Some((vehicle, cab)) = self.wanted.take() else {
            return;
        };
        if !session.is_own(vehicle) {
            self.wanted = Some((vehicle, cab));
            return;
        }
        if let Err(why) = simulation.act_from_afar(me, &Action::TakeCab { vehicle, cab }) {
            self.refuse(session, why);
            let _ = leave(
                simulation,
                session,
                &self.terms,
                Leaving::ToComputer,
                &mut self.told,
            );
        }
    }

    fn send_away(
        &mut self,
        simulation: &mut Simulation,
        session: &mut ClientSession,
        vehicles: &[VehicleId],
    ) {
        let time = self.terms.world_time(simulation.frames());
        let state = vehicles
            .first()
            .and_then(|first| pack(simulation, *first, time))
            .map(|parcel| write(&parcel))
            .unwrap_or_default();
        session.hand_over(vehicles, state);
        give_up(simulation, vehicles, &mut self.told);
        for id in vehicles {
            simulation.desks.drop_desk(*id);
        }
    }

    fn join_what_waits(&mut self, simulation: &mut Simulation, session: &ClientSession) {
        let now = session.world_time();
        self.couplings.retain(|(change, since)| {
            let CouplingChange::Joined { vehicle, end, with } = change else {
                return false;
            };
            if session.is_own(*vehicle) && session.is_own(with.other) {
                set_coupling(&mut simulation.rail.vehicles, *vehicle, *end, Some(*with));
                simulation.recount_train(*vehicle);
                return false;
            }
            now - *since < COUPLING_WITHIN
        });
    }

    /// Carries out a change of the world.
    fn follow(&mut self, simulation: &mut Simulation, change: &WorldChange) {
        if follow_change(simulation, change) {
            return;
        }
        let rail = &mut simulation.rail;
        match change {
            WorldChange::Coupling(CouplingChange::Joined { vehicle, end, with }) => {
                set_coupling(&mut rail.vehicles, *vehicle, *end, Some(*with));
            }
            WorldChange::Coupling(CouplingChange::Parted { vehicle, end, .. }) => {
                // the host says how it really is: what was asked for isn't
                self.couplings.retain(|(own, _)| own.vehicle() != *vehicle);
                set_coupling(&mut rail.vehicles, *vehicle, *end, None);
            }
            WorldChange::Switch { track, position } => {
                if rail.network.state(*track).set != *position {
                    rail.throw(*track, (*position).into(), None, None);
                }
            }
            _ => {}
        }
    }

    fn hear(
        &mut self,
        simulation: &mut Simulation,
        session: &mut ClientSession,
        channel: ChannelId,
        data: &[u8],
    ) {
        match channel {
            ChannelId::EVENTS => {
                for effect in read::<Effects>(data).unwrap_or_default() {
                    // what is said to a train is for the machine which moves it
                    let is_for_others = match &effect {
                        Effect::DriverCommand { vehicle, .. } | Effect::VehicleCommand { vehicle, .. } => {
                            !session.is_own(*vehicle)
                        }
                        Effect::Crew { .. } => true,
                        _ => false,
                    };
                    if !is_for_others {
                        simulation.rail.carry_out(effect);
                    }
                }
                simulation.settle_events();
            }
            ChannelId::CELLS => {
                for (cell, contents) in read::<Cells>(data).unwrap_or_default() {
                    simulation
                        .events
                        .write_cell(cell, Some(&contents.text), contents.values.map(Some));
                }
            }
            ChannelId::ANIMALS => {
                if let Some(change) = read(data) {
                    simulation.wildlife.apply(&change);
                }
            }
            ChannelId::VEHICLES => {
                if let Some(news) = read::<OfVehicles>(data) {
                    follow_vehicles(simulation, session, news);
                }
            }
            ASKING => match read::<ToPlayer>(data) {
                Some(ToPlayer::Do(action)) => {
                    let done = simulation.act_as_asked(&action);
                    if let Err(why) = done {
                        tracing::debug!("what somebody asked of this train isn't done: {why:?}");
                    }
                }
                Some(ToPlayer::Refused(why)) => self.refuse(session, why),
                Some(ToPlayer::Back { frame, position, yaw }) if position.is_finite() && yaw.is_finite() => {
                    simulation.place_person(walker_of(session.player()), frame, position, yaw);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

/// Leaves the cab: the train goes to whoever has it then.
fn leave(
    simulation: &mut Simulation,
    session: &mut ClientSession,
    terms: &Terms,
    leaving: Leaving,
    told: &mut Told,
) -> Result<(), Refusal> {
    let mode = match leaving {
        Leaving::ToComputer => LeaveMode::ToComputer,
        Leaving::Braked => LeaveMode::Braked,
    };
    let vehicle = simulation
        .desks()
        .of_player(session.player())
        .ok_or(Refusal::NoCab)?;
    let own = session.own_vehicles();
    let state = own
        .first()
        .and_then(|first| pack(simulation, *first, terms.world_time(simulation.frames())))
        .map(|parcel| write(&parcel))
        .unwrap_or_default();
    if !session.leave_train(mode, state) {
        return Err(Refusal::Impossible);
    }
    simulation.desks.drop_desk(vehicle);
    give_up(simulation, &own, told);
    Ok(())
}

/// The people are those of the session.
fn follow_players(simulation: &mut Simulation, session: &ClientSession) {
    let me = session.player();
    let gone: Vec<PlayerId> = simulation
        .folk()
        .players()
        .map(|player| player.id)
        .filter(|id| !session.players().iter().any(|known| known.id == *id))
        .collect();
    for id in gone {
        simulation.folk.leave(id);
    }
    for known in session.players() {
        let rights = rights_of(known.permissions);
        if let Some(player) = simulation.player_mut(known.id) {
            player.rights = rights;
            continue;
        }
        let (position, yaw) = simulation
            .folk()
            .feet(walker_of(me))
            .map_or(Default::default(), |feet| (feet, 0.0));
        let player = Player {
            id: known.id,
            name: known.name.to_string(),
            rights: if known.id == me { rights } else { Rights::NONE },
            outfit: known.id.0.into(),
            remote: known.id != me,
            keys: Default::default(),
        };
        simulation.enter(player, position, yaw);
    }
}

fn follow_vehicles(simulation: &mut Simulation, session: &ClientSession, news: OfVehicles) {
    match news {
        OfVehicles::Placed(text) => {
            let content = Arc::clone(&simulation.content);
            let placed =
                crate::sim::placing::put_text(&content, &mut simulation.rail, &mut simulation.events, &text);
            for id in placed.unwrap_or_default() {
                simulation.rail.vehicles.set_replica(id, true);
            }
        }
        OfVehicles::Removed(id) => {
            simulation.desks.drop_desk(id);
            let rail = &mut simulation.rail;
            rail.vehicles.remove(&mut rail.network, id);
        }
        OfVehicles::Waits(id) => {
            let rail = &mut simulation.rail;
            rail.vehicles.wait_off_road(&mut rail.network, id);
        }
        OfVehicles::OnRoad {
            vehicle,
            track,
            distance,
            velocity,
        } => {
            let rail = &mut simulation.rail;
            rail.vehicles
                .put_on_road(&mut rail.network, vehicle, track, distance, velocity);
            rail.vehicles.set_replica(vehicle, true);
        }
        OfVehicles::Rerailed(id) => {
            if !session.is_own(id) {
                let rail = &mut simulation.rail;
                rail.vehicles.show_off_track(id, None, &rail.network);
            }
        }
        OfVehicles::Destination(id, boards) => {
            for (id, _) in crate::sim::placing::train_of(&simulation.rail, id) {
                match &boards {
                    Some((station, train)) => simulation.rail.vehicles.set_destination(id, station, train),
                    None => simulation.rail.vehicles.clear_destination(id),
                }
            }
        }
    }
}
