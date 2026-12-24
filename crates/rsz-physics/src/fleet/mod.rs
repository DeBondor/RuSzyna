// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (vehicle_table::update), vehicle/dynamic/update.cpp, vehicle/dynamic/movement.cpp (UpdateForce, FastUpdate)
//! All the vehicles of a simulation, and the frame they are stepped in.
//!
//! # The frame
//!
//! The original takes a frame in one or more steps of the physics of the same length (`Deltatime`, `Iterationcount`). All of
//! the steps but the last are short ones; the last one also looks at the track, the wire and the driver. The parts of a frame
//! are functions of their own, for the caller has work to do in between:
//!
//! 1. The caller moves the vehicles along the tracks, and gives each its [`VehicleInput`], its [`Neighbour`]s and the buffer
//!    stops ahead of it.
//! 2. [`Fleet::begin_frame`]: the masses, the coefficients of the resistance, the voltage of the wire.
//! 3. [`Fleet::run_steps`]: all but the last step whole, and the forces of the last one.
//! 4. For each vehicle in the order of the ids, [`Fleet::prepare_movement`]: the track under it, the weather, what its supply
//!    gives; for the driven one the integrated controller and the blending of the brakes. If it returns true the driver of that
//!    vehicle has his turn then, and gives his commands ([`Fleet::command`]).
//! 5. [`Fleet::finish_frame`]: the movement of the last step. It returns how far each vehicle went in the whole frame.
//!
//! [`Fleet::step`] does the four of them at once, for a caller with nothing in between.
//!
//! # Neighbours, order and threads
//!
//! The original steps the vehicles one after another in the order of its table, and each writes into its neighbours: a vehicle
//! sees those before it as this step left them and those after it as the last step did. The numbers depend on that, so it is
//! kept: a function of the step has a [`Turn`], which shows the neighbour as it is right now. The exchange of the air through
//! the hoses is a phase of its own after all vehicles were stepped, as in the original.
//!
//! Vehicles which act on nobody outside their group (coupled with or next to one another, `groups.rs`) are stepped side by
//! side on several threads. Every vehicle throws its own dice, so the result is the same to the last bit on one thread and on
//! many. The original has it so within one mode, but its random numbers come from a shared engine on one thread and from one of
//! each group on several.

mod groups;
mod prepare;
mod snapshot;
mod turn;

use std::sync::Arc;

use rayon::prelude::*;
use rsz_core::{ByEnd, End, VehicleId};
use rsz_dynamics::bufferstop::Installation;
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

pub use snapshot::{FleetSnapshot, RestoreError};
pub(crate) use turn::place_of;
pub use turn::{Own, Shown, Turn};

use crate::body::{kinematic, mass};
use crate::commands::{CommandError, CommandResult, VehicleCommand, entry};
use crate::couplers::coupling::{self, Joining};
use crate::definition::VehicleDefinition;
use crate::event::VehicleEvent;
use crate::input::{Neighbour, VehicleInput};
use crate::settings::Settings;
use crate::state::{Detail, Driver};
use crate::types::CouplingSet;
use crate::vehicle::{Placement, Vehicle};
use crate::{air, load, step};
use groups::{FEW, Groups, Slot, pick, reach};

/// How long a frame is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameTime {
    /// The length of a step \[s\], usually [`rsz_core::PHYSICS_DT`].
    pub dt: f64,
    /// How many of them.
    pub steps: u32,
}

impl FrameTime {
    /// So many steps of the usual length.
    pub fn of_steps(steps: u32) -> Self {
        Self {
            dt: rsz_core::PHYSICS_DT,
            steps,
        }
    }

    /// The length of the frame \[s\].
    pub fn total(self) -> f64 {
        self.dt * f64::from(self.steps)
    }

    /// Nothing moves in it.
    fn is_paused(self) -> bool {
        // also for a length which isn't a number
        !(self.dt > 0.0 && self.dt.is_finite()) || self.steps == 0
    }
}

/// How far a vehicle went in a frame.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Movement {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Along its axis towards its front \[m\].
    pub distance: f64,
}

