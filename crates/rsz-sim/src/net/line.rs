// SPDX-License-Identifier: MPL-2.0
//! What a host and a client do alike: telling of the trains which move here, and showing those which move elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use rsz_ai::Driver;
use rsz_core::{End, PlayerId, Pose, VehicleId};
use rsz_net::HOST;
use rsz_net::bounded::{Line as Short, List};
use rsz_net::client::ClientSession;
use rsz_net::fleet::{Coupling, Fleet, FleetVehicle};
use rsz_net::host::HostSession;
use rsz_net::message::{CouplingChange, WorldChange};
use rsz_net::packet::{TrainMotion, WalkerMotion};
use rsz_net::session::Replicas;
use rsz_net::stream::Board;
use rsz_physics::VehicleCommand;
use rsz_vehicle::world::VehicleWorld;
use rsz_vehicle::world::network::{ShownPlace, TrainPlace, changed};
use rsz_vehicle_def::fiz::Couplings;

use super::parcel::{Parcel, fit_seat, motion_of, place_of, walk_state, walker_motion};
use crate::people::walker_of;
use crate::sim::Simulation;

/// The places of the trains are told once in so many frames ...
const PLACES_EVERY: u64 = 2;
/// ... and the values and switches of the vehicles once in so many.
const VALUES_EVERY: u64 = 5;
/// The most values in a message.
const MOST_VALUES: usize = 128;
/// Metres a derailed vehicle has to move to be told of again.
const MOVED: f64 = 0.02;
/// Or to turn, or to tip over \[rad\].
const TURNED: f64 = 0.02;

/// A session, seen from the simulation.
pub(super) trait Line {
    fn me(&self) -> PlayerId;
    fn fleet(&self) -> &Fleet;
    fn is_own(&self, vehicle: VehicleId) -> bool;
    fn replicas(&self) -> &Replicas;
    fn replicas_mut(&mut self) -> &mut Replicas;
    fn board(&self) -> &Board;
    fn tell_train(&mut self, motion: TrainMotion);
    fn tell_levels(&mut self, vehicle: VehicleId, values: &[(u8, i32)]);
    fn tell_walker(&mut self, motion: WalkerMotion);
    fn tell_change(&mut self, change: WorldChange) -> bool;
}

impl Line for HostSession {
    fn me(&self) -> PlayerId {
        HOST
    }
    fn fleet(&self) -> &Fleet {
        Self::fleet(self)
    }
    fn is_own(&self, vehicle: VehicleId) -> bool {
        self.simulator(vehicle) == HOST
    }
    fn replicas(&self) -> &Replicas {
        Self::replicas(self)
    }
    fn replicas_mut(&mut self) -> &mut Replicas {
        Self::replicas_mut(self)
    }
    fn board(&self) -> &Board {
        Self::board(self)
    }
    fn tell_train(&mut self, motion: TrainMotion) {
        self.report_train(motion);
    }
    fn tell_levels(&mut self, vehicle: VehicleId, values: &[(u8, i32)]) {
        self.report_levels(vehicle, values);
    }
    fn tell_walker(&mut self, motion: WalkerMotion) {
        self.report_walker(motion);
    }
    fn tell_change(&mut self, change: WorldChange) -> bool {
        self.publish(change)
    }
}

impl Line for ClientSession {
    fn me(&self) -> PlayerId {
        self.player()
    }
    fn fleet(&self) -> &Fleet {
        Self::fleet(self)
    }
    fn is_own(&self, vehicle: VehicleId) -> bool {
        Self::is_own(self, vehicle)
    }
    fn replicas(&self) -> &Replicas {
        Self::replicas(self)
    }
    fn replicas_mut(&mut self) -> &mut Replicas {
        Self::replicas_mut(self)
    }
    fn board(&self) -> &Board {
        Self::board(self)
    }
    fn tell_train(&mut self, motion: TrainMotion) {
        self.report_train(motion);
    }
    fn tell_levels(&mut self, vehicle: VehicleId, values: &[(u8, i32)]) {
        self.report_levels(vehicle, values);
    }
    fn tell_walker(&mut self, motion: WalkerMotion) {
        self.report_walker(motion);
    }
    fn tell_change(&mut self, change: WorldChange) -> bool {
        self.change(change)
    }
}

/// The vehicles of a simulation as the session has them.
pub(super) fn fleet_of(vehicles: &VehicleWorld) -> Vec<FleetVehicle> {
    vehicles
        .ids()
        .iter()
        .filter_map(|id| fleet_vehicle(vehicles, *id))
        .collect()
}

