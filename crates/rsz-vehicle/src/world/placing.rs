// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp (Init, place_on_track), vehicle/dynamic/couplers.cpp (AttachNext), vehicle/dynamic/vehicletable.cpp (erase_disabled), simulation/simulationstateserializer.cpp (deserialize_dynamic, deserialize_endtrainset)
//! Putting vehicles on the tracks, by themselves and in the trains of a scenery, and taking them away.

use std::sync::Arc;

use rsz_brakes::HandlePosition;
use rsz_core::{End, Rng, TrackId, VehicleId};
use rsz_dynamics::coupler::CouplerType;
use rsz_physics::cab::state::Odometer;
use rsz_physics::couplers::coupling::Joining;
use rsz_physics::types::LampSet;
use rsz_physics::{Placement, VehicleCommand, VehicleInput};
use rsz_scenery::Trainset;
use rsz_track::{Effect, Follower, Network, Run, Track};
use rsz_vehicle_def::fiz::{Couplings, LocalBrakeKind};
use thiserror::Error;

use super::VehicleWorld;
use super::crew::Crew;
use super::forks::Forks;
use super::movement::train_of;
use super::stock::Stock;
use super::vehicle::{Contact, Sliding, WorldState, WorldVehicle};
use crate::destination::Destination;
use crate::joints::Joints;
use crate::num::keep;
use crate::odometer::{self, Store};
use crate::parameters::Parameters;
use crate::road::full_width;

/// The move which gives a vehicle just put down its place \[m\].
const NUDGE: f64 = 0.0001;
/// A trainset which stands on a track with an event for standing trains, and doesn't reach far enough onto it, is put here \[m\]:
/// sceneries were written for an engine of this half length.
const REACH_EVENT: f32 = 8.0;
/// A vehicle put into another one by less than this isn't moved out of it \[m\].
const SLIGHT: f32 = -0.001;
/// The notches of the independent brake of a vehicle on standby.
pub(super) const LOCAL_NOTCHES: f32 = 10.0;

/// Who sits in a vehicle of a scenery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Seat {
    /// Nobody.
    #[default]
    Nobody,
    /// A driver in the cab at the front of the vehicle: `headdriver`, or `1`.
    HeadCab,
    /// In the cab at its rear: `reardriver`, or `2`.
    RearCab,
    /// Somebody who only rides: `p`.
    Rider,
    /// Some other word. Nobody is made of it, but the vehicle is prepared as one with a driver.
    Other,
}

impl Seat {
    /// Of the word a scenery has.
    pub fn read(word: &str) -> Self {
        match word {
            "" | "passenger" | "nobody" => Self::Nobody,
            "headdriver" | "1" => Self::HeadCab,
            "reardriver" | "2" => Self::RearCab,
            "p" => Self::Rider,
            _ => Self::Other,
        }
    }

    /// The cab he sits in: 1 the front one, -1 the rear one.
    pub fn cab(self) -> i32 {
        match self {
            Self::HeadCab => 1,
            Self::RearCab => -1,
            _ => 0,
        }
    }
}

/// How a vehicle is put on the tracks.
#[derive(Clone, Debug)]
pub struct Placing {
    /// Its name. Of two vehicles with one name only the first is found by it.
    pub name: String,
    /// Its type.
    pub stock: Arc<Stock>,
    /// Its skin.
    pub skin: Option<String>,
    /// The track it is counted from.
    pub track: TrackId,
    /// Where its end nearer to the end of that track is, from the start of it \[m\]. May be past an end of the track.
    pub offset: f64,
    /// Its front looks to the start of the track.
    pub turned: bool,
    /// Towards the end of the track \[km/h\]. One which isn't 0 has the vehicle ready to go, however slow.
    pub velocity: f64,
    /// Who sits in it.
    pub seat: Seat,
    /// How much it carries.
    pub load_amount: f32,
    /// What it carries, empty for nothing.
    pub load: String,
    /// The settings after its coupling: [`Parameters`].
    pub parameters: String,
    /// What its board says.
    pub destination: String,
    /// Its odometer. None: made up from its name.
    pub odometer: Option<Odometer>,
}