/// All the vehicles of a simulation.
#[derive(Clone, Debug)]
pub struct Fleet {
    /// By their ids.
    vehicles: Vec<Slot>,
    settings: Settings,
    seed: u64,
    /// The buffer stops of the scenery. During a frame those near a vehicle are lent to it.
    stops: Vec<Installation>,
    parallel: bool,
    /// The groups, until something joins two vehicles which weren't.
    groups: Option<Groups>,
}

impl Fleet {
    /// A fleet without vehicles. The seed decides all chances of the simulation.
    pub fn new(settings: Settings, seed: u64) -> Self {
        Self {
            vehicles: Vec::new(),
            settings,
            seed,
            stops: Vec::new(),
            parallel: true,
            groups: None,
        }
    }

    /// Puts a vehicle down. Its id is the next one; the vehicles are stepped in the order of the ids, so they are to be added in
    /// the order of the scenery. Two vehicles need two names, for the dice they throw come from those.
    pub fn add(
        &mut self,
        name: impl Into<String>,
        definition: Arc<VehicleDefinition>,
        placement: &Placement,
    ) -> VehicleId {
        let id = VehicleId::from(self.vehicles.len());
        let vehicle = Vehicle::new(id, name, definition, placement, &self.settings, self.seed);
        self.vehicles.push(Some(Box::new(vehicle)));
        self.groups = None;
        // the one kind of a load which works a switch
        self.with_turn(id, |turn| {
            load::assign_preset(turn, &placement.load, placement.amount)
        });
        id
    }

    /// Takes a vehicle away, and everything joined with it. Its id isn't used again.
    pub fn remove(&mut self, id: VehicleId) -> bool {
        let Some(slot) = self.vehicles.get_mut(id.index()) else {
            return false;
        };
        if slot.take().is_none() {
            return false;
        }
        for vehicle in self.vehicles.iter_mut().flatten() {
            for end in End::BOTH {
                let coupler = &mut vehicle.state.couplers[end];
                if coupler.coupled.is_some_and(|coupled| coupled.vehicle == id) {
                    coupler.coupled = None;
                    coupler.couplings = Couplings(0);
                }
                let neighbour = &mut vehicle.state.neighbours[end];
                if neighbour.is_some_and(|neighbour| neighbour.vehicle == id) {
                    *neighbour = None;
                }
            }
        }
        self.groups = None;
        true
    }

    /// A vehicle.
    pub fn vehicle(&self, id: VehicleId) -> Option<&Vehicle> {
        self.vehicles.get(id.index())?.as_deref()
    }

    /// A vehicle, to set up an experiment. The game changes a vehicle by [`Fleet::command`] only.
    pub fn vehicle_mut(&mut self, id: VehicleId) -> Option<&mut Vehicle> {
        self.groups = None;
        self.vehicles.get_mut(id.index())?.as_deref_mut()
    }

    /// All vehicles by the order of their ids.
    pub fn vehicles(&self) -> impl Iterator<Item = &Vehicle> {
        self.vehicles.iter().filter_map(Option::as_deref)
    }

    /// The ids of all vehicles, in order.
    pub fn ids(&self) -> Vec<VehicleId> {
        self.vehicles().map(Vehicle::id).collect()
    }

    /// The settings.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The settings, to change them between two frames.
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    /// Whether the groups are stepped on several threads. The result is the same either way.
    pub fn set_parallel(&mut self, on: bool) {
        self.parallel = on;
    }

    /// The buffer stops of the scenery.
    pub fn buffer_stops(&self) -> &[Installation] {
        &self.stops
    }

    /// Replaces the buffer stops, to be done between two frames.
    pub fn set_buffer_stops(&mut self, stops: Vec<Installation>) {
        self.stops = stops;
    }

    fn slot(&mut self, id: VehicleId) -> Option<&mut Vehicle> {
        self.vehicles.get_mut(id.index())?.as_deref_mut()
    }

    /// What the world gives a vehicle in the next frame. False for a vehicle there isn't.
    pub fn set_input(&mut self, id: VehicleId, input: VehicleInput) -> bool {
        self.slot(id).map(|vehicle| vehicle.input = input).is_some()
    }