pub(super) fn fleet_vehicle(vehicles: &VehicleWorld, id: VehicleId) -> Option<FleetVehicle> {
    let vehicle = vehicles.vehicle(id)?;
    let definition = &vehicle.stock.definition;
    let mut known = FleetVehicle {
        id,
        name: Short::tidy(vehicle.name()),
        length: definition.length() as f32,
        cab: definition.is_drivable(),
        ends: Default::default(),
    };
    for end in End::BOTH {
        known.ends[end] = coupling_of(vehicles, id, end);
    }
    Some(known)
}

/// What an end is coupled with here.
fn coupling_of(vehicles: &VehicleWorld, id: VehicleId, end: End) -> Option<Coupling> {
    let coupler = &vehicles.fleet().vehicle(id)?.state.couplers[end];
    let other = coupler.coupled.filter(|_| coupler.couplings.0 != 0)?;
    Some(Coupling {
        other: other.vehicle,
        other_end: other.end,
        flags: coupler.couplings.0,
    })
}

/// Couples or parts two vehicles here as they are elsewhere, whatever their couplers say.
pub(super) fn set_coupling(vehicles: &mut VehicleWorld, id: VehicleId, end: End, with: Option<Coupling>) {
    if coupling_of(vehicles, id, end) == with {
        return;
    }
    let order = match with {
        Some(with) => VehicleCommand::Attach {
            end,
            other: with.other,
            other_end: with.other_end,
            couplings: Couplings(with.flags),
            enforce: true,
            audible: true,
        },
        None => VehicleCommand::Dettach { end },
    };
    if let Err(error) = vehicles.command(id, order) {
        tracing::warn!("a coupling of the session: {error}");
    }
}

/// What was told of the vehicles which move here.
#[derive(Debug, Default)]
pub(super) struct Told {
    switched: BTreeMap<VehicleId, Vec<(u16, i32)>>,
    /// Where derailed vehicles were told to be, and whether they rest.
    off_track: BTreeMap<VehicleId, (Pose, bool)>,
    /// Vehicles which came back onto the rails, for a message of their own.
    pub rerailed: Vec<VehicleId>,
}

impl Told {
    /// Everything of a vehicle is told anew: another machine moved it.
    pub fn forget(&mut self, vehicle: VehicleId) {
        self.switched.remove(&vehicle);
        self.off_track.remove(&vehicle);
    }

    /// Tells of what moves here, after a frame.
    pub fn tell(&mut self, simulation: &Simulation, line: &mut dyn Line, time: f64) {
        tell_person(simulation, line);
        let frame = simulation.frames();
        if frame.is_multiple_of(PLACES_EVERY) {
            tell_places(simulation, line, time);
        }
        if frame.is_multiple_of(VALUES_EVERY) {
            self.tell_values(simulation, line);
            self.tell_off_track(simulation, line);
            tell_couplings(simulation, line);
        }
    }

    fn tell_values(&mut self, simulation: &Simulation, line: &mut dyn Line) {
        let vehicles = simulation.vehicles();
        for id in vehicles.ids() {
            if !line.is_own(id) || vehicles.vehicle(id).is_none_or(|vehicle| vehicle.is_replica()) {
                continue;
            }
            line.tell_levels(id, &vehicles.levels(id));
            let now = vehicles.switched(id);
            let news = match self.switched.get(&id) {
                Some(before) => changed(before, &now),
                None => now.clone(),
            };
            if news.is_empty() {
                continue;
            }
            let mut is_told = true;
            for some in news.chunks(MOST_VALUES) {
                let values = List::first(some.to_vec());
                is_told &= line.tell_change(WorldChange::Vehicle { vehicle: id, values });
            }
            if is_told {
                self.switched.insert(id, now);
            }
        }
    }

    fn tell_off_track(&mut self, simulation: &Simulation, line: &mut dyn Line) {
        let vehicles = simulation.vehicles();
        for vehicle in vehicles.own_vehicles() {
            let id = vehicle.id();
            let Some(body) = vehicles.fleet().vehicle(id) else {
                continue;
            };
            if !body.state.off_track.active {
                if self.off_track.remove(&id).is_some() {
                    self.rerailed.push(id);
                }
                continue;
            }
            let (pose, rests) = (vehicle.state.frame.pose(), body.state.off_track.is_at_rest());
            let is_known = self.off_track.get(&id).is_some_and(|(known, was)| {
                *was == rests
                    && known.position.distance(pose.position) < MOVED
                    && known.rotation.angle_between(pose.rotation) < TURNED
            });
            let change = WorldChange::OffTrack {
                vehicle: id,
                position: pose.position,
                rotation: pose.rotation,
                rests,
            };
            if !is_known && line.tell_change(change) {
                self.off_track.insert(id, (pose, rests));
            }
        }
    }
}