impl Placing {
    /// A vehicle standing on a track, empty and with nobody in it.
    pub fn new(name: impl Into<String>, stock: Arc<Stock>, track: TrackId, offset: f64) -> Self {
        Self {
            name: name.into(),
            stock,
            skin: None,
            track,
            offset,
            turned: false,
            velocity: 0.0,
            seat: Seat::Nobody,
            load_amount: 0.0,
            load: String::new(),
            parameters: String::new(),
            destination: String::new(),
            odometer: None,
        }
    }
}

/// Why a vehicle can't be put on the tracks.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum PlacingError {
    /// The scenery has no such track.
    #[error("there is no track `{0}`")]
    NoTrack(String),
    /// Its place isn't a number, or its definition gives it no length.
    #[error("the vehicle `{0}` has no place on the track")]
    NoPlace(String),
}

/// What the driver of a train is to be told once it is put down.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// The driver's vehicle.
    pub driver: VehicleId,
    /// The name of the timetable; empty for a vehicle by itself.
    pub timetable: String,
    /// The speed with it \[km/h\], signed by the ends of the vehicle.
    pub velocity: f64,
}

/// A trainset put on the tracks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacedTrain {
    /// Its vehicles, in the order of the scenery. One which couldn't be put down is left out.
    pub vehicles: Vec<VehicleId>,
    /// The command `Timetable` for its driver.
    pub order: Option<Order>,
    /// What was wrong with those left out.
    pub errors: Vec<PlacingError>,
}

/// Where a road vehicle keeps to on a road \[m\], to the left of the middle.
fn lane_offset(track: &Track, width: f64, driving: bool) -> f64 {
    let road = f64::from(track.width);
    if road < 3.5 || track.lane {
        // a narrow one, or a lane gone along one way only: in the middle, standing or not
        0.0
    } else if driving {
        // up to 8 m in the middle of the lane, on wider ones 1.5 m off the middle of the road
        let free = 0.5 * road - width;
        if free > 1.5 {
            -0.5 * width - 0.75
        } else if free > 0.1 {
            -0.25 * road
        } else {
            -0.5 * width - 0.075
        }
    } else {
        // standing: with a wheel on the shoulder, but not on the pavement
        -0.5 * (full_width(track) - width) + 0.05
    }
}

