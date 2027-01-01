// SPDX-License-Identifier: MPL-2.0
//! The simulation of a machine which plays along: it moves the train and the person of its player, and shows everything else as the
//! machine which leads tells it.

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{Frame, InstanceId, PlayerId, VehicleId};
use rsz_events::Effect;
use rsz_net::channel::ChannelId;
use rsz_net::client::{ClientEvent, ClientSession, ClientStage};
use rsz_net::fleet::Coupling;
use rsz_net::message::{CouplingChange, LeaveMode, OrderRefusal, RadioSignal, TakeResult, WorldChange};
use rsz_net::roles::Role;
use rsz_net::weather::WeatherNews;
use rsz_vehicle::world::network::{Limits, check};
use rsz_vehicle_def::fiz::Couplings;

use super::contact::{carry_out, tell_strikes};
use super::host::{rights_of, vehicle_of};
use super::line::{
    Told, follow_change, give_up, pack, set_coupling, show, show_people, take, tell_couplings, tell_person,
};
use super::operation_of;
use super::parcel::{
    ASKING, Cells, Effects, MOVEMENTS, OfVehicles, PARTS, Parcel, Terms, ToHost, ToPlayer, VERSION, read,
    write,
};
use crate::action::{Action, Leaving, Refusal, Rights};
use crate::happening::Happening;
use crate::load::Content;
use crate::movement::Movement;
use crate::objects::PartPose;
use crate::people::{Player, walker_of};
use crate::save::{RestoreError, Saved};
use crate::sim::railway::RADIO_STOP_REACH;
use crate::sim::{Simulation, moves_the_clock};

/// The machine which leads hears of the driver once in so many frames: it is what the signals and events ask him.
const DRIVER_EVERY: u64 = 25;
/// Somebody who asked for a train may ask again after so long \[s\]. The host waits 3 s for the machine which has it.
const ANSWERED_WITHIN: f64 = 8.0;
/// A coupling which nobody confirms is given up after so long \[s\].
const COUPLING_WITHIN: f64 = 12.0;
/// A clock which leaps farther than this is followed at once \[frames\].
const LEAP: u64 = 500;
/// The most simulation frames a client catches up in a single call, so a slow machine does not stall its runner thread.
const MOST_CLIENT_FRAMES: u32 = 6;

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
    /// The world is on its way: the first one, or another after the connection was lost. The simulation at hand stands still.
    waits: bool,
    /// What came of the wish to begin in a cab.
    began: Option<bool>,
    /// The seat the host has put the player on, until the game has taken it.
    seated: Option<(VehicleId, u8)>,
    /// The host has put the player's person somewhere.
    placed: Option<(Frame, DVec3, f64)>,
    /// News of the weather which came before the world.
    weather: Vec<WeatherNews>,
    told: Told,
    /// The cab the player has asked for.
    wanted: Option<(VehicleId, u8)>,
    /// When they did \[s\].
    asked: f64,
    /// ... because they sat there before the train went to another machine for a while.
    again: bool,
    /// Couplings of the own train with others which wait till all of it is here, and since when.
    couplings: Vec<(CouplingChange, f64)>,
    happenings: Vec<Happening>,
    others: Vec<ClientEvent>,
    failed: Option<RestoreError>,
    /// When the host was last asked how the vehicle is whose panel is shown \[s\].
    pub(super) looked: f64,
    /// What was told of the own desk.
    desks: super::heard::Desks,
}

