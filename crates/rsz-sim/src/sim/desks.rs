// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (process_commands: entervehicle), vehicle/cab/train.cpp (Init)
//! The cabs people drive from. Several may be at one desk: a control is let go when the last hand leaves it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rsz_ai::Orders;
use rsz_cab::{Cab, CabInput, CabMemory, CabRequest, CabSettings, Crew, RadioCall, Surroundings, carry_out};
use rsz_core::{PlayerId, VehicleId};
use rsz_events::Events;
use rsz_input::{Command, Phase};
use rsz_physics::VehicleCommand;
use rsz_vehicle::shake::heard_sway;
use rsz_vehicle::world::placing::Seat;
use rsz_vehicle_def::cab::CabPlace;
use serde::{Deserialize, Serialize};

use super::railway::Railway;
use super::sky::Sky;
use crate::action::{Leaving, Refusal};
use crate::happening::Happening;
use crate::load::kind::Kind;
use crate::rules::Rules;

/// The dirt road is of quality 20: the usual track.
const USUAL_QUALITY: i32 = 20;

/// A cab with somebody in it.
#[derive(Clone, Debug)]
pub struct Desk {
    /// Its controls, lamps, screens and sounds.
    pub cab: Cab,
    /// Its number: 1 the front one, 2 the rear one, 0 the one between them.
    pub place: u8,
    /// Who is there. The first one drives.
    pub crew: Vec<PlayerId>,
    /// Who holds what.
    held: BTreeMap<Command, BTreeSet<PlayerId>>,
    /// How far the vehicle had gone when the cab was told last \[m\].
    travelled: f64,
    /// The cab its controls were of when that was last looked at.
    shown: CabPlace,
}

/// A desk as it is saved: every lever, needle and lamp of it, and the time behind each button.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeskState {
    place: u8,
    crew: Vec<PlayerId>,
    held: Vec<(Command, Vec<PlayerId>)>,
    travelled: f64,
    cab: CabMemory,
}

/// So many of them are kept for whoever asks, and no more where nobody does.
const MOST_MOVED: usize = 256;

/// Somebody at a desk came to another cab without walking there: by the keys for it, or with the computer they look on at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moved {
    /// Who.
    pub player: PlayerId,
    /// The vehicle they are at the desk of now.
    pub vehicle: VehicleId,
    /// And its cab.
    pub cab: u8,
}

/// The cabs with people in them, by their vehicles.
#[derive(Clone, Debug, Default)]
pub struct Desks {
    by_vehicle: BTreeMap<VehicleId, Desk>,
    /// The settings a cab begins with.
    pub settings: CabSettings,
    /// A message is played on the channel of the radio the player of this machine listens to: whoever plays it says so here, and the
    /// lamp of the radio in the cab follows. The simulation itself doesn't go by it.
    pub is_radio_speaking: bool,
    /// Who came to another desk without walking there, since somebody asked.
    moved: Vec<Moved>,
    /// What somebody did at a desk of whom it isn't known yet that they sit there.
    #[cfg(feature = "net")]
    early: Vec<Early>,
}

/// A control worked by who isn't of the crew yet. In a session the news of who sits where and what they do come by themselves, and in
/// any order: a key which is pressed once and held would never be pressed.
#[cfg(feature = "net")]
#[derive(Clone, Debug)]
struct Early {
    player: PlayerId,
    input: CabInput,
    /// How long it has waited \[s\].
    waited: f64,
}

/// What was done early waits so long at most \[s\], and so much of it.
#[cfg(feature = "net")]
const EARLY_TIME: f64 = 2.0;
#[cfg(feature = "net")]
const MOST_EARLY: usize = 64;

/// The number the physics has for a cab.
fn occupied(cab: u8) -> i32 {
    match cab {
        0 => 0,
        2 => -1,
        _ => 1,
    }
}

fn place_of(cab: u8) -> CabPlace {
    CabPlace::from_number(occupied(cab))
}

/// The number a desk has for a cab.
fn number_of(place: CabPlace) -> u8 {
    match place {
        CabPlace::Front => 1,
        CabPlace::Middle => 0,
        CabPlace::Rear => 2,
    }
}