/// Tells where the person of the own player is.
pub(super) fn tell_person(simulation: &Simulation, line: &mut dyn Line) {
    let id = walker_of(line.me());
    if let Some(state) = simulation.folk().state(id) {
        let torch = simulation.folk().has_torch(id);
        line.tell_walker(walker_motion(id, 0.0, &state, torch));
    }
}

fn tell_places(simulation: &Simulation, line: &mut dyn Line, time: f64) {
    let vehicles = simulation.vehicles();
    for id in vehicles.ids() {
        if line.fleet().train_of(id) != Some(id) || !line.is_own(id) {
            continue;
        }
        if vehicles.vehicle(id).is_none_or(|vehicle| vehicle.is_replica()) {
            continue;
        }
        if let Some(place) = vehicles.train_place(id, simulation.network()) {
            line.tell_train(motion_of(id, time, &place));
        }
    }
}

/// Couplings which came, went or changed here by themselves: buffers which caught, couplers which broke, and what the drivers did.
pub(super) fn tell_couplings(simulation: &Simulation, line: &mut dyn Line) {
    let vehicles = simulation.vehicles();
    let mut done = BTreeSet::new();
    for id in vehicles.ids() {
        if !line.is_own(id) || vehicles.vehicle(id).is_none_or(|vehicle| vehicle.is_replica()) {
            continue;
        }
        for end in End::BOTH {
            let here = coupling_of(vehicles, id, end);
            let known = line.fleet().get(id).and_then(|vehicle| vehicle.ends[end]);
            if here == known || done.contains(&(id, end.index())) {
                continue;
            }
            let change = match here {
                Some(with) => {
                    done.insert((with.other, with.other_end.index()));
                    // two trains meet: only once both move here
                    if !line.is_own(with.other) {
                        continue;
                    }
                    CouplingChange::Joined {
                        vehicle: id,
                        end,
                        with,
                    }
                }
                None => {
                    let is_coming = |known: Coupling| {
                        let other = vehicles.vehicle(known.other);
                        other.is_some_and(|other| other.is_replica())
                    };
                    if known.is_some_and(is_coming) {
                        // the session has joined them, and the state of the other one is still on its way here
                        continue;
                    }
                    if let Some(known) = known {
                        done.insert((known.other, known.other_end.index()));
                    }
                    let broken = vehicles
                        .fleet()
                        .vehicle(id)
                        .is_some_and(|body| body.state.couplers[end].broken);
                    CouplingChange::Parted {
                        vehicle: id,
                        end,
                        broken,
                    }
                }
            };
            line.tell_change(WorldChange::Coupling(change));
        }
    }
}

/// Shows the trains of the other machines where they are at the end of a frame which is about to be done, `time` of the world. Not where
/// they are by the clock: that is a little sooner or later each time, and they would judder.
pub(super) fn show(simulation: &mut Simulation, line: &mut dyn Line, time: f64) {
    line.replicas_mut().show_trains_at(time);
    let fleet = line.fleet();
    for (reference, shown) in line.replicas().trains() {
        if line.is_own(reference) || fleet.train_of(reference) != Some(reference) {
            continue;
        }
        let place = ShownPlace {
            anchor: place_of(&shown.anchor),
            travelled: shown.travelled,
            speed: shown.speed,
            acceleration: shown.acceleration,
        };
        let rail = &mut simulation.rail;
        rail.vehicles.show_train(reference, &place, &mut rail.network);
    }
    if !simulation.frames().is_multiple_of(VALUES_EVERY) {
        return;
    }
    let replicas: Vec<VehicleId> = simulation
        .rail
        .vehicles
        .vehicles()
        .filter(|vehicle| vehicle.is_replica())
        .map(|vehicle| vehicle.id())
        .collect();
    for id in replicas {
        let levels: Vec<(u8, i32)> = line.board().levels(id).collect();
        if !levels.is_empty() {
            simulation.rail.vehicles.show_levels(id, &levels);
        }
    }
}

