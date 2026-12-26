// SPDX-License-Identifier: MPL-2.0
//! The state of all vehicles, for a saved game, for a player who joins, and for a test.

use std::sync::Arc;

use rsz_core::{End, VehicleId};
use rsz_physics::{FleetSnapshot, Placement};
use rsz_track::wayside::RoutePlace;
use rsz_track::{Follower, Network};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::kinematic::PERIOD;
use super::{CrossingGate, Stock, VehicleWorld, WorldState, WorldVehicle, flank, road, strikes};

/// What a vehicle is, beside its state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    /// Its name in the scenery.
    pub name: String,
    /// The folder of its type, as in [`Stock::folder`].
    pub folder: String,
    /// The name of its type.
    pub type_name: String,
    /// Its skin.
    pub skin: Option<String>,
}

/// The state of all vehicles between two frames. That of the tracks and of the wires is saved by
/// [`Network::save`] and [`rsz_track::Wires::save`], and is to be put back first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorldSnapshot {
    /// The vehicles by their ids. None for one which was taken away: its id isn't given again.
    pub vehicles: Vec<Option<(Identity, WorldState)>>,
    /// Their physics.
    pub fleet: FleetSnapshot,
    flank_contacts: flank::Contacts,
    road_contacts: road::Contacts,
    met: Vec<strikes::Met>,
    gates: Vec<CrossingGate>,
    watched: Vec<VehicleId>,
    ticks: u64,
    next_phase: u32,
    /// The time of the simulation \[s\].
    pub time: f64,
}

/// Why a state can't be put back.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum RestoreError {
    /// The type of a vehicle isn't at hand.
    #[error("the vehicle `{name}` is of the type `{type_name}`, which isn't there")]
    NoStock {
        /// The vehicle.
        name: String,
        /// Its type.
        type_name: String,
    },
    /// A vehicle is on a track the scenery hasn't got.
    #[error("the vehicle `{0}` is on a track which isn't there")]
    NoTrack(String),
    /// The two parts of the state don't fit together.
    #[error(transparent)]
    Physics(#[from] rsz_physics::RestoreError),
}

impl WorldVehicle {
    fn identity(&self) -> Identity {
        Identity {
            name: self.name.clone(),
            folder: self.stock.folder.clone(),
            type_name: self.stock.type_name.clone(),
            skin: self.skin.clone(),
        }
    }
}

/// Whether an axle is where one can be.
fn is_on_tracks(axle: &Follower, network: &Network) -> bool {
    axle.position().is_none_or(|place| {
        let known = network
            .track(place.track)
            .is_some_and(|track| usize::from(place.path) < track.paths.len());
        known && place.distance.is_finite() && axle.placement().position.is_finite()
    })
}

/// Whether an antenna is where one can be.
fn is_known(place: &RoutePlace, network: &Network) -> bool {
    let paths = network.track(place.track).map_or(0, |track| track.paths.len());
    usize::from(place.path.unwrap_or(0)) < paths && place.distance.is_finite()
}

impl VehicleWorld {
    /// The state of every vehicle. To be taken between two frames. What is to be reported yet isn't in it.
    pub fn snapshot(&self) -> WorldSnapshot {
        let saved = |vehicle: &Option<Box<WorldVehicle>>| {
            vehicle
                .as_ref()
                .map(|vehicle| (vehicle.identity(), vehicle.state.clone()))
        };
        WorldSnapshot {
            vehicles: self.vehicles.iter().map(saved).collect(),
            fleet: self.fleet.snapshot(),
            flank_contacts: self.flank_contacts.clone(),
            road_contacts: self.road_contacts.clone(),
            met: self.met.clone(),
            gates: self.gates.clone(),
            watched: self.watched.clone(),
            ticks: self.ticks,
            next_phase: self.next_phase,
            time: self.time,
        }
    }