impl Desks {
    /// Without anybody, for a simulation with these rules.
    pub(crate) fn of(rules: &Rules) -> Self {
        let mut desks = Self::default();
        desks.settings.debug = rules.physics.debug;
        desks
    }

    /// The desk in a vehicle.
    pub fn get(&self, vehicle: VehicleId) -> Option<&Desk> {
        self.by_vehicle.get(&vehicle)
    }

    /// The same, to take its sounds and screens.
    pub fn get_mut(&mut self, vehicle: VehicleId) -> Option<&mut Desk> {
        self.by_vehicle.get_mut(&vehicle)
    }

    /// All of them, by their vehicles.
    pub fn iter(&self) -> impl Iterator<Item = (VehicleId, &Desk)> {
        self.by_vehicle.iter().map(|(id, desk)| (*id, desk))
    }

    /// The vehicle whose desk a player is at.
    pub fn of_player(&self, player: PlayerId) -> Option<VehicleId> {
        let mut desks = self.by_vehicle.iter();
        desks
            .find(|(_, desk)| desk.crew.contains(&player))
            .map(|(id, _)| *id)
    }

    /// Who came to another desk without walking there since this was last asked for: their seat is there now.
    pub fn take_moved(&mut self) -> Vec<Moved> {
        std::mem::take(&mut self.moved)
    }

    /// The keys for testing work do something from now on, or nothing any more, also at the desks with somebody at them.
    pub(crate) fn set_debug(&mut self, debug: bool) {
        self.settings.debug = debug;
        for desk in self.by_vehicle.values_mut() {
            desk.cab.settings.debug = debug;
        }
    }

    /// How fast the keys move a brake lever, and how far that of a valve with notches (`brakespeed`, `brakestep`), from now on.
    pub fn set_brake_keys(&mut self, speed: f64, step: f64) {
        for desk in self.by_vehicle.values_mut() {
            (desk.cab.settings.brake_speed, desk.cab.settings.brake_step) = (speed, step);
        }
        (self.settings.brake_speed, self.settings.brake_step) = (speed, step);
    }

    /// The vehicles there is somebody in.
    pub(crate) fn vehicles(&self) -> BTreeSet<VehicleId> {
        self.by_vehicle.keys().copied().collect()
    }