/// Shows the people of the other machines, as they are seen here: smoothly, a moment ago.
pub(super) fn show_people(simulation: &mut Simulation, line: &dyn Line) {
    for (id, shown) in line.replicas().walkers() {
        if id == walker_of(line.me()) {
            continue;
        }
        let state = walk_state(
            shown.frame,
            shown.position,
            shown.velocity,
            (shown.yaw, shown.pitch),
            (shown.posture, shown.action),
        );
        if let Some(mut state) = state {
            fit_seat(simulation.folk().world(), &mut state);
            simulation.folk.show_unchecked(id, &state);
        }
    }
}

/// A train with its drivers, to be sent away.
pub(super) fn pack(simulation: &Simulation, vehicle: VehicleId, at: f64) -> Option<Parcel> {
    let rail = &simulation.rail;
    let train = rail.vehicles.hand_over(vehicle, &rail.network)?;
    let drivers = train
        .vehicles
        .iter()
        .filter_map(|(id, ..)| Some((*id, rail.drivers.get(*id)?.clone())))
        .collect();
    let duties = rail.drivers.duties_of(train.vehicles.iter().map(|(id, ..)| *id));
    Some(Parcel {
        at,
        train,
        drivers,
        duties,
    })
}

fn since(parcel: &Parcel, now: f64) -> f64 {
    (now - parcel.at).clamp(0.0, 10.0)
}

/// How far a train of another machine is seen here ahead of the place in its parcel \[m\]. None if it isn't shown here, or somewhere else
/// altogether.
fn seen_ahead(simulation: &Simulation, parcel: &Parcel, now: f64) -> Option<f64> {
    /// So old is what is shown at most, or a little more \[s\].
    const OLDEST: f64 = 2.0;
    let (id, _, sent) = parcel.train.vehicles.first()?;
    let here = simulation.vehicles().vehicle(*id)?;
    if !here.is_replica() {
        return None;
    }
    // so short a way is as good as straight
    let way = here.state.frame.position - sent.frame.position;
    let seen = way.length().copysign(way.dot(sent.frame.front));
    let wrong = (seen - parcel.way_since(since(parcel, now))).abs();
    (wrong < 0.5 + OLDEST * parcel.train.place.speed.abs()).then_some(seen)
}

/// These vehicles move elsewhere from now on.
pub(super) fn give_up(simulation: &mut Simulation, vehicles: &[VehicleId], told: &mut Told) {
    for id in vehicles {
        simulation.rail.vehicles.set_replica(*id, true);
        told.forget(*id);
    }
}

/// Whether a driver has to do with such vehicles only. He works the engine and the pantographs of others than the one he sits in, so
/// one who came over the line could drive away with any.
pub(super) fn drives_only(driver: &Driver, is_theirs: impl Fn(VehicleId) -> bool) -> bool {
    [driver.vehicle, driver.controlling, driver.pantographs]
        .into_iter()
        .all(is_theirs)
}

/// What a parcel says of these vehicles, and nothing of any other: whoever sent it may be mistaken about the others, for they were
/// uncoupled a moment ago, or mean harm. What one of these is coupled with outside of them isn't the sender's to say either. None if
/// nothing of it is of use.
fn only_of(simulation: &Simulation, mut parcel: Parcel, vehicles: &[VehicleId]) -> Option<Parcel> {
    let is_meant = |id: &VehicleId| vehicles.contains(id);
    let first = parcel.train.vehicles.first()?.0;
    parcel.train.vehicles.retain(|(id, ..)| is_meant(id));
    parcel
        .drivers
        .retain(|(id, driver)| is_meant(id) && drives_only(driver, |one| is_meant(&one)));
    parcel.duties.retain(|(id, _)| is_meant(id));
    let ids: Vec<VehicleId> = parcel.train.vehicles.iter().map(|(id, ..)| *id).collect();
    for (_, state, _) in &mut parcel.train.vehicles {
        for end in End::BOTH {
            let coupler = &mut state.couplers[end];
            // one which broke remembers whom it was joined with
            if coupler.coupled.is_some_and(|other| !ids.contains(&other.vehicle)) {
                (coupler.coupled, coupler.couplings) = (None, Couplings(0));
            }
        }
    }
    let (id, body, world) = parcel.train.vehicles.first()?;
    if *id != first {
        // the place is told of a vehicle which isn't meant. On which track this one is is known by where it is seen here
        let vehicles = simulation.vehicles();
        let here = vehicles.train_place(*id, simulation.network())?;
        let front = vehicles.vehicle(*id)?.state.frame.front;
        let ahead = (world.frame.position - here.position).dot(front);
        parcel.train.place = TrainPlace {
            along: here.along + if here.reversed { -ahead } else { ahead },
            run: world.placed,
            travelled: world.travelled,
            position: world.frame.position,
            speed: body.body.velocity,
            acceleration: body.body.smooth_acceleration,
            ..here
        };
    }
    Some(parcel)
}

