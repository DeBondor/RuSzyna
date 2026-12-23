// SPDX-License-Identifier: MPL-2.0
//! A train goes over to another machine, which moves it from then on.

use rsz_core::{End, VehicleId};
use rsz_physics::VehicleState;
use rsz_track::Network;
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::limits::{Limits, Unsound, check};
use super::replica::{FASTEST, ShownPlace, TrainPlace};
use crate::world::frame::Frame;
use crate::world::{VehicleWorld, WorldState, WorldVehicle};

/// The couplers of a train give less than this over its length \[m\].
const MOST_SLACK: f64 = 10.0;

/// The whole state of a train between two frames, about 6 kB a vehicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainState {
    /// Where its first vehicle in the list is.
    pub place: TrainPlace,
    /// Its vehicles.
    pub vehicles: Vec<(VehicleId, VehicleState, WorldState)>,
}

/// Why the state of a train isn't taken over.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum HandOverError {
    /// It holds nothing, one vehicle twice, or one which isn't here.
    #[error("the train has no vehicle, or one which isn't there")]
    Vehicles,
    /// This machine moves the vehicle itself.
    #[error("the vehicle {} is moved here", .0.index())]
    NotAReplica(VehicleId),
    /// The couplings of a vehicle don't fit those of the others, or it is coupled here to one outside of the train.
    #[error("the couplings of the vehicle {} don't fit", .0.index())]
    Couplings(VehicleId),
    /// Its place isn't on the tracks here.
    #[error("the train has no place on the tracks")]
    Place,
    /// Something in it makes no sense.
    #[error(transparent)]
    Unsound(#[from] Unsound),
}

impl TrainState {
    fn state(&self, id: VehicleId) -> Option<&VehicleState> {
        self.vehicles
            .iter()
            .find(|(own, ..)| *own == id)
            .map(|(_, state, _)| state)
    }
}

impl VehicleWorld {
    /// The state of a whole train, for the machine which is to move it from now on. Here it is made a replica then.
    pub fn hand_over(&self, id: VehicleId, network: &Network) -> Option<TrainState> {
        let train = self.train(id, End::Front, Couplings::COUPLER);
        let vehicles: Vec<_> = train
            .into_iter()
            .filter_map(|(id, _)| {
                let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
                Some((id, body.state.clone(), vehicle.state.clone()))
            })
            .collect();
        let first = vehicles.first()?.0;
        Some(TrainState {
            place: self.train_place(first, network)?,
            vehicles,
        })
    }

    /// Whether every coupling of the train is one of two of its own vehicles, there and here.
    fn fit_together(&self, train: &TrainState) -> Result<(), HandOverError> {
        for (id, state, _) in &train.vehicles {
            let here = self.fleet.vehicle(*id).ok_or(HandOverError::Vehicles)?;
            for end in End::BOTH {
                let mutual = state.couplers[end].coupled.is_none_or(|coupled| {
                    let back = train
                        .state(coupled.vehicle)
                        .and_then(|other| other.couplers[coupled.end].coupled);
                    coupled.vehicle != *id && back.is_some_and(|back| back.vehicle == *id && back.end == end)
                });
                let left = here.state.couplers[end]
                    .coupled
                    .is_some_and(|coupled| train.state(coupled.vehicle).is_none());
                if !mutual || left {
                    return Err(HandOverError::Couplings(*id));
                }
            }
        }
        Ok(())
    }