    /// Somebody sits down at a desk.
    pub(crate) fn take(
        &mut self,
        player: PlayerId,
        vehicle: VehicleId,
        cab: u8,
        kind: &Kind,
        rail: &mut Railway,
        events: &mut Events,
    ) -> Result<(), Refusal> {
        let own = rail.vehicles.vehicle(vehicle).ok_or(Refusal::NoSuchThing)?;
        if own.is_replica() {
            return Err(Refusal::Elsewhere);
        }
        if !own.stock.definition.is_drivable() {
            return Err(Refusal::NothingToDo);
        }
        let before = self.of_player(player);
        if let Some(desk) = self.by_vehicle.get_mut(&vehicle) {
            if desk.place != cab && desk.crew != [player] {
                return Err(Refusal::Taken);
            }
            if desk.place == cab {
                if !desk.crew.contains(&player) {
                    desk.crew.push(player);
                    if let Some(before) = before {
                        self.step_away(player, before, rail, events);
                    }
                    rail.out.push(Happening::CabTaken { player, vehicle });
                }
                return Ok(());
            }
        }
        // whose train it is: a person who sits elsewhere in it keeps it, the program gives it up
        let leader = rail.vehicles.driver_in_charge(vehicle).or_else(|| {
            let train = rail.vehicles.train(
                vehicle,
                rsz_core::End::Front,
                rsz_vehicle_def::fiz::Couplings::COUPLER,
            );
            let leads = |id: &VehicleId| rail.drivers.get(*id).is_some_and(|driver| driver.flags.primary);
            train.into_iter().map(|(id, _)| id).find(leads)
        });
        let led_by_person = leader
            .filter(|leader| Some(*leader) != before)
            .and_then(|leader| rail.drivers.get(leader))
            .is_some_and(|driver| driver.person && driver.vehicle != vehicle);
        let alone = before.is_some_and(|before| {
            self.by_vehicle
                .get(&before)
                .is_some_and(|desk| desk.crew == [player])
        });
        let same_train = before.is_some_and(|before| rail.vehicles.same_train(before, vehicle));
        if let Some(before) = before.filter(|_| alone && same_train) {
            // the driver goes to another cab of his train, and takes his duties with him
            let mut desk = self.by_vehicle.remove(&before).ok_or(Refusal::NoCab)?;
            desk.let_go(rail);
            desk.cab.move_to(
                rail.vehicles.fleet_mut(),
                vehicle,
                occupied(cab),
                Arc::clone(kind.cabs()),
            );
            desk.place = cab;
            desk.shown = desk.cab.place();
            desk.travelled = travelled(rail, vehicle);
            if before != vehicle {
                rail.with_drivers(events, |drivers, around| drivers.move_to(around, before, vehicle));
            }
            self.by_vehicle.insert(vehicle, desk);
            rail.out.push(Happening::CabTaken { player, vehicle });
            return Ok(());
        }
        if let Some(before) = before {
            self.step_away(player, before, rail, events);
        }
        let order = VehicleCommand::SetCabOccupied { cab: occupied(cab) };
        let _ = rail.vehicles.command(vehicle, order);
        let was_driven = rail.drivers.get(vehicle).is_some_and(|driver| !driver.person);
        if let Some(leader) = leader.filter(|leader| *leader != vehicle && !led_by_person) {
            // the program drove from another cab: the person has the train from here on
            rail.with_drivers(events, |drivers, around| drivers.move_to(around, leader, vehicle));
        }
        if rail.drivers.get(vehicle).is_none() {
            let seat = match (led_by_person, cab) {
                (true, _) => Seat::Rider,
                (false, 2) => Seat::RearCab,
                (false, _) => Seat::HeadCab,
            };
            rail.with_drivers(events, |drivers, around| {
                drivers.seat(around, vehicle, seat, true)
            });
        } else {
            rail.with_drivers(events, |drivers, around| {
                drivers.take_control(around, vehicle, false, false)
            });
        }
        let settings = self.settings;
        let cabs = Arc::clone(kind.cabs());
        let dimmer = dimmer_of(rail, vehicle);
        let mut entered = Cab::enter(rail.vehicles.fleet_mut(), vehicle, cabs, Crew::Person, settings)
            .ok_or(Refusal::NoSuchThing)?;
        if was_driven {
            entered.take_over(rail.vehicles.fleet_mut(), dimmer);
        }
        let channel = rail
            .drivers
            .get(vehicle)
            .map(|driver| driver.service.radio_channel);
        if let Some(channel) = channel.filter(|channel| *channel != entered.radio_channel()) {
            // the radio is on the channel whoever drove before left it on
            let tuned = CabInput::with(Command::RadioChannelSet, f64::from(channel));
            entered.receive(&tuned, rail.vehicles.fleet_mut());
        }
        rail.with_drivers(events, |drivers, around| {
            drivers.sync_reversers(around, vehicle);
            drivers.look_over(around, vehicle, Orders::WAIT);
        });
        self.by_vehicle.insert(
            vehicle,
            Desk {
                shown: entered.place(),
                cab: entered,
                place: cab,
                crew: vec![player],
                held: BTreeMap::new(),
                travelled: travelled(rail, vehicle),
            },
        );
        rail.out.push(Happening::CabTaken { player, vehicle });
        Ok(())
    }

    /// One of several at a desk goes, or the only one, who leaves the train standing as it is.
    fn step_away(&mut self, player: PlayerId, vehicle: VehicleId, rail: &mut Railway, events: &mut Events) {
        self.leave(player, vehicle, Leaving::Braked, rail, events);
    }

    /// Somebody gives a cab up. The train goes to the program, or is left braked, once nobody is at the desk any more.
    pub(crate) fn leave(
        &mut self,
        player: PlayerId,
        vehicle: VehicleId,
        leaving: Leaving,
        rail: &mut Railway,
        events: &mut Events,
    ) -> bool {
        let Some(desk) = self.by_vehicle.get_mut(&vehicle) else {
            return false;
        };
        let Some(at) = desk.crew.iter().position(|other| *other == player) else {
            return false;
        };
        desk.crew.remove(at);
        desk.release_all(player, rail);
        rail.out.push(Happening::CabLeft { player, vehicle });
        if !desk.crew.is_empty() {
            return true;
        }
        if let Some(mut desk) = self.by_vehicle.remove(&vehicle) {
            desk.cab.give_away(rail.vehicles.fleet_mut());
        }
        match leaving {
            Leaving::ToComputer => {
                rail.with_drivers(events, |drivers, around| {
                    // one it drives already goes on as it does
                    drivers.take_control(around, vehicle, true, false)
                });
            }
            Leaving::Braked => {
                rail.with_drivers(events, |drivers, around| drivers.remove_driver(around, vehicle));
            }
        }
        true
    }