    /// The nearest vehicle at each end, and how far off they are. The original finds them anew in every frame.
    pub fn set_neighbours(&mut self, id: VehicleId, neighbours: ByEnd<Option<Neighbour>>) -> bool {
        let Some(vehicle) = self.slot(id) else {
            return false;
        };
        let who = |neighbours: &ByEnd<Option<Neighbour>>| neighbours.0.map(|one| one.map(|one| one.vehicle));
        let changed = who(&vehicle.state.neighbours) != who(&neighbours);
        vehicle.state.neighbours = neighbours;
        if changed {
            self.groups = None;
        }
        true
    }

    /// The buffer stop ahead of an end, by its place in [`Fleet::buffer_stops`], and the gap to it \[m\]. None with no stop, or
    /// with a vehicle in between.
    pub fn set_track_end(&mut self, id: VehicleId, end: End, stop: Option<(usize, f64)>) -> bool {
        let Some(vehicle) = self.slot(id) else {
            return false;
        };
        let contact = &mut vehicle.state.track_ends[end];
        let (stop, gap) = stop.map_or((None, 10_000.0), |(stop, gap)| (Some(stop), gap));
        if contact.stop != stop {
            // another stop: no hit under way with it. what the scenery is still to be told stays
            *contact = crate::collisions::state::TrackEndState {
                pending: contact.pending.take(),
                ..Default::default()
            };
        }
        contact.stop = stop;
        contact.gap = gap;
        true
    }

    /// In how many steps a vehicle goes through a frame.
    pub fn set_detail(&mut self, id: VehicleId, detail: Detail) -> bool {
        self.slot(id)
            .map(|vehicle| vehicle.state.detail = detail)
            .is_some()
    }

    /// Whether somebody is in a vehicle, who keeps it stepped at rest too.
    pub fn set_attended(&mut self, id: VehicleId, attended: bool) -> bool {
        self.slot(id)
            .map(|vehicle| vehicle.state.attended = attended)
            .is_some()
    }

    /// Who drives a vehicle.
    pub fn set_driver(&mut self, id: VehicleId, driver: Option<Driver>) -> bool {
        self.slot(id)
            .map(|vehicle| vehicle.state.driver = driver)
            .is_some()
    }

    /// Whether the physical model reckons the couplers of a vehicle, with [`crate::settings::CouplerModel::Marked`].
    pub fn set_coupler_physics(&mut self, id: VehicleId, on: bool) -> bool {
        self.slot(id)
            .map(|vehicle| vehicle.state.body.coupler_physics = on)
            .is_some()
    }

    /// Runs a function in the turn of a vehicle, with everybody it is joined with at hand: to ask something the state alone
    /// doesn't tell, or to give it what can't be sent as a command, such as the ground under a derailed vehicle. What a player,
    /// a driver or an event does goes through [`Fleet::command`].
    pub fn with_turn<R>(&mut self, id: VehicleId, work: impl FnOnce(&mut Turn<'_, '_>) -> R) -> Option<R> {
        self.turn_among(id, &[id], work)
    }

    /// [`Fleet::with_turn`] for what looks at nobody but the vehicle itself: it has no neighbours in this turn. Much cheaper for one of a
    /// long train, whose vehicles all have to be gathered otherwise.
    pub fn with_own_turn<R>(
        &mut self,
        id: VehicleId,
        work: impl FnOnce(&mut Turn<'_, '_>) -> R,
    ) -> Option<R> {
        let vehicle = self.vehicles.get_mut(id.index())?.as_deref_mut()?;
        Some(work(&mut Turn::new(&mut [vehicle], 0, &self.settings)))
    }

    fn turn_among<R>(
        &mut self,
        id: VehicleId,
        from: &[VehicleId],
        work: impl FnOnce(&mut Turn<'_, '_>) -> R,
    ) -> Option<R> {
        // what the groups are known for needs no search: they hold everybody who can be reached
        let known = self.groups.as_ref().filter(|_| from == [id]);
        let searched;
        let places = match known.and_then(|groups| groups.members(id.index())) {
            Some(places) => places,
            None => {
                searched = reach(&self.vehicles, from);
                &searched
            }
        };
        let me = places.binary_search(&id.index()).ok()?;
        let mut group = pick(&mut self.vehicles, places);
        Some(work(&mut Turn::new(&mut group, me, &self.settings)))
    }

