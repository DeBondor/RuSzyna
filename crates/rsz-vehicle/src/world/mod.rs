// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/DynObj.h (vehicle_table), vehicle/dynamic/vehicletable.cpp
//! All vehicles of a simulation in their world: on the tracks, under the wires, beside one another.
//!
//! The physics of the vehicles is in the [`Fleet`]; here it gets the track under every vehicle, its neighbours, the voltage over it
//! and the bodies it runs into, and here what it moved by is gone along the tracks. A frame has three parts, for the drivers act
//! between them:
//!
//! 1. [`VehicleWorld::begin`]: neighbours, wires, all steps of the forces, contacts from the side;
//! 2. [`VehicleWorld::prepare`] for each vehicle in the order of [`VehicleWorld::ids`]; its driver acts right after it;
//! 3. [`VehicleWorld::finish`]: the movement along the tracks, and all that follows it.
//!
//! [`VehicleWorld::step`] does the three at once.

pub mod buffer_stops;
mod coupler_physics;
mod couplings;
pub mod crew;
mod cross_ways;
mod flank;
mod forks;
mod frame;
mod kinematic;
mod lamps;
pub mod loads;
mod movement;
mod neighbours;
pub mod network;
mod off_track;
mod off_track_contacts;
pub mod placing;
mod queries;
mod repair;
mod report;
mod road;
mod road_traffic;
mod settings;
mod snapshot;
mod step;
mod stock;
pub mod strikes;
mod surroundings;
mod sweeping;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod threads;
pub mod tidings;
mod track_input;
mod trains;
mod trainset_crew;
mod vehicle;
mod wayside;
mod wipers;
mod wires;

use rsz_core::VehicleId;
use rsz_physics::Fleet;
use rsz_track::Network;

pub use couplings::{CouplingError, UsedAdapter};
pub use crew::{Crew, Plan};
pub use frame::Frame;
pub use neighbours::Found;
pub use off_track_contacts::Overlap;
pub use queries::{BodyMotion, DoorsOpen, Facts, TrainMeasures};
pub use report::{CellContent, Notice, Report, Sign};
pub use road::CrossingGate;
pub use road_traffic::RoadUsers;
pub use settings::Settings;
pub use snapshot::{Identity, RestoreError, WorldSnapshot};
pub use stock::{Stock, StockModels};
pub use strikes::Strike;
pub use surroundings::{NoTerrain, Surroundings, Terrain, WeatherAround};
pub use tidings::{PastFork, Tiding};
pub use trains::Joint;
pub use vehicle::{Contact, Kinematics, SnowUnder, WorldState, WorldVehicle};

use crate::flank::zones::FlankZones;
use crate::road::zones::RoadZones;
use buffer_stops::StopPlaces;
use threads::Threads;

/// All vehicles of a simulation.
#[derive(Clone, Debug)]
pub struct VehicleWorld {
    fleet: Fleet,
    /// By their ids, as in the fleet.
    vehicles: Vec<Option<Box<WorldVehicle>>>,
    settings: Settings,
    threads: Threads,
    /// What all dice of the vehicles come from.
    seed: u64,
    flank_zones: FlankZones,
    road_zones: RoadZones,
    /// The buffer stops at the ends of the tracks.
    stops: StopPlaces,
    /// The vehicles which touch from the side.
    flank_contacts: flank::Contacts,
    /// The vehicles which touch on a road.
    road_contacts: road::Contacts,
    /// The ends which hit trains of another machine lately.
    met: Vec<strikes::Met>,
    /// The level crossings, and whether a train keeps them closed.
    gates: Vec<CrossingGate>,
    /// The trains whose couplers are reckoned by the physical model, with the trains near them.
    watched: Vec<VehicleId>,
    /// The steps so far.
    ticks: u64,
    /// The phase of the next train which goes without its forces.
    next_phase: u32,
    /// The time of the simulation \[s\].
    time: f64,
    /// What has happened since the last report was given out.
    report: Report,
}

impl VehicleWorld {
    /// A world without vehicles, on the tracks of a scenery. The seed decides all chances.
    pub fn new(network: &Network, physics: rsz_physics::Settings, settings: Settings, seed: u64) -> Self {
        let road_zones = RoadZones::new(network, settings.road_junctions);
        Self {
            fleet: Fleet::new(physics, seed),
            vehicles: Vec::new(),
            settings,
            threads: Threads::default(),
            seed,
            flank_zones: FlankZones::new(network),
            gates: road::gates(&road_zones),
            road_zones,
            stops: StopPlaces::default(),
            flank_contacts: flank::Contacts::default(),
            road_contacts: road::Contacts::default(),
            met: Vec::new(),
            watched: Vec::new(),
            ticks: 0,
            next_phase: 0,
            time: 0.0,
            report: Report::default(),
        }
    }

    /// The physics of the vehicles.
    pub fn fleet(&self) -> &Fleet {
        &self.fleet
    }

    /// The physics of the vehicles, for commands and settings. Vehicles are to be added and taken away here, not there.
    pub fn fleet_mut(&mut self) -> &mut Fleet {
        &mut self.fleet
    }

    /// The settings of the world. Those of the physics are in [`Fleet::settings`].
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Where the vehicles on the two ways of a switch come too near to each other.
    pub fn flank_zones(&self) -> &FlankZones {
        &self.flank_zones
    }

    /// Where the roads cross the rails and, if so set, one another.
    pub fn road_zones(&self) -> &RoadZones {
        &self.road_zones
    }

    /// Changes the settings. Whether road vehicles meet at junctions is decided once, by [`VehicleWorld::new`].
    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = Settings {
            road_junctions: self.settings.road_junctions,
            ..settings
        };
    }

    /// A vehicle.
    pub fn vehicle(&self, id: VehicleId) -> Option<&WorldVehicle> {
        self.vehicles.get(id.index())?.as_deref()
    }

    /// A vehicle, to change what no command changes. Its place is changed by [`VehicleWorld::place`].
    pub(crate) fn vehicle_mut(&mut self, id: VehicleId) -> Option<&mut WorldVehicle> {
        self.vehicles.get_mut(id.index())?.as_deref_mut()
    }

    /// All vehicles, by their ids.
    pub fn vehicles(&self) -> impl Iterator<Item = &WorldVehicle> {
        self.vehicles.iter().flatten().map(|vehicle| &**vehicle)
    }

    /// The ids of all vehicles, in the order they are stepped in. An id is never given again.
    pub fn ids(&self) -> Vec<VehicleId> {
        self.vehicles().map(WorldVehicle::id).collect()
    }

    /// The vehicle with a name.
    pub fn find(&self, name: &str) -> Option<VehicleId> {
        self.vehicles()
            .find(|vehicle| vehicle.name == name)
            .map(WorldVehicle::id)
    }

    /// How long the vehicles have been stepped \[s\].
    pub fn time(&self) -> f64 {
        self.time
    }

    /// The trains of these vehicles have their couplers reckoned by the physical model, with
    /// [`rsz_physics::settings::CouplerModel::Marked`]: those of persons. The trains they close in on go with them.
    pub fn watch_trains(&mut self, of: Vec<VehicleId>) {
        self.watched = of;
    }
}