    /// The desk goes with the train to another machine, or is gone with its vehicle.
    pub(crate) fn drop_desk(&mut self, vehicle: VehicleId) -> Option<Desk> {
        self.by_vehicle.remove(&vehicle)
    }

    /// Who is at a desk, the driver first. What those who are gone held is let go.
    #[cfg(feature = "net")]
    pub(crate) fn set_crew(&mut self, vehicle: VehicleId, crew: Vec<PlayerId>, rail: &mut Railway) {
        if let Some(desk) = self.by_vehicle.get_mut(&vehicle) {
            for gone in desk.crew.clone() {
                if !crew.contains(&gone) {
                    desk.release_all(gone, rail);
                }
            }
            desk.crew = crew;
            let is_of_crew = |early: &mut Early| desk.crew.contains(&early.player);
            let early: Vec<Early> = self.early.extract_if(.., is_of_crew).collect();
            for Early { player, input, .. } in early {
                desk.receive(player, &input, rail);
            }
        }
    }

    /// Keeps what somebody did at a desk they aren't known to sit at yet.
    #[cfg(feature = "net")]
    pub(crate) fn keep_early(&mut self, player: PlayerId, input: CabInput) {
        let is_sound = input.value.iter().all(|value| value.is_finite());
        if is_sound && self.early.len() < MOST_EARLY {
            self.early.push(Early {
                player,
                input,
                waited: 0.0,
            });
        }
    }

    /// Somebody sits at a desk of a train another machine moves: it only shows what is done there.
    #[cfg(feature = "net")]
    pub(crate) fn look_on(
        &mut self,
        player: PlayerId,
        vehicle: VehicleId,
        cab: u8,
        kind: &Kind,
        rail: &mut Railway,
    ) {
        let settings = self.settings;
        let cabs = Arc::clone(kind.cabs());
        let fleet = rail.vehicles.fleet_mut();
        let Some(mut shown) = Cab::enter(fleet, vehicle, cabs, Crew::Computer, settings) else {
            return;
        };
        shown.take_requests();
        shown.take_orders();
        self.by_vehicle.insert(
            vehicle,
            Desk {
                shown: shown.place(),
                cab: shown,
                place: cab,
                crew: vec![player],
                held: BTreeMap::new(),
                travelled: travelled(rail, vehicle),
            },
        );
        rail.out.push(Happening::CabTaken { player, vehicle });
    }

    /// Those who sit beside the driver of another machine see the lights as they are there.
    pub(crate) fn follow_lights(&mut self, rail: &Railway, lights: impl Fn(VehicleId) -> rsz_cab::Lighting) {
        for (id, desk) in &mut self.by_vehicle {
            let vehicle = rail.vehicles.vehicle(*id);
            if vehicle.is_some_and(|vehicle| vehicle.is_replica()) {
                desk.cab.set_lighting(lights(*id));
            }
        }
    }

    /// A command from somebody at a desk.
    pub(crate) fn receive(
        &mut self,
        player: PlayerId,
        vehicle: VehicleId,
        input: &CabInput,
        rail: &mut Railway,
    ) -> Result<(), Refusal> {
        let desk = self.by_vehicle.get_mut(&vehicle).ok_or(Refusal::NoCab)?;
        if !desk.crew.contains(&player) {
            return Err(Refusal::NoCab);
        }
        if input.value.iter().any(|value| !value.is_finite()) {
            return Err(Refusal::Impossible);
        }
        desk.receive(player, input, rail);
        Ok(())
    }