    /// Does something to a vehicle: the one way in for the cab, the driver, the events and the network. It is done at once,
    /// along the whole train where it goes there. Returns whether it did anything.
    pub fn command(&mut self, id: VehicleId, command: VehicleCommand) -> CommandResult {
        let done = match &command {
            VehicleCommand::Attach { other, .. } => {
                let from = [id, *other];
                let done = self.turn_among(id, &from, |turn| entry::execute(turn, command));
                self.groups = None;
                done
            }
            _ => self.with_turn(id, |turn| entry::execute(turn, command)),
        };
        done.unwrap_or(Err(CommandError::NoVehicle(id)))
    }

    /// Joins two vehicles as a scenery starts with them, whatever is between them. In play they are joined by
    /// [`VehicleCommand::Attach`]. False if their couplers don't fit.
    pub fn join(&mut self, id: VehicleId, joining: &Joining) -> bool {
        let done = self.turn_among(id, &[id, joining.other], |turn| coupling::attach(turn, joining));
        self.groups = None;
        done.unwrap_or(false)
    }

    /// Joins the rear end of each vehicle with the front end of the next one, for a train whose vehicles all face the same way.
    /// Returns how many pairs were joined.
    pub fn join_line(&mut self, train: &[VehicleId], couplings: Couplings) -> usize {
        train
            .windows(2)
            .filter(|pair| {
                let joining = Joining {
                    end: End::Rear,
                    other: pair[1],
                    other_end: End::Front,
                    couplings,
                    enforce: true,
                    audible: false,
                };
                self.join(pair[0], &joining)
            })
            .count()
    }

    /// The beginning of a frame, after the caller gave the vehicles their inputs and neighbours.
    pub fn begin_frame(&mut self) {
        let shielding: Vec<Option<f64>> = self
            .vehicles
            .iter()
            .map(|slot| self.shielded(slot.as_deref()))
            .collect();
        for (vehicle, ahead) in self.vehicles.iter_mut().zip(shielding) {
            let Some(vehicle) = vehicle else { continue };
            vehicle.prepared = false;
            if vehicle.state.detail != Detail::Kinematic {
                let voltage = vehicle.input.pantograph_voltage;
                let (definition, state) = vehicle.parts();
                if definition.has_collectors() {
                    state.electrics.pantograph_circuit.voltage = voltage;
                }
                mass::compute_constants(definition, state, ahead);
            }
            // each stop goes with the first vehicle ahead of it, so that no two threads hold one
            for end in End::BOTH {
                let contact = &mut vehicle.state.track_ends[end];
                if let Some(stop) = contact.stop.and_then(|stop| self.stops.get(stop)) {
                    contact.installation = Some(Box::new(stop.clone()));
                }
            }
        }
        self.groups.get_or_insert_with(|| Groups::of(&self.vehicles));
    }

    /// The cross-section of the vehicle joined with the end which runs ahead \[m2\].
    fn shielded(&self, vehicle: Option<&Vehicle>) -> Option<f64> {
        let state = &vehicle?.state;
        let ahead = if state.body.velocity >= 0.0 {
            End::Front
        } else {
            End::Rear
        };
        let coupled = state.couplers[ahead].coupled?;
        self.vehicle(coupled.vehicle)
            .map(|other| mass::cross_section(other.definition()))
    }

    /// Does something with each group, on several threads if that is allowed, and gathers what came of it.
    fn each_group<R: Send>(&mut self, work: impl Fn(&mut [&mut Vehicle], &Settings) -> R + Sync) -> Vec<R> {
        let groups = self.groups.take().unwrap_or_else(|| Groups::of(&self.vehicles));
        let mut parts = groups.split(&mut self.vehicles);
        let settings = &self.settings;
        let done = if self.parallel && parts.len() > 1 {
            parts.par_iter_mut().map(|part| work(part, settings)).collect()
        } else {
            parts.iter_mut().map(|part| work(part, settings)).collect()
        };
        self.groups = Some(groups);
        done
    }

    /// All steps of the frame up to the forces of the last one.
    pub fn run_steps(&mut self, frame: FrameTime) {
        if !frame.is_paused() {
            self.each_group(|group, settings| group_steps(group, settings, frame));
        }
    }