/// Couplings of the vehicles of a parcel with others here, which it says nothing of. None if it says that something else is there.
fn joined_with_others(vehicles: &VehicleWorld, parcel: &Parcel) -> Option<Vec<(VehicleId, End, Coupling)>> {
    let all = &parcel.train.vehicles;
    let mut found = Vec::new();
    for (id, state, _) in all {
        for end in End::BOTH {
            let Some(with) = coupling_of(vehicles, *id, end) else {
                continue;
            };
            if all.iter().any(|(other, ..)| *other == with.other) {
                continue;
            }
            if state.couplers[end].coupled.is_some() {
                return None;
            }
            found.push((*id, end, with));
        }
    }
    Some(found)
}

/// A train goes on here from the state it had elsewhere `now - at` seconds ago. Without a state which makes sense it goes on as it was
/// shown. Only these vehicles are taken of it, and nothing is done to any other.
///
/// What is shown of a train of another machine is a moment old, so that nothing about it has to be guessed. Taken over where it is by
/// now it would leap ahead by that moment under the feet of those who ride in it. So it goes on from where it was seen here, and the
/// other machines, which see it a little farther, make up for the difference bit by bit as for any other.
pub(super) fn take(
    simulation: &mut Simulation,
    vehicles: &[VehicleId],
    parcel: Option<Parcel>,
    now: f64,
    told: &mut Told,
) {
    let parcel = parcel.and_then(|parcel| only_of(simulation, parcel, vehicles));
    let seen = parcel
        .as_ref()
        .and_then(|parcel| seen_ahead(simulation, parcel, now));
    for id in vehicles {
        told.forget(*id);
        // one which moves here already takes the state all the same: it is of the machine which had it last
        simulation.rail.vehicles.set_replica(*id, true);
    }
    if let Some(mut parcel) = parcel {
        parcel.go_on(seen.unwrap_or_else(|| parcel.way_since(since(&parcel, now))));
        let rail = &mut simulation.rail;
        let outside = joined_with_others(&rail.vehicles, &parcel);
        if outside.is_none() {
            tracing::warn!("the state of a train doesn't fit what it is coupled with here");
            parcel.train.vehicles.clear();
        }
        // a state is taken over by a whole train: what joins it with others here is undone for this moment
        let outside = outside.unwrap_or_default();
        for (id, end, _) in &outside {
            set_coupling(&mut rail.vehicles, *id, *end, None);
        }
        // the couplings of the state count, for what changed since comes as a change of its own
        for (id, state, _) in &parcel.train.vehicles {
            for end in End::BOTH {
                let coupler = &state.couplers[end];
                let with = coupler
                    .coupled
                    .filter(|_| coupler.couplings.0 != 0)
                    .map(|other| Coupling {
                        other: other.vehicle,
                        other_end: other.end,
                        flags: coupler.couplings.0,
                    });
                set_coupling(&mut rail.vehicles, *id, end, with);
            }
        }
        match rail.vehicles.take_over(&parcel.train, &mut rail.network) {
            Ok(()) => {
                let all = parcel.train.vehicles.iter().map(|(id, ..)| *id);
                rail.drivers.take_duties(all, parcel.duties);
                for (id, driver) in parcel.drivers {
                    simulation.put_driver(id, driver);
                }
            }
            Err(error) => tracing::warn!("a train goes on without its state: {error}"),
        }
        for (id, end, with) in outside {
            set_coupling(&mut simulation.rail.vehicles, id, end, Some(with));
        }
    }
    for id in vehicles {
        simulation.rail.vehicles.set_replica(*id, false);
    }
}

/// Carries out a change of a vehicle another machine tells of. False: it is no such change.
pub(super) fn follow_change(simulation: &mut Simulation, change: &WorldChange) -> bool {
    let rail = &mut simulation.rail;
    match change {
        WorldChange::Vehicle { vehicle, values } => {
            if rail
                .vehicles
                .vehicle(*vehicle)
                .is_some_and(|vehicle| vehicle.is_replica())
            {
                rail.vehicles.show_switched(*vehicle, values);
            }
        }
        WorldChange::OffTrack {
            vehicle,
            position,
            rotation,
            rests,
        } => {
            let pose = Pose {
                position: *position,
                rotation: *rotation,
            };
            rail.vehicles
                .show_off_track(*vehicle, Some((&pose, *rests)), &rail.network);
        }
        _ => return false,
    }
    true
}