    /// All cabs go on by a frame, after the vehicles.
    pub(crate) fn step(&mut self, rail: &mut Railway, events: &mut Events, sky: &Sky, dt: f64) {
        #[cfg(feature = "net")]
        self.early.retain_mut(|early| {
            early.waited += dt;
            early.waited < EARLY_TIME
        });
        for (from, to) in rail.drivers.take_moves() {
            self.go_with_computer(from, to, rail);
        }
        let ids: Vec<VehicleId> = self.by_vehicle.keys().copied().collect();
        for id in ids {
            let Some(desk) = self.by_vehicle.get_mut(&id) else {
                continue;
            };
            if rail.vehicles.vehicle(id).is_none() {
                self.by_vehicle.remove(&id);
                continue;
            }
            let around = Surroundings {
                is_radio_speaking: self.is_radio_speaking,
                ..surroundings(rail, sky, id)
            };
            let now = travelled(rail, id);
            desk.cab.add_distance(now - desk.travelled, rail.vehicles.fleet());
            desk.travelled = now;
            desk.cab.update(rail.vehicles.fleet_mut(), &around, dt);
            let shown = desk.cab.place();
            if desk.shown != shown {
                // changed by its keys, by the computer, or at the machine which moves the train
                desk.shown = shown;
                if desk.place != number_of(shown) {
                    desk.place = number_of(shown);
                    self.moved.extend(desk.moved_to(id));
                    self.moved.truncate(MOST_MOVED);
                }
            }
            if let Some(driver) = rail.drivers.get_mut(id).filter(|driver| driver.person) {
                // the original has one channel for both: what he is asked to tune is done then
                driver.service.radio_channel = desk.cab.radio_channel();
            }
            // the vehicles have them already; another machine repeats them by the commands
            desk.cab.take_orders();
            for fault in desk.cab.take_faults() {
                tracing::debug!("a command of the cab: {fault}");
            }
            let requests = desk.cab.take_requests();
            if rail
                .vehicles
                .vehicle(id)
                .is_some_and(|vehicle| vehicle.is_replica())
            {
                // the machine which moves the train sees to them
                continue;
            }
            for request in requests {
                self.see_to(request, id, rail, events);
            }
        }
    }

    /// The computer drives on from another vehicle: whoever looks on at its desk goes with it (`ChangeCab`, `MoveToVehicle`). Nothing of
    /// the vehicle changes by it.
    fn go_with_computer(&mut self, from: VehicleId, to: VehicleId, rail: &mut Railway) {
        if !self.by_vehicle.contains_key(&from) {
            return;
        }
        let kind = rail.vehicles.vehicle(to);
        let Some(kind) = kind.and_then(|vehicle| rail.content.depot.of_stock(&vehicle.stock)) else {
            return;
        };
        let Some(mut desk) = self.by_vehicle.remove(&from) else {
            return;
        };
        desk.let_go(rail);
        if let Some(there) = self.by_vehicle.get_mut(&to) {
            // somebody looks on there already
            let crew = desk.crew.iter().filter(|player| !there.crew.contains(player));
            let crew: Vec<PlayerId> = crew.copied().collect();
            there.crew.extend(&crew);
            // those who were there before haven't moved
            let came = there.moved_to(to).filter(|moved| crew.contains(&moved.player));
            self.moved.extend(came);
            self.moved.truncate(MOST_MOVED);
            return;
        }
        let body = rail.vehicles.fleet().vehicle(to);
        let cab = body.map_or(0, |body| body.state.cab.occupied);
        let fleet = rail.vehicles.fleet_mut();
        desk.cab.move_to(fleet, to, cab, Arc::clone(kind.cabs()));
        // the computer knows which way it goes
        desk.cab.take_requests();
        desk.shown = desk.cab.place();
        desk.place = number_of(desk.shown);
        desk.travelled = travelled(rail, to);
        self.moved.extend(desk.moved_to(to));
        self.moved.truncate(MOST_MOVED);
        self.by_vehicle.insert(to, desk);
    }