    /// What a vehicle gets before the last step of the frame, for each in the order of the ids. False for one which isn't moved
    /// in it: at rest with nobody inside, or moved without its forces.
    pub fn prepare_movement(&mut self, id: VehicleId, frame: FrameTime) -> bool {
        if frame.is_paused() {
            return false;
        }
        let total = frame.total();
        let Some(vehicle) = self.slot(id) else {
            return false;
        };
        if !prepare::own(vehicle, total) {
            return false;
        }
        if prepare::needs_train(vehicle, total) {
            self.with_turn(id, |turn| prepare::train(turn, total));
        }
        true
    }

    /// The movement of the last step, and the end of the frame. Returns how far each vehicle went in the whole frame, by the
    /// order of the ids, without those which weren't stepped.
    pub fn finish_frame(&mut self, frame: FrameTime) -> Vec<Movement> {
        self.finish(frame, group_movement)
    }

    fn finish(
        &mut self,
        frame: FrameTime,
        movement: fn(&mut [&mut Vehicle], &Settings, FrameTime) -> Vec<Movement>,
    ) -> Vec<Movement> {
        let mut moves = Vec::new();
        if !frame.is_paused() {
            let done = self.each_group(|group, settings| movement(group, settings, frame));
            moves = done.into_iter().flatten().collect();
            moves.sort_by_key(|movement| movement.vehicle);
        }
        for vehicle in self.vehicles.iter_mut().flatten() {
            vehicle.prepared = false;
            for contact in &mut vehicle.state.track_ends.0 {
                let lent = contact.installation.take();
                if let (Some(lent), Some(stop)) =
                    (lent, contact.stop.and_then(|stop| self.stops.get_mut(stop)))
                {
                    *stop = *lent;
                }
            }
        }
        moves
    }

    /// A whole frame at once, with nothing to do for a driver in it.
    pub fn step(&mut self, frame: FrameTime) -> Vec<Movement> {
        self.begin_frame();
        self.run_steps(frame);
        for id in self.ids() {
            self.prepare_movement(id, frame);
        }
        self.finish_frame(frame)
    }

    /// The end of a frame in place of [`Fleet::prepare_movement`] and [`Fleet::finish_frame`], with each vehicle prepared and
    /// moved before the next one of its group is prepared, as the original does it without `physics.parallelupdate`. There a
    /// driver takes the pressure of the pipe of the vehicles before his as this frame left it, not all as the last one did:
    /// about 4e-5 bar of difference. A driver who acts in the middle of the frame has no place in it, so it is for comparisons
    /// with the original only.
    pub fn finish_frame_in_turn(&mut self, frame: FrameTime) -> Vec<Movement> {
        self.finish(frame, group_in_turn)
    }

    /// Moves a vehicle of [`Detail::Kinematic`] by its speed for a time \[s\]. Returns the distance \[m\]. Of its input only the
    /// speed limit of the track counts, which the driver reads from the state.
    pub fn move_kinematically(&mut self, id: VehicleId, dt: f64) -> Option<f64> {
        let vehicle = self.slot(id)?;
        vehicle.state.body.track.max_speed = vehicle.input.track.max_speed;
        self.with_turn(id, |turn| kinematic::kinematic_movement(turn, dt))
    }

    /// Sets the speed \[m/s\] and the acceleration \[m/s2\] of a whole train along the axis of one of its vehicles, for one which
    /// goes without its forces.
    pub fn set_consist_motion(&mut self, id: VehicleId, speed: f64, acceleration: f64) -> bool {
        self.with_turn(id, |turn| {
            kinematic::set_consist_motion(turn, speed, acceleration)
        })
        .is_some()
    }

    /// Lets the air of a whole train settle, as it goes by its forces again.
    pub fn settle_consist_brakes(&mut self, id: VehicleId) -> bool {
        self.with_turn(id, kinematic::settle_consist_brakes).is_some()
    }