    /// Takes a train over from another machine: it goes on here from the state it had there. Its driver is as that state has him;
    /// [`VehicleWorld::set_crew`] changes it. With an error nothing is changed.
    pub fn take_over(&mut self, train: &TrainState, network: &mut Network) -> Result<(), HandOverError> {
        let ids: Vec<VehicleId> = train.vehicles.iter().map(|(id, ..)| *id).collect();
        let Some(first) = ids.first().copied() else {
            return Err(HandOverError::Vehicles);
        };
        check(train, &Limits::STATE)?;
        let is_sane = |state: &VehicleState| {
            let speeds = [state.body.velocity, state.off_track.speed];
            speeds.iter().all(|speed| speed.abs() <= FASTEST)
        };
        if !train.vehicles.iter().all(|(_, state, _)| is_sane(state)) {
            return Err(HandOverError::Unsound(Unsound::Number));
        }
        for (at, id) in ids.iter().enumerate() {
            let vehicle = self.vehicle(*id).ok_or(HandOverError::Vehicles)?;
            if ids[..at].contains(id) {
                return Err(HandOverError::Vehicles);
            }
            if !vehicle.is_replica() {
                return Err(HandOverError::NotAReplica(*id));
            }
        }
        self.fit_together(train)?;
        let place = ShownPlace {
            anchor: train.place,
            travelled: train.place.travelled,
            speed: train.place.speed,
            acceleration: train.place.acceleration,
        };
        if !place.is_sound(network) {
            return Err(HandOverError::Place);
        }
        // the couplings first, for they say how the vehicles stand
        for (id, state, _) in &train.vehicles {
            if let Some(body) = self.fleet.vehicle_mut(*id) {
                body.state.couplers = state.couplers.clone();
            }
        }
        self.show_train(first, &place, network);
        for (id, state, world) in &train.vehicles {
            // the couplers give, so each stands a little off the place it has in a straightened train
            let off = self.vehicle(*id).map_or(0.0, |vehicle| {
                (world.frame.position - vehicle.state.frame.position).dot(vehicle.state.frame.front)
            });
            if off.abs() < MOST_SLACK && !state.off_track.active {
                self.move_vehicle(*id, off, network);
            }
            self.take_vehicle_over(*id, state, world, &ids, network);
        }
        self.report.trains_changed = true;
        Ok(())
    }

    fn take_vehicle_over(
        &mut self,
        id: VehicleId,
        body: &VehicleState,
        world: &WorldState,
        train: &[VehicleId],
        network: &Network,
    ) {
        let Some(own) = self.fleet.vehicle_mut(id) else {
            return;
        };
        let before = std::mem::replace(&mut own.state, body.clone());
        // what is around the vehicle is found here anew
        own.state.neighbours = before.neighbours;
        own.state.track_ends = before.track_ends;
        own.state.outbox = Default::default();
        let off_track = own.state.off_track.active;
        let driver = own.state.driver;
        let known = |crossing: rsz_core::TrackId| network.track(crossing).is_some();
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let state = &mut vehicle.state;
        let axles = state.axles.clone();
        let mut taken = WorldState {
            // where it is on the tracks is known here, and to the tracks
            axles,
            active_axle: state.active_axle,
            axle_distance: state.axle_distance,
            registered: state.registered,
            placed: world.placed,
            travelled: world.travelled,
            frame: state.frame,
            before: state.before,
            shade: state.shade,
            forks: state.forks.clone(),
            enabled: state.enabled,
            waiting: state.waiting,
            // they went along here too, and the clock of the other machine isn't this one's
            antennas: state.antennas.clone(),
            unread: state.unread,
            radio: Default::default(),
            joints: state.joints.clone(),
            section_lights: state.section_lights.clone(),
            contacts: state.contacts.clone(),
            kinematics: Default::default(),
            input: state.input,
            replica: None,
            on_ground: off_track,
            owner: world.owner.filter(|owner| train.contains(owner)),
            ..world.clone()
        };
        if taken.moves.pantographs.len() != state.moves.pantographs.len() {
            taken.moves.pantographs.clone_from(&state.moves.pantographs);
        }
        if let Some(crew) = &mut taken.crew {
            crew.ways.retain(|(crossing, _)| known(*crossing));
        }
        if off_track {
            taken.frame = Frame::on_ground(&body.off_track.pose);
        }
        vehicle.state = taken;
        (vehicle.terrain, vehicle.terrain_gathered) = (None, false);
        self.fleet.set_driver(id, driver);
        self.locate(id);
    }

    /// The vehicles this machine moves.
    pub fn own_vehicles(&self) -> impl Iterator<Item = &WorldVehicle> {
        self.vehicles().filter(|vehicle| !vehicle.is_replica())
    }
}