    fn see_to(&mut self, request: CabRequest, desk: VehicleId, rail: &mut Railway, events: &mut Events) {
        // the driver looks his train over after it, whether anything came of it or not (`CheckVehicles`)
        let changes_train = match request {
            CabRequest::Couple(..) => Some(Orders::CONNECT),
            CabRequest::Uncouple(..) => Some(Orders::DISCONNECT),
            _ => None,
        };
        let rest = carry_out(request, &mut rail.vehicles);
        if let Some(work) = changes_train {
            rail.with_drivers(events, |drivers, around| drivers.look_over(around, desk, work));
        }
        let Some(rest) = rest else {
            return;
        };
        let position = rail
            .vehicles
            .vehicle(desk)
            .map(|vehicle| vehicle.state.frame.position)
            .unwrap_or_default();
        match rest {
            CabRequest::DirectionChanged(vehicle) => {
                rail.with_drivers(events, |drivers, around| {
                    drivers.direction_changed(around, vehicle)
                });
            }
            CabRequest::RadioStop(_) => rail.radio_stop(events, position),
            CabRequest::RadioStopTest(vehicle) => {
                rail.with_drivers(events, |drivers, around| drivers.radio_stop(around, vehicle));
            }
            CabRequest::RadioCall(from, call, channel) => {
                let call = match call {
                    RadioCall::One => 1,
                    RadioCall::Three => 3,
                };
                rail.out.push(Happening::RadioCall { from, channel, call });
                if rail.leads {
                    events.radio(rail, -i32::from(call), position);
                }
            }
            CabRequest::ComputerDrives(vehicle, on) => self.let_computer_drive(vehicle, on, rail, events),
            // a train whose tracks end too soon stays where it is
            CabRequest::MoveAlong(vehicle, distance) => {
                rail.vehicles.shift_train(&mut rail.network, vehicle, distance);
            }
            // whoever goes to another vehicle walks there, and takes its cab
            CabRequest::MoveTo(..) => {}
            other => tracing::debug!(?other, "nobody does what the cab asks for"),
        }
    }

    /// The computer is switched on or off at a desk. Switched on while it drives already it begins anew: it lets go of what it held, and
    /// wakes up (`aidriverenable`, `aidriverdisable`).
    fn let_computer_drive(&mut self, vehicle: VehicleId, on: bool, rail: &mut Railway, events: &mut Events) {
        let Some(drives) = rail.drivers.get(vehicle).map(|driver| !driver.person) else {
            return;
        };
        if !drives && !on {
            return;
        }
        rail.with_drivers(events, |drivers, around| {
            if drives && on {
                drivers.take_control(around, vehicle, false, false);
            }
            drivers.take_control(around, vehicle, on, false);
        });
        let dimmer = dimmer_of(rail, vehicle);
        if let Some(desk) = self.by_vehicle.get_mut(&vehicle) {
            let fleet = rail.vehicles.fleet_mut();
            if on {
                desk.cab.give_away(fleet);
            } else {
                desk.cab.take_over(fleet, dimmer);
            }
        }
    }

    pub(crate) fn save(&self) -> Vec<DeskState> {
        self.by_vehicle
            .values()
            .map(|desk| DeskState {
                place: desk.place,
                crew: desk.crew.clone(),
                held: desk
                    .held
                    .iter()
                    .map(|(command, who)| (*command, who.iter().copied().collect()))
                    .collect(),
                travelled: desk.travelled,
                cab: desk.cab.memory(),
            })
            .collect()
    }

    /// Sits everybody down again as they were. The vehicles stay as they are.
    pub(crate) fn restore(
        &mut self,
        states: &[DeskState],
        rail: &mut Railway,
        kind_of: impl Fn(&Railway, VehicleId) -> Option<Arc<Kind>>,
    ) {
        self.by_vehicle.clear();
        for state in states {
            let vehicle = state.cab.vehicle();
            let Some(kind) = kind_of(rail, vehicle) else {
                continue;
            };
            let cabs = Arc::clone(kind.cabs());
            let known = Cab::from_memory(rail.vehicles.fleet(), Arc::clone(&cabs), &state.cab);
            let (cab, held) = match known {
                Some(cab) => {
                    let held = state.held.iter();
                    let held = held.map(|(command, who)| (*command, who.iter().copied().collect()));
                    (cab, held.collect())
                }
                None => {
                    // its definition has changed since: a desk as one finds it, with the hands off it
                    tracing::warn!(
                        vehicle = vehicle.0,
                        "the desk has other controls than when it was saved"
                    );
                    let before = rail.vehicles.fleet().snapshot();
                    let settings = self.settings;
                    let fleet = rail.vehicles.fleet_mut();
                    let Some(mut cab) = Cab::enter(fleet, vehicle, cabs, Crew::Person, settings) else {
                        continue;
                    };
                    cab.take_requests();
                    cab.take_orders();
                    cab.noise_mut().take_cues();
                    if let Err(error) = fleet.restore(&before) {
                        tracing::error!("{error}");
                    }
                    (cab, BTreeMap::new())
                }
            };
            self.by_vehicle.insert(
                vehicle,
                Desk {
                    shown: cab.place(),
                    cab,
                    place: state.place,
                    crew: state.crew.clone(),
                    held,
                    travelled: state.travelled,
                },
            );
        }
    }
}