    /// Takes everything that happened since the last time, by the order of the ids.
    pub fn take_events(&mut self) -> Vec<VehicleEvent> {
        let mut events = Vec::new();
        for vehicle in self.vehicles.iter_mut().flatten() {
            let id = vehicle.id();
            let own = vehicle.state.outbox.take_events();
            events.extend(own.into_iter().map(|event| VehicleEvent { vehicle: id, event }));
        }
        events
    }

    /// Whether two vehicles hang together by any couplings.
    pub fn are_coupled(&self, one: VehicleId, other: VehicleId) -> bool {
        self.vehicle(one).is_some_and(|vehicle| {
            vehicle.state.couplers.0.iter().any(|coupler| {
                !coupler.couplings.is_none()
                    && coupler.coupled.is_some_and(|coupled| coupled.vehicle == other)
            })
        })
    }
}

/// All steps of a group but the movement of the last one (`update_steps_parallel`).
fn group_steps(group: &mut [&mut Vehicle], settings: &Settings, frame: FrameTime) {
    let places = 0..group.len();
    for _ in 1..frame.steps {
        for me in places.clone() {
            if group[me].state.detail != Detail::Full {
                continue;
            }
            step::compute_total_force(&mut Turn::new(group, me, settings), frame.dt);
        }
        for me in places.clone() {
            let state = &group[me].state;
            if state.detail != Detail::Full || !state.body.awake {
                continue;
            }
            let distance = step::fast_compute_movement(&mut Turn::new(group, me, settings), frame.dt);
            group[me].state.body.moved += distance;
        }
        exchange_air(group, settings, frame.dt);
    }
    for me in places {
        let dt = match group[me].state.detail {
            Detail::Full => frame.dt,
            Detail::Coarse => frame.total(),
            Detail::Kinematic => continue,
        };
        step::compute_total_force(&mut Turn::new(group, me, settings), dt);
    }
}

/// The movement of the last step (`update_movement`).
fn group_movement(group: &mut [&mut Vehicle], settings: &Settings, frame: FrameTime) -> Vec<Movement> {
    let prepared: SmallVec<[usize; FEW]> = (0..group.len()).filter(|me| group[*me].prepared).collect();
    for me in &prepared {
        prepare::switch_off_mains_without_battery(&mut Turn::new(group, *me, settings));
    }
    let moves = prepared
        .into_iter()
        .map(|me| movement(group, me, settings, frame))
        .collect();
    exchange_air(group, settings, frame.dt);
    moves
}

/// What the vehicles get before the last step and their movement in it, one vehicle after another (`TDynamicObject::Update`).
fn group_in_turn(group: &mut [&mut Vehicle], settings: &Settings, frame: FrameTime) -> Vec<Movement> {
    let mut moves = Vec::with_capacity(group.len());
    for me in 0..group.len() {
        if !prepare::own(group[me], frame.total()) {
            continue;
        }
        let mut turn = Turn::new(group, me, settings);
        if prepare::needs_train(turn.vehicle(), frame.total()) {
            prepare::train(&mut turn, frame.total());
        }
        prepare::switch_off_mains_without_battery(&mut turn);
        moves.push(movement(group, me, settings, frame));
    }
    exchange_air(group, settings, frame.dt);
    moves
}

/// The movement of a vehicle in the last step, and the way of the steps before it with it.
fn movement(group: &mut [&mut Vehicle], me: usize, settings: &Settings, frame: FrameTime) -> Movement {
    let dt = if group[me].state.detail == Detail::Coarse {
        frame.total()
    } else {
        frame.dt
    };
    let distance = step::compute_movement(&mut Turn::new(group, me, settings), dt, frame.total());
    Movement {
        vehicle: group[me].id(),
        distance: std::mem::take(&mut group[me].state.body.moved) + distance,
    }
}

/// The air which goes through the hoses of a group after a step (`UpdatePipeCouplers`).
fn exchange_air(group: &mut [&mut Vehicle], settings: &Settings, dt: f64) {
    let waits = |vehicle: &&mut Vehicle| {
        let air = &vehicle.state.air;
        air.brake_pipe.couplers_pending || air.main_pipe.couplers_pending
    };
    if group.iter().any(waits) {
        air::exchange_through_hoses(&mut Turn::new(group, 0, settings), dt);
    }
}

#[cfg(test)]
mod tests;