impl ClientBridge {
    /// For the scenery of the session, read by [`Terms::wish`]. Say [`ClientSession::ready`] then, and the world comes.
    pub fn new(content: Arc<Content>, terms: Terms) -> Self {
        Self {
            content,
            terms,
            simulation: None,
            waits: true,
            began: None,
            seated: None,
            placed: None,
            weather: Vec::new(),
            told: Told::default(),
            wanted: None,
            asked: f64::NEG_INFINITY,
            again: false,
            couplings: Vec::new(),
            happenings: Vec::new(),
            others: Vec::new(),
            failed: None,
            looked: f64::NEG_INFINITY,
            desks: Default::default(),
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

    /// Takes the simulation out, for a game which keeps it by itself: from then on it calls [`ClientBridge::step_with`] and
    /// [`ClientBridge::act_with`].
    pub fn take_simulation(&mut self) -> Option<Simulation> {
        self.simulation.take()
    }

    /// How far it is. A game which came back waits once more: until the world is there, it has the one it had.
    pub fn stage(&self) -> Stage {
        if self.waits {
            Stage::Waiting
        } else {
            Stage::Playing
        }
    }

    /// What everybody plays by.
    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// Where the host has put the player's person since this was asked last: the frame, the feet and where they look. The simulation has
    /// them there already; this is for a game which walks them itself.
    pub fn take_placed(&mut self) -> Option<(Frame, DVec3, f64)> {
        self.placed.take()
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
            let mut simulation = self.simulation.take();
            self.take_event(session, simulation.as_mut(), event);
            if simulation.is_some() {
                self.simulation = simulation;
            }
        }
        let Some(mut simulation) = self.simulation.take() else {
            return 0;
        };
        let wanted = self.terms.frame_at(session.world_time());
        let done = self.go_on(&mut simulation, session, wanted);
        self.simulation = Some(simulation);
        done
    }

    /// The same for a simulation the game keeps itself. It says up to which frame it is to go, for a game with a beat of its own;
    /// [`Terms::frame_at`] has the one it should be at.
    pub fn step_with(
        &mut self,
        simulation: &mut Simulation,
        session: &mut ClientSession,
        wanted: impl FnOnce(u64, u64) -> u64,
    ) -> u32 {
        while let Some(event) = session.next_event() {
            self.take_event(session, Some(&mut *simulation), event);
        }
        let due = self.terms.frame_at(session.world_time());
        let wanted = wanted(simulation.frames(), due);
        self.go_on(simulation, session, wanted)
    }

    fn go_on(&mut self, simulation: &mut Simulation, session: &mut ClientSession, wanted: u64) -> u32 {
        if session.stage() != ClientStage::Playing || self.waits {
            return 0;
        }
        self.join_what_waits(simulation, session);
        self.look_on_again(simulation, session);
        self.ask_for_panel(simulation, session);
        super::follow_seats(simulation, session.seats(), session.fleet(), |id| {
            session.is_own(id)
        });
        let behind = wanted.saturating_sub(simulation.frames());
        let leap_on_foot = behind > 1
            && session.own_vehicles().is_empty()
            && simulation.folk().is_shown(walker_of(session.player()));
        if behind > LEAP || leap_on_foot {
            // the machine slept, the time went on without it, or it has no train of its own to catch up
            simulation.leap_to(wanted - 1);
        }
        let mut done = 0;
        while simulation.frames() < wanted && done < MOST_CLIENT_FRAMES {
            let time = self.terms.world_time(simulation.frames() + 1);
            show(simulation, session, time);
            show_people(simulation, session);
            simulation.step();
            self.tell(simulation, session);
            self.happenings.append(&mut simulation.rail.out);
            done += 1;
        }
        if done == 0 {
            // people walk while the world stands, too
            show_people(simulation, session);
            tell_person(simulation, session);
        }
        done
    }

    fn tell(&mut self, simulation: &mut Simulation, session: &mut ClientSession) {
        let time = self.terms.world_time(simulation.frames());
        self.told.tell(simulation, session, time);
        tell_strikes(simulation, time, |contact| session.report_contact(contact));
        self.told.rerailed.clear();
        let given = |happening: &Happening| matches!(happening, Happening::RadioStop { .. });
        if simulation.rail.out.iter().any(given) {
            session.send_radio_signal(RadioSignal::Stop);
        }
        for (vehicle, news) in self.desks.news(simulation, |id| session.is_own(id)) {
            session.tell(ASKING, write(&ToHost::Desk(vehicle, news)));
        }
        for telling in super::heard::said(simulation, &simulation.rail.out) {
            session.tell(ASKING, write(&ToHost::Said(Box::new(telling.clone()))));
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
        let mut simulation = self.simulation.take().ok_or(Refusal::NoPlayer)?;
        let done = self.act_with(&mut simulation, session, action);
        self.simulation = Some(simulation);
        done
    }

    /// The same for a simulation the game keeps itself.
    pub fn act_with(
        &mut self,
        simulation: &mut Simulation,
        session: &mut ClientSession,
        action: &Action,
    ) -> Result<(), Refusal> {
        if self.waits {
            return Err(Refusal::NoPlayer);
        }
        let me = session.player();
        follow_rights(simulation, session);
        if let Action::Cab { command, phase, .. } = action
            && let Some(meant) = simulation.meant_on_foot(me, *command, *phase)
        {
            return self.act_with(simulation, session, &meant);
        }
        simulation.may(me, action)?;
        simulation.can_reach(me, action)?;
        let mut done = match action {
            Action::TakeCab { vehicle, cab } => {
                let is_asked = self.wanted.is_some_and(|(wanted, _)| wanted == *vehicle)
                    && session.time() - self.asked < ANSWERED_WITHIN;
                if session.is_own(*vehicle) {
                    simulation.act(me, action)
                } else if is_asked {
                    // the train is on its way: the host would take another word for the wish to sit beside its driver
                    self.wanted = Some((*vehicle, *cab));
                    Ok(())
                } else if session.take_train(*vehicle) {
                    self.asked = session.time();
                    self.wanted = Some((*vehicle, *cab));
                    self.again = false;
                    Ok(())
                } else {
                    Err(Refusal::Impossible)
                }
            }
            Action::LeaveCab(leaving) => {
                (self.wanted, self.again) = (None, false);
                leave(simulation, session, &self.terms, *leaving, &mut self.told)
            }
            Action::Cab {
                command,
                phase,
                value,
            } => match simulation.desks().of_player(me) {
                Some(vehicle) if !session.is_own(vehicle) && !moves_the_clock(*command) => {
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
            // the lever of a desk goes by the seat, too; beside somebody else it does nothing
            Action::Power(_) => match simulation.desks().of_player(me) {
                Some(vehicle) if !session.is_own(vehicle) => Err(Refusal::Elsewhere),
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
                if simulation.locks(command) {
                    Err(Refusal::Locked)
                } else if session.change(WorldChange::Weather((**command).clone())) {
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
        for happening in simulation.rail.out.drain(..) {
            match happening {
                // the clock was moved on by a key: it is that of all, so the host does it
                Happening::WeatherAsked(command) => {
                    if !session.change(WorldChange::Weather(command)) {
                        done = Err(Refusal::Impossible);
                    }
                }
                other => self.happenings.push(other),
            }
        }
        done
    }

    /// The player orders something without being there: from a map, or a list. Only the right counts then.
    pub fn order(&mut self, session: &mut ClientSession, action: &Action) -> Result<(), Refusal> {
        let mut simulation = self.simulation.take().ok_or(Refusal::NoPlayer)?;
        let done = self.order_with(&mut simulation, session, action);
        self.simulation = Some(simulation);
        done
    }

    /// The same for a simulation the game keeps itself. The host does it. What isn't a matter of the scenery is as with
    /// [`ClientBridge::act_with`].
    pub fn order_with(
        &mut self,
        simulation: &mut Simulation,
        session: &mut ClientSession,
        action: &Action,
    ) -> Result<(), Refusal> {
        follow_rights(simulation, session);
        // the host looks as well, but nobody would hear of it here
        simulation.may(session.player(), action)?;
        let change = match action {
            Action::Switch { track, path } => WorldChange::Switch {
                track: *track,
                position: *path,
            },
            Action::Event(event) => WorldChange::Event {
                event: *event,
                activator: None,
                delay: 0.0,
                choice: 0,
            },
            Action::RadioStop(_) => WorldChange::StopAll,
            Action::Remove(vehicle) => WorldChange::Removed { vehicle: *vehicle },
            Action::Click { model, shift } => {
                if self.waits {
                    return Err(Refusal::NoPlayer);
                }
                simulation.is_near_anybody(*model)?;
                session.tell(ASKING, write(&ToHost::ClickFromAfar(*model, *shift)));
                return Ok(());
            }
            _ => return self.act_with(simulation, session, action),
        };
        if self.waits || !session.change(change) {
            return Err(Refusal::Impossible);
        }
        Ok(())
    }

    /// The player's person had an accident. The host puts them back to where they came in: [`ClientBridge::take_placed`] tells when.
    pub fn hurt(&mut self, session: &mut ClientSession) {
        session.tell(ASKING, write(&ToHost::Hurt));
    }

    /// Asks to begin at the desk of a vehicle, by its name, right after coming in, or later to take over one which is near. [`ClientBridge::began`] tells what came of it: then the
    /// person sits there, and still has to take the cab.
    pub fn begin_in(&mut self, session: &mut ClientSession, vehicle: &str) {
        self.began = None;
        session.tell(ASKING, write(&ToHost::Begin(vehicle.to_owned())));
    }

    /// Whether the player sits in the cab they wanted to begin in. Nothing: no word came yet.
    pub fn began(&self) -> Option<bool> {
        self.began
    }

    /// The seat the host has put the player on since this was asked last, for a game which walks them itself.
    pub fn take_seated(&mut self) -> Option<(VehicleId, u8)> {
        self.seated.take()
    }

    /// Asks the host for another role.
    pub fn ask_role(&mut self, session: &mut ClientSession, role: Role) {
        session.tell(ASKING, write(&ToHost::Role(role)));
    }

    // --- from the session --------------------------------------------------------------------------------------------

    fn take_event(
        &mut self,
        session: &mut ClientSession,
        simulation: Option<&mut Simulation>,
        event: ClientEvent,
    ) {
        match event {
            ClientEvent::World(state) => {
                self.failed = None;
                let bytes = state.section(ChannelId::WORLD, VERSION).unwrap_or_default();
                let begun =
                    Saved::from_bytes(bytes).and_then(|saved| Simulation::restore(&self.content, &saved));
                match begun {
                    Ok(new) => {
                        let new = self.begin(session, new);
                        match simulation {
                            Some(old) => *old = new,
                            None => self.simulation = Some(new),
                        }
                    }
                    Err(error) => {
                        tracing::error!("the world of the session can't be made: {error}");
                        self.failed = Some(error);
                    }
                }
            }
            ClientEvent::Weather(news) => match simulation.filter(|_| !self.waits) {
                Some(simulation) => simulation.sky.take(&news),
                None => self.weather.push(news),
            },
            ClientEvent::ConnectionLost => {
                // the machine which leads has the train meanwhile
                if let Some(simulation) = simulation {
                    self.remember_seat(simulation, session);
                    let own: Vec<VehicleId> = simulation
                        .vehicles()
                        .own_vehicles()
                        .map(|vehicle| vehicle.id())
                        .collect();
                    give_up(simulation, &own, &mut self.told);
                }
                self.others.push(event);
            }
            ClientEvent::Returned { kept, .. } => {
                // everything comes anew; until then what was there is still to be seen
                self.waits = true;
                if !kept {
                    self.wanted = None;
                    self.again = false;
                }
                self.weather.clear();
                self.others.push(event);
            }
            _ => match simulation.filter(|_| !self.waits) {
                Some(simulation) => {
                    self.take_playing(session, simulation, event);
                    self.happenings.append(&mut simulation.rail.out);
                }
                None => self.others.push(event),
            },
        }
    }

    /// The player stays on their seat while the train is with another machine, and has the desk again when it is back.
    fn remember_seat(&mut self, simulation: &Simulation, session: &ClientSession) {
        let vehicle = simulation.desks().of_player(session.player());
        let desk = vehicle.and_then(|id| Some((id, simulation.desks().get(id)?.place)));
        if desk.is_some() {
            self.wanted = desk;
            self.again = true;
        }
    }

    /// The train the player sat in goes on under another driver: they look on.
    fn look_on_again(&mut self, simulation: &mut Simulation, session: &ClientSession) {
        let Some((vehicle, cab)) = self.wanted.filter(|_| self.again) else {
            return;
        };
        let me = session.player();
        let seated = session.seats().iter().find(|seat| seat.player == me);
        match seated {
            Some(seat) if !seat.absent && session.simulator(vehicle) != me => {
                (self.wanted, self.again) = (None, false);
                simulation.look_on(me, vehicle, cab);
            }
            Some(_) => {}
            None => (self.wanted, self.again) = (None, false),
        }
    }

    fn begin(&mut self, session: &ClientSession, mut simulation: Simulation) -> Simulation {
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
        self.waits = false;
        let mut settings = *simulation.vehicles().settings();
        settings.replicas_collide = session.welcome().is_none_or(|welcome| welcome.collisions);
        simulation.rail.vehicles.set_settings(settings);
        follow_players(&mut simulation, session);
        simulation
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
                // they asked once more while the train was on its way to them: it is theirs, and nobody sits there to look on beside
                TakeResult::Aboard if session.simulator(vehicle) == session.player() => {}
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
            ClientEvent::TrainLost { vehicles, .. } => {
                let vehicle = simulation.desks().of_player(session.player());
                if vehicle.is_some_and(|vehicle| vehicles.contains(&vehicle)) {
                    self.remember_seat(simulation, session);
                }
                self.send_away(simulation, session, &vehicles);
            }
            ClientEvent::Changed { change, .. } => self.follow(simulation, session, &change),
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
            ClientEvent::Struck { verdict, own } => {
                if let Some(struck) = own {
                    carry_out(simulation, &verdict, struck);
                }
            }
            ClientEvent::Operate { by, operation } => {
                // whoever has just sat down is of the crew before their first word counts
                super::follow_seats(simulation, session.seats(), session.fleet(), |id| {
                    session.is_own(id)
                });
                super::operate(simulation, by, &operation);
            }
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
        self.again = false;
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
        // what was coupled or parted in this very moment is known before the state comes, which says it of these vehicles only
        tell_couplings(simulation, session);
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
            let is_replica = |id| {
                let known = simulation.vehicles().vehicle(id);
                known.is_some_and(|vehicle| vehicle.is_replica())
            };
            let known = session.fleet().get(*vehicle).and_then(|known| known.ends[*end]);
            let is_agreed = known.is_some_and(|known| known.other == with.other);
            if is_agreed && is_replica(*vehicle) && is_replica(with.other) {
                // the driver with the older seat has both of them now
                set_coupling(&mut simulation.rail.vehicles, *vehicle, *end, known);
                return false;
            }
            if is_agreed && session.is_own(*vehicle) && session.is_own(with.other) {
                set_coupling(&mut simulation.rail.vehicles, *vehicle, *end, Some(*with));
                simulation.recount_train(*vehicle);
                return false;
            }
            now - *since < COUPLING_WITHIN
        });
    }

    /// Carries out a change of the world.
    fn follow(&mut self, simulation: &mut Simulation, session: &ClientSession, change: &WorldChange) {
        if follow_change(simulation, change) {
            return;
        }
        let rail = &mut simulation.rail;
        match change {
            WorldChange::Coupling(joined @ CouplingChange::Joined { vehicle, end, with }) => {
                let is_replica = |id| {
                    let known = rail.vehicles.vehicle(id);
                    known.is_some_and(|vehicle| vehicle.is_replica())
                };
                if is_replica(*vehicle) == is_replica(with.other) {
                    set_coupling(&mut rail.vehicles, *vehicle, *end, Some(*with));
                } else {
                    // the state of one of them is still on its way here
                    self.couplings.push((*joined, session.world_time()));
                }
            }
            WorldChange::Coupling(CouplingChange::Parted { vehicle, end, .. }) => {
                // the host says how it really is: what was asked for isn't
                self.couplings.retain(|(own, _)| own.vehicle() != *vehicle);
                set_coupling(&mut rail.vehicles, *vehicle, *end, None);
            }
            WorldChange::Switch { track, position } if rail.network.state(*track).set != *position => {
                rail.throw(*track, (*position).into(), None, None);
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
                        Effect::DriverCommand { vehicle, .. }
                        | Effect::VehicleCommand { vehicle, .. }
                        | Effect::Timetable { vehicle, .. } => !session.is_own(*vehicle),
                        Effect::Crew { .. } => true,
                        _ => false,
                    };
                    if !is_for_others {
                        simulation.rail.carry_out(effect);
                    }
                }
                simulation.settle_events();
            }
            MOVEMENTS => {
                if let Some((model, movement)) = read::<(InstanceId, Movement)>(data) {
                    simulation.rail.objects.show_movement(model, movement);
                }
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
                Some(ToPlayer::Inspect(vehicle)) => {
                    super::inspecting::tell_of_own(simulation, session, vehicle);
                }
                Some(ToPlayer::Inspected(vehicle, inspection)) => {
                    simulation.hear_inspection(vehicle, *inspection);
                }
                Some(ToPlayer::Desk(vehicle, news)) => super::heard::take(simulation, vehicle, &news),
                Some(ToPlayer::Said(telling)) => {
                    let heard = super::heard::heard_of(simulation, *telling);
                    self.happenings.extend(heard);
                }
                Some(ToPlayer::Refused(why)) => {
                    if self.began.is_none() {
                        self.began = Some(false);
                    }
                    self.refuse(session, why);
                }
                Some(ToPlayer::Seated { vehicle, cab }) => {
                    if simulation.seat_person(walker_of(session.player()), vehicle, cab) {
                        self.began = Some(true);
                        self.seated = Some((vehicle, cab));
                        // a word to stand elsewhere from before doesn't count any more
                        self.placed = None;
                    }
                }
                Some(ToPlayer::Back { frame, position, yaw }) if position.is_finite() && yaw.is_finite() => {
                    simulation.put_person_back(walker_of(session.player()), frame, position, yaw);
                    self.placed = Some((frame, position, yaw));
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
    tell_couplings(simulation, session);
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
    simulation.rail.out.push(Happening::CabLeft {
        player: session.player(),
        vehicle,
    });
    give_up(simulation, &own, told);
    Ok(())
}

/// The own player has the rights the session gives them now: a role may have come since the last frame.
fn follow_rights(simulation: &mut Simulation, session: &ClientSession) {
    let me = session.player();
    let known = session.players().iter().find(|player| player.id == me);
    if let (Some(known), Some(player)) = (known, simulation.player_mut(me)) {
        player.rights = rights_of(known.permissions);
    }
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
        OfVehicles::Rules(rules) => {
            let is_sound = check(&*rules, &Limits::STATE).is_ok();
            if is_sound {
                simulation.set_rules(*rules);
            } else {
                tracing::warn!("rules of the host which make no sense");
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
        OfVehicles::Duty(id, leader) => {
            let leader = leader.map(|leader| *leader);
            if check(&leader, &Limits::STATE).is_ok() {
                simulation.show_leader(id, leader);
            }
        }
        OfVehicles::Conductors(all) => simulation.rail.drivers.set_conductors(all.into_vec()),
        OfVehicles::Dispatch(news) => simulation.hear_dispatch(*news),
        // of the own desk it is known here already
        OfVehicles::Lights(id, lighting) => {
            let known = simulation.vehicles().vehicle(id);
            if known.is_some_and(|vehicle| vehicle.is_replica()) {
                simulation.cabs_heard.light(id, lighting);
            }
        }
    }
}