fn travelled(rail: &Railway, id: VehicleId) -> f64 {
    rail.vehicles
        .vehicle(id)
        .map_or(0.0, |vehicle| vehicle.state.travelled)
}

/// Where the dimmer of the headlights of a vehicle is.
fn dimmer_of(rail: &Railway, id: VehicleId) -> i32 {
    let body = rail.vehicles.fleet().vehicle(id);
    body.map_or(0, |body| body.state.electrics.lights.dimmer)
}

/// What the cab has to know of the world outside.
pub(super) fn surroundings(rail: &Railway, sky: &Sky, id: VehicleId) -> Surroundings {
    let time = sky.time();
    let vehicle = rail.vehicles.vehicle(id);
    let track = vehicle.and_then(|vehicle| rail.network.track(vehicle.track()?));
    let world = sky.world();
    Surroundings {
        hour: time.hour,
        minute: time.minute,
        second: time.second as u8,
        part_of_second: time.second.fract(),
        rain: if world.falling().is_snow() {
            0.0
        } else {
            world.falling_intensity().into()
        },
        overcast: world.overcast().into(),
        track_quality: track.map_or(USUAL_QUALITY, |track| track.quality),
        hunting: vehicle
            .zip(rail.vehicles.fleet().vehicle(id))
            .map_or(0.0, |(vehicle, body)| {
                heard_sway(&vehicle.stock.mmd.internal.shaking, &body.state)
            }),
        // the devices of a vehicle another machine moves stand still here
        heard: vehicle
            .filter(|vehicle| vehicle.is_replica())
            .and_then(|_| rail.vehicles.heard(id)),
        ..Surroundings::default()
    }
}

impl Desk {
    /// All of its crew are at this desk now.
    fn moved_to(&self, vehicle: VehicleId) -> impl Iterator<Item = Moved> + use<'_> {
        let cab = self.place;
        self.crew.iter().map(move |player| Moved {
            player: *player,
            vehicle,
            cab,
        })
    }

    fn receive(&mut self, player: PlayerId, input: &CabInput, rail: &mut Railway) {
        let command = input.command;
        match input.phase {
            Phase::Press => {
                let hands = self.held.entry(command).or_default();
                let is_first = hands.is_empty();
                // the notches of a wheel are presses of a controller without a release between them
                let is_another = hands.insert(player);
                // a second hand on a button changes nothing; a lever takes the value of whoever moves it
                if !is_first && is_another && input.value == [0.0; 2] {
                    return;
                }
            }
            Phase::Repeat => {}
            Phase::Release => {
                if let Some(hands) = self.held.get_mut(&command) {
                    hands.remove(&player);
                    if !hands.is_empty() {
                        return;
                    }
                }
                self.held.remove(&command);
            }
        }
        self.cab.receive(input, rail.vehicles.fleet_mut());
    }

    /// A player is gone: whatever only they held is let go.
    fn release_all(&mut self, player: PlayerId, rail: &mut Railway) {
        let own: Vec<Command> = self
            .held
            .iter()
            .filter(|(_, hands)| hands.contains(&player))
            .map(|(command, _)| *command)
            .collect();
        for command in own {
            self.receive(player, &CabInput::new(command, Phase::Release), rail);
        }
    }

    fn let_go(&mut self, rail: &mut Railway) {
        self.held.clear();
        self.cab.let_go(rail.vehicles.fleet_mut());
    }
}

/// Whether a vehicle has a cab of a number.
pub(crate) fn has_cab(kind: &Kind, cab: u8) -> bool {
    kind.stock.mmd.cabs.get(place_of(cab)).is_some()
}