/// The name of a vehicle of a scenery, empty for one without.
fn name_of(vehicle: &rsz_scenery::Vehicle) -> String {
    vehicle
        .node
        .name
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// Whether an effect of the tracks comes of putting a vehicle down as well as of its running: the events of the tracks and of their
/// sections do (`TIsolated::Modify`, called by `TTrackFollower::Init` and `Move`).
fn is_of_placing(effect: &Effect) -> bool {
    matches!(effect, Effect::Section { .. } | Effect::Event { .. })
}

impl VehicleWorld {
    /// Puts a vehicle on the tracks (`Init`). It isn't coupled with anything; [`VehicleWorld::place_trainset`] does it for a whole
    /// train of a scenery. The events of the tracks it is put over aren't set off.
    pub fn place(&mut self, network: &mut Network, placing: &Placing) -> Result<VehicleId, PlacingError> {
        let definition = &placing.stock.definition;
        let length = definition.length();
        let track = network
            .track(placing.track)
            .ok_or_else(|| PlacingError::NoTrack(placing.track.index().to_string()))?;
        if !placing.offset.is_finite() || !placing.velocity.is_finite() || length.is_nan() || length <= 0.0 {
            return Err(PlacingError::NoPlace(placing.name.clone()));
        }
        let parameters = Parameters::read(&placing.parameters);
        // nobody drives a vehicle prepared for being hauled dead, whatever its crew entry says: its cab can't be switched on, and a
        // driver in it would either take the train or be one more to be put to sleep
        let seat = match placing.seat {
            Seat::HeadCab | Seat::RearCab if parameters.hauled => Seat::Nobody,
            seat => seat,
        };
        let ready = placing.velocity != 0.0;
        let along = !placing.turned;
        let sign = if along { 1.0 } else { -1.0 };
        let mut offset = placing.offset;
        let on_road = definition.category_flag() & 2 != 0;
        let across = if on_road {
            lane_offset(track, definition.fiz.body.width, ready)
        } else {
            0.0
        };
        if on_road
            && offset < 0.0
            && network
                .onward(placing.track, network.state(placing.track).set & 1, 0)
                .is_none()
        {
            // before the start of a road with nothing there: taken as if it were after it
            offset = -offset;
        }
        let joint_distance = f64::from(track.joint_distance);
        // the dice of a vehicle come from its name, and those of no two may be the same
        let unique = if placing.name.is_empty() || self.find(&placing.name).is_some() {
            format!("{}#{}", placing.name, self.vehicles.len())
        } else {
            placing.name.clone()
        };
        let mut dice = Rng::named(self.seed, &format!("{unique}:look"));
        let id = self.fleet.add(
            unique,
            Arc::clone(definition),
            &Placement {
                velocity: sign * placing.velocity / 3.6,
                cab: seat.cab(),
                ready,
                load: placing.load.clone(),
                amount: placing.load_amount,
                ..Placement::default()
            },
        );
        // the vehicle carries on with the odometer of its earlier sessions
        let odometer = placing
            .odometer
            .clone()
            .unwrap_or_else(|| odometer::starting_state(&Store::default(), &placing.name, None));
        self.order(id, VehicleCommand::SetOdometer(Box::new(odometer)));
        // the driver's valve feeds the train where somebody sits at it; the physics has cut it off everywhere
        if ready
            && seat.cab() != 0
            && let Some(body) = self.fleet.vehicle(id)
        {
            let running = body.state.air.brakes.handle.position(HandlePosition::Running);
            let position = running.floor();
            self.order(id, VehicleCommand::BrakeLevelSet { position });
        }
        let kept_braked = ready
            && placing.velocity < 1.0
            && seat != Seat::Nobody
            && definition.fiz.brakes.local != LocalBrakeKind::Manual;
        if kept_braked {
            // to be on standby
            self.order(id, VehicleCommand::IncLocalBrakeLevel { speed: LOCAL_NOTCHES });
            if definition.fiz.control.eim_emergency {
                self.order(id, VehicleCommand::DecLocalBrakeLevel { speed: 1.0 });
            }
        }
        let air = self.fleet.settings().air_temperature;
        parameters.apply(&mut self.fleet, id, air);
        if let Some(body) = self.fleet.vehicle_mut(id) {
            body.state.body.offset_across = across;
            // only the model knows how many there are
            body.state.cab.wipers.fit(placing.stock.parts.wipers);
        }

        let wheels = &definition.fiz.wheels;
        // between the pivots of the bogies or the axles; in single precision, as the original keeps it. The two can't be at one
        // place, nor beyond the ends of the vehicle
        let axle_distance = f64::from(keep(
            wheels.bogie_distance.max(wheels.bogie_axle_distance),
            0.2,
            length - 0.2,
        ) as f32);
        let mut destination = Destination::default();
        if !placing.destination.is_empty() {
            destination.set(&placing.destination, "");
        }
        // the numbers of the physics come from a stream of their own, so what shows doesn't change them
        let _ = dice.next_u64();
        let crew = match seat {
            Seat::HeadCab | Seat::RearCab => Some(Crew {
                primary: true,
                on_road: !definition.is_rail(),
                ..Crew::default()
            }),
            Seat::Rider => Some(Crew::default()),
            Seat::Nobody | Seat::Other => None,
        };
        let moves = placing.stock.parts.at_rest();
        let state = WorldState {
            axles: Default::default(),
            active_axle: 0,
            axle_distance,
            registered: None,
            frame: Default::default(),
            before: Default::default(),
            shade: 1.0,
            on_ground: false,
            travelled: 0.0,
            placed: 0,
            replica: None,
            along,
            owner: None,
            crew: None,
            riders: 0,
            enabled: true,
            waiting: false,
            antennas: Default::default(),
            unread: 0.0,
            radio: Default::default(),
            forks: Forks::default(),
            contacts: vec![Contact::default(); moves.pantographs.len()],
            moves,
            exchange: Default::default(),
            destination,
            adapter_models: Default::default(),
            lamp_switches: Default::default(),
            custom_lamps: Default::default(),
            section_lights: Default::default(),
            joints: Joints::new(
                placing.stock.wheel_places(),
                along,
                offset - 0.5 * length,
                joint_distance,
            ),
            shake: Default::default(),
            dice,
            struck: Default::default(),
            sliding: Sliding::default(),
            derailment: None,
            kinematics: Default::default(),
            snow: Default::default(),
            input: VehicleInput::default(),
        };
        if self.vehicles.len() <= id.index() {
            self.vehicles.resize_with(id.index() + 1, || None);
        }
        self.vehicles[id.index()] = Some(Box::new(WorldVehicle {
            id,
            name: placing.name.clone(),
            stock: Arc::clone(&placing.stock),
            skin: placing.skin.clone(),
            state,
            terrain: None,
            terrain_gathered: false,
            tally: Default::default(),
        }));
        self.set_crew(id, crew);
        self.stand_on_track(id, network, placing.track, offset, along);
        self.report.trains_changed = true;
        Ok(id)
    }

    /// Puts the axles of a vehicle on a track, its end nearer to the end of the track at an offset, and its body over them.
    /// `along`: its front looks to that end.
    pub(super) fn stand_on_track(
        &mut self,
        id: VehicleId,
        network: &mut Network,
        track: TrackId,
        offset: f64,
        along: bool,
    ) {
        let Some(body) = self.fleet.vehicle(id) else {
            return;
        };
        let body_state = body.state.clone();
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let train = train_of(&body_state, vehicle);
        let middle = offset - 0.5 * vehicle.stock.definition.length();
        let middle = if along { middle } else { -middle };
        let half = 0.5 * vehicle.state.axle_distance;
        let state = &mut vehicle.state;
        state.placed = state.placed.wrapping_add(1);
        state.travelled = 0.0;
        if std::mem::take(&mut state.waiting) {
            state.enabled = true;
        }
        state.antennas.lift();
        let mut effects = Vec::new();
        if let Some(old) = state.registered.take() {
            network.remove_vehicle(old, id);
        }
        // onto the track first, and then along it: the switches on the way go over without harm, for it is the axles which go to
        // their places, not a train. The sections it is put into are taken with their events, as by a train running in
        let crew = state.crew.take();
        let mut wish = |_: &Network, crossing| crew.as_ref().and_then(|crew| crew.way_over(crossing));
        for (axle, place) in state.axles.iter_mut().zip([middle + half, middle - half]) {
            let mut run = Run {
                vehicle: id,
                train,
                primary: false,
                on_rails: false,
                driver: false,
                cab_occupied: false,
                intended: None,
                others: &[],
                wish: &mut wish,
            };
            axle.remove(network, id, &mut effects);
            *axle = Follower::default();
            state.enabled &= axle.put(network, track, along, &mut run, &mut effects);
            state.enabled &= axle.advance(network, place, &mut run, &mut effects);
            // it can't be reckoned where it is exactly without having moved
            state.enabled &= axle.advance(network, NUDGE, &mut run, &mut effects);
            axle.take_facing();
        }
        state.crew = crew;
        state.active_axle = 0;
        state.forks = Forks::default();
        // the wheels can't have pushed a nose of a frog over either: the original derails a vehicle which a scenery puts down
        // beyond a switch set the other way
        effects.retain(is_of_placing);
        if let Some(on) = state.axles[0].track() {
            state.registered = Some(on);
            state.enabled &= network.add_vehicle(on, id, &train, &mut effects);
        }
        self.report.effects.append(&mut effects);
        self.place_by_axles(id, network);
        let Some(position) = self.vehicle_mut(id).map(|vehicle| {
            vehicle.state.before = vehicle.state.frame.position;
            vehicle.state.input.position = vehicle.state.frame.position;
            vehicle.state.frame.position
        }) else {
            return;
        };
        if let Some(body) = self.fleet.vehicle_mut(id) {
            body.state.body.location = position;
            // what the criteria of a derailment held over was on the track the vehicle left
            body.state.derailment.monitor.reset();
            body.state.derailment.distance = 0.0;
        }
    }

    /// Puts a vehicle on another place, as a command of the scenery does with a whole train (`place_on_track`). `offset` is as in
    /// [`Placing::offset`]. What it is coupled with stays, so the whole train is to be moved. A vehicle beside its track is put
    /// back on the rails with [`VehicleCommand::Rerail`] first. False: there is no such vehicle or track.
    pub fn move_to(
        &mut self,
        network: &mut Network,
        id: VehicleId,
        track: TrackId,
        offset: f64,
        turned: bool,
    ) -> bool {
        if network.track(track).is_none() || !offset.is_finite() {
            return false;
        }
        let Some(vehicle) = self.vehicle_mut(id) else {
            return false;
        };
        vehicle.state.along = !turned;
        self.stand_on_track(id, network, track, offset, !turned);
        true
    }

    /// Couples a vehicle to the rear of another one, whatever their couplers and the distance, and moves it out of the other one if
    /// they were put into each other (`AttachNext`).
    pub(super) fn attach_next(
        &mut self,
        id: VehicleId,
        next: VehicleId,
        couplings: Couplings,
        network: &mut Network,
    ) {
        let (Some(end), Some(other_end)) = (
            self.vehicle(id).map(WorldVehicle::rearward),
            self.vehicle(next).map(|vehicle| vehicle.rearward().other()),
        ) else {
            return;
        };
        let joining = Joining {
            end,
            other: next,
            other_end,
            couplings,
            enforce: true,
            audible: false,
        };
        // it fails only without the other vehicle, or with nothing to join by
        let _ = self.fleet.join(id, &joining);
        let look = |world: &mut Self, network: &Network| {
            world.update_neighbours(id, network);
            world.update_neighbours(next, network);
        };
        look(self, network);
        let kind = |world: &Self, id: VehicleId, end: End| {
            world
                .fleet
                .vehicle(id)
                .map(|body| rsz_physics::couplers::kind(body.definition(), &body.state.couplers[end], end))
        };
        let (own, theirs) = (kind(self, id, end), kind(self, next, other_end));
        if own != theirs {
            // only after they were joined, for the adapter is put on by the distance to the neighbour
            if theirs == Some(CouplerType::Automatic) {
                let _ = self.attach_adapter(id, end, true);
            } else if own == Some(CouplerType::Automatic) {
                let _ = self.attach_adapter(next, other_end, true);
            }
            look(self, network);
        }
        let gap = self
            .fleet
            .vehicle(id)
            .and_then(|body| body.state.neighbours[end])
            .map(|neighbour| neighbour.distance);
        if let Some(gap) = gap.filter(|gap| *gap <= SLIGHT) {
            // no collision at the start of the simulation
            let forwards = self.vehicle(next).is_some_and(|vehicle| vehicle.state.along);
            let by = if forwards { f64::from(gap) } else { -f64::from(gap) };
            let told = self.report.effects.len();
            self.move_vehicle(next, by, network);
            let mut rest = self.report.effects.split_off(told);
            rest.retain(is_of_placing);
            self.report.effects.append(&mut rest);
            self.locate(next);
            look(self, network);
        }
    }

    /// Tells the physics where a vehicle is now, without waiting for its next step (`SetLoc`).
    pub(super) fn locate(&mut self, id: VehicleId) {
        let Some(position) = self.vehicle(id).map(|vehicle| vehicle.state.frame.position) else {
            return;
        };
        if let Some(body) = self.fleet.vehicle_mut(id) {
            body.state.body.location = position;
        }
    }

    /// Puts a trainset of a scenery on the tracks, coupled as the scenery has it, with the red lamps or the boards of the end of a
    /// train on its last vehicle. `stock` finds the type of a vehicle, `odometer` the odometer it was left with.
    ///
    /// A vehicle outside of a trainset goes in as one of its own: [`rsz_scenery::Vehicle::own_track`].
    pub fn place_trainset(
        &mut self,
        network: &mut Network,
        trainset: &Trainset,
        stock: &mut dyn FnMut(&rsz_scenery::Vehicle) -> Option<Arc<Stock>>,
        odometer: &mut dyn FnMut(&str) -> Option<Odometer>,
    ) -> PlacedTrain {
        let mut placed = PlacedTrain::default();
        let Some(track) = network.find(&trainset.track) else {
            placed
                .errors
                .push(PlacingError::NoTrack(trainset.track.to_string()));
            return placed;
        };
        let mut offset = trainset.offset;
        let has_event = network
            .track(track)
            .is_some_and(|track| !track.events.driven[0].is_empty());
        if !trainset.reversed
            && has_event
            && trainset.velocity.abs() <= 1.0
            && (0.0..REACH_EVENT).contains(&offset)
        {
            offset = REACH_EVENT;
        }
        let mut couplings: Vec<Couplings> = Vec::new();
        for vehicle in &trainset.vehicles {
            let Some(stock) = stock(vehicle) else { continue };
            let length = stock.definition.length();
            let place = if trainset.reversed {
                f64::from(offset) + vehicle.offset + length
            } else {
                f64::from(offset) - vehicle.offset
            };
            let allowed =
                stock.definition.fiz.couplers[if vehicle.turned { End::Front } else { End::Rear }].allowed;
            let name = name_of(vehicle);
            let odometer = odometer(&name);
            let placing = Placing {
                skin: vehicle.skin.as_ref().map(ToString::to_string),
                turned: vehicle.turned != trainset.reversed,
                velocity: f64::from(trainset.velocity),
                seat: Seat::read(&vehicle.driver),
                load_amount: vehicle.load.as_ref().map_or(0.0, |load| load.count as f32),
                load: vehicle
                    .load
                    .as_ref()
                    .map(|load| load.kind.to_string())
                    .unwrap_or_default(),
                parameters: vehicle
                    .parameters
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                destination: vehicle
                    .destination
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
                odometer,
                ..Placing::new(name, stock, track, place)
            };
            match self.place(network, &placing) {
                Ok(id) => {
                    offset = if trainset.reversed {
                        (f64::from(offset) + length) as f32
                    } else {
                        (f64::from(offset) - length) as f32
                    };
                    // the vehicles of a unit stay together
                    let mut coupling = Couplings(vehicle.coupling);
                    if coupling.0 != 0 && allowed.has(Couplings::PERMANENT) {
                        coupling = coupling.with(Couplings::PERMANENT);
                    }
                    placed.vehicles.push(id);
                    couplings.push(coupling);
                }
                Err(error) => placed.errors.push(error),
            }
        }
        for (pair, coupling) in placed.vehicles.windows(2).zip(&couplings) {
            // the head of a reversed one is its last vehicle
            let (first, next) = if trainset.reversed {
                (pair[1], pair[0])
            } else {
                (pair[0], pair[1])
            };
            self.attach_next(first, next, *coupling, network);
        }
        // the one of its drivers who drives it gets the timetable, and the others leave the train to him
        let driver = self.leading_vehicle(&placed.vehicles, trainset.velocity, trainset.reversed);
        if let Some(driver) = driver {
            self.stand_down_others(&placed.vehicles, driver);
        }
        placed.order = driver.map(|driver| Order {
            driver,
            timetable: trainset.name.to_string(),
            velocity: f64::from(trainset.velocity),
        });
        if let (Some(last), Some(Couplings(0))) = (placed.vehicles.last(), couplings.last()) {
            // the boards only on a train without a driver, else the lamps too; its driver corrects them if need be
            let lamps = if driver.is_some() {
                crate::lights::END_OF_TRAIN
            } else {
                LampSet::END_BOARDS
            };
            self.light_ends(*last, None, Some(lamps));
        }
        placed
    }

    /// Puts a vehicle of a scenery outside of any trainset on its track, with the command its driver gets.
    pub fn place_alone(
        &mut self,
        network: &mut Network,
        vehicle: &rsz_scenery::Vehicle,
        stock: Arc<Stock>,
        odometer: Option<Odometer>,
    ) -> Result<(VehicleId, Option<Order>), PlacingError> {
        let own = vehicle.own_track.as_ref();
        let name = own.map(|own| own.track.to_string()).unwrap_or_default();
        let track = network.find(&name).ok_or(PlacingError::NoTrack(name))?;
        let has_event = network
            .track(track)
            .is_some_and(|track| !track.events.driven[0].is_empty());
        let velocity = own.map_or(0.0, |own| own.velocity);
        // counted back from the start of the track, but for one put before an event for standing vehicles
        let start = if has_event && velocity.abs() <= 1.0 {
            REACH_EVENT
        } else {
            0.0
        };
        let placing = Placing {
            skin: vehicle.skin.as_ref().map(ToString::to_string),
            turned: vehicle.turned,
            velocity: f64::from(velocity),
            seat: Seat::read(&vehicle.driver),
            load_amount: vehicle.load.as_ref().map_or(0.0, |load| load.count as f32),
            load: vehicle
                .load
                .as_ref()
                .map(|load| load.kind.to_string())
                .unwrap_or_default(),
            parameters: vehicle
                .parameters
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            destination: vehicle
                .destination
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            odometer,
            ..Placing::new(name_of(vehicle), stock, track, f64::from(start) - vehicle.offset)
        };
        let id = self.place(network, &placing)?;
        let drives = self
            .vehicle(id)
            .and_then(|vehicle| vehicle.state.crew.as_ref())
            .is_some_and(|crew| crew.primary);
        let along = if placing.turned { 1.0 } else { -1.0 };
        let speed = self
            .fleet
            .vehicle(id)
            .map_or(0.0, |body| body.state.body.velocity)
            * 3.6;
        let order = drives.then(|| Order {
            driver: id,
            timetable: String::new(),
            velocity: speed * along,
        });
        Ok((id, order))
    }

    /// Puts a driver into a vehicle, or takes him out of it.
    pub fn set_crew(&mut self, id: VehicleId, crew: Option<Crew>) {
        let driver = crew.as_ref().map(|crew| rsz_physics::Driver {
            person: crew.person,
            primary: crew.primary,
        });
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.crew = crew;
            self.fleet.set_driver(id, driver);
        }
    }

    /// How many persons are in a vehicle. One with somebody in it isn't simplified and doesn't sleep.
    pub fn set_riders(&mut self, id: VehicleId, riders: u32) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.riders = riders;
            self.fleet.set_attended(id, riders > 0);
        }
    }

    /// Takes a vehicle out of the simulation, uncoupled from the others. False: there is none.
    pub fn remove(&mut self, network: &mut Network, id: VehicleId) -> bool {
        let Some(mut vehicle) = self.vehicles.get_mut(id.index()).and_then(Option::take) else {
            return false;
        };
        if let Some(track) = vehicle.state.registered {
            network.remove_vehicle(track, id);
        }
        for axle in &mut vehicle.state.axles {
            axle.remove(network, id, &mut self.report.effects);
        }
        self.fleet.remove(id);
        self.leave_train(id);
        self.watched.retain(|other| *other != id);
        self.report.removed.push(id);
        self.report.trains_changed = true;
        true
    }

    /// Takes away the vehicles which left the tracks for a portal, each with its whole train (`erase_disabled`).
    pub(super) fn erase_disabled(&mut self, network: &mut Network) {
        let gone: Vec<VehicleId> = self
            .vehicles()
            .filter(|vehicle| !vehicle.state.enabled && !vehicle.state.waiting)
            .map(|vehicle| vehicle.id)
            .collect();
        for id in gone {
            for other in super::trains::coupled(&self.fleet, id) {
                self.remove(network, other);
            }
        }
    }
}