    /// Puts the state of every vehicle back, exactly as it was, on the same scenery with the same settings and buffer stops. The
    /// state of its tracks is to be put back before. `stock` finds the types of the vehicles which aren't here. The ids are those of
    /// the state, so vehicles added or taken away since are taken away or added. With an error nothing is changed.
    pub fn restore(
        &mut self,
        snapshot: &WorldSnapshot,
        network: &Network,
        stock: &mut dyn FnMut(&Identity) -> Option<Arc<Stock>>,
    ) -> Result<(), RestoreError> {
        let mut vehicles: Vec<Option<Box<WorldVehicle>>> = Vec::with_capacity(snapshot.vehicles.len());
        for (index, saved) in snapshot.vehicles.iter().enumerate() {
            let Some((identity, state)) = saved else {
                vehicles.push(None);
                continue;
            };
            let antennas = End::BOTH.into_iter().filter_map(|cab| state.antennas.place(cab));
            if !state.axles.iter().all(|axle| is_on_tracks(axle, network))
                || !antennas.into_iter().all(|place| is_known(&place, network))
            {
                return Err(RestoreError::NoTrack(identity.name.clone()));
            }
            let id = VehicleId::from(index);
            let known = self.vehicle(id).filter(|vehicle| {
                vehicle.stock.type_name == identity.type_name && vehicle.stock.folder == identity.folder
            });
            let stock = known
                .map(|vehicle| Arc::clone(&vehicle.stock))
                .or_else(|| stock(identity));
            let stock = stock.ok_or_else(|| RestoreError::NoStock {
                name: identity.name.clone(),
                type_name: identity.type_name.clone(),
            })?;
            vehicles.push(Some(Box::new(WorldVehicle {
                id,
                name: identity.name.clone(),
                stock,
                skin: identity.skin.clone(),
                state: state.clone(),
                // the ground it slides over is gathered anew
                terrain: None,
                terrain_gathered: false,
                tally: Default::default(),
            })));
        }
        let mut fleet = self.fleet.clone();
        if !self.has_the_same(&vehicles) {
            fleet = rsz_physics::Fleet::new(self.fleet.settings().clone(), self.seed);
            fleet.set_buffer_stops(self.fleet.buffer_stops().to_vec());
            let any = vehicles
                .iter()
                .flatten()
                .map(|vehicle| &**vehicle)
                .chain(self.vehicles())
                .next();
            let Some(any) = any.map(|vehicle| Arc::clone(&vehicle.stock)) else {
                // no vehicle there and none here, and the ids which were given are all that is lost
                self.put_back(snapshot, Vec::new(), fleet);
                return Ok(());
            };
            for vehicle in &vehicles {
                // one which was taken away leaves its number behind
                let (name, stock) = vehicle
                    .as_ref()
                    .map_or(("", &any), |vehicle| (&vehicle.name, &vehicle.stock));
                let id = fleet.add(name, Arc::clone(&stock.definition), &Placement::default());
                if vehicle.is_none() {
                    fleet.remove(id);
                }
            }
        }
        fleet.restore(&snapshot.fleet)?;
        self.put_back(snapshot, vehicles, fleet);
        Ok(())
    }

    /// Whether these are the vehicles which are here, by their ids, their names and their types.
    fn has_the_same(&self, vehicles: &[Option<Box<WorldVehicle>>]) -> bool {
        self.vehicles.len() == vehicles.len()
            && self
                .vehicles
                .iter()
                .zip(vehicles)
                .all(|(own, other)| match (own, other) {
                    (Some(own), Some(other)) => {
                        own.name == other.name && Arc::ptr_eq(&own.stock, &other.stock)
                    }
                    (None, None) => true,
                    _ => false,
                })
    }

    fn put_back(
        &mut self,
        snapshot: &WorldSnapshot,
        vehicles: Vec<Option<Box<WorldVehicle>>>,
        fleet: rsz_physics::Fleet,
    ) {
        self.vehicles = vehicles;
        self.fleet = fleet;
        self.flank_contacts.clone_from(&snapshot.flank_contacts);
        self.road_contacts.clone_from(&snapshot.road_contacts);
        self.met.clone_from(&snapshot.met);
        // those of the scenery are as many as ever
        for (gate, saved) in self.gates.iter_mut().zip(&snapshot.gates) {
            *gate = *saved;
        }
        self.watched.clone_from(&snapshot.watched);
        self.ticks = snapshot.ticks;
        self.next_phase = snapshot.next_phase % PERIOD;
        self.time = snapshot.time;
        self.report = Default::default();
        for id in self.ids() {
            // of a state from before the vehicle had its wipers
            let wipers = self.vehicle(id).map_or(0, |vehicle| vehicle.stock.parts.wipers);
            if let Some(body) = self.fleet.vehicle_mut(id) {
                body.state.cab.wipers.fit(wipers);
            }
            if let Some(input) = self.vehicle(id).map(|vehicle| vehicle.state.input) {
                self.fleet.set_input(id, input);
            }
        }
    }
}
