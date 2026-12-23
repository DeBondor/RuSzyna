// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadPoint.cpp (prepare, update_spawn, update_despawn)
//! The vehicles as the roads see them: who comes to a junction or a crossing, and those of a spawn point, which are put on the road
//! by turns and wait off it in between.

use rsz_core::{End, MemCellId, TrackId, VehicleId};
use rsz_physics::VehicleCommand;
use rsz_track::road::{RoadVehicle, Vehicles};
use rsz_track::{Network, Over};
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;

/// The bit of road vehicles in the categories of the original. What runs on rails as well isn't one here.
const ROAD: i32 = 2;

/// The vehicles, lent to [`rsz_track::road::Roads::update`]: made by [`VehicleWorld::road_users`].
#[derive(Clone, Copy)]
pub struct RoadUsers<'a> {
    world: &'a VehicleWorld,
    cells: &'a dyn Fn(MemCellId) -> Option<[f64; 2]>,
}

impl Vehicles for RoadUsers<'_> {
    fn vehicle(&self, id: VehicleId) -> Option<RoadVehicle> {
        let vehicle = self.world.vehicle(id)?;
        if !vehicle.state.enabled || vehicle.track().is_none() {
            return None;
        }
        let person = vehicle.state.crew.as_ref().is_some_and(|crew| crew.person);
        Some(RoadVehicle {
            position: vehicle.state.frame.position,
            velocity: self.world.fleet.vehicle(id)?.state.body.velocity,
            length: vehicle.stock.definition.length(),
            on_road: vehicle.stock.definition.category_flag() == ROAD,
            by_player: person || vehicle.state.riders > 0 || vehicle.is_replica(),
        })
    }

    fn way_over(&self, id: VehicleId, crossing: TrackId) -> Option<Over> {
        self.world.vehicle(id)?.state.crew.as_ref()?.way_over(crossing)
    }

    fn cell(&self, cell: MemCellId) -> f64 {
        (self.cells)(cell).map_or(0.0, |values| values[0])
    }
}

impl VehicleWorld {
    /// The vehicles as the roads ask for them. `cells` gives the two values of a memory cell.
    pub fn road_users<'a>(&'a self, cells: &'a dyn Fn(MemCellId) -> Option<[f64; 2]>) -> RoadUsers<'a> {
        RoadUsers { world: self, cells }
    }

    /// Takes a vehicle off the road to wait for its next turn, as those of a spawn point do: it stays in the simulation, uncoupled,
    /// but it isn't stepped, nobody meets it, and it isn't to be drawn ([`super::WorldState::waiting`]). False: there is none such.
    ///
    /// For [`rsz_track::road::RoadEffect::Remove`] of a vehicle its [`rsz_track::road::Traffic`] keeps, and once for each it is
    /// given at the start. Any other vehicle is taken away with [`VehicleWorld::remove`].
    pub fn wait_off_road(&mut self, network: &mut Network, id: VehicleId) -> bool {
        if self.vehicle(id).is_none() {
            return false;
        }
        for end in End::BOTH {
            self.part_by_force(id, end);
        }
        self.leave_train(id);
        self.watched.retain(|other| *other != id);
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return false;
        };
        let state = &mut vehicle.state;
        (state.waiting, state.enabled) = (true, false);
        if let Some(track) = state.registered.take() {
            network.remove_vehicle(track, id);
        }
        for axle in &mut state.axles {
            axle.remove(network, id, &mut self.report.effects);
        }
        state.antennas.lift();
        // those which stood next to it see it no more
        self.fleet.set_neighbours(id, Default::default());
        self.report.trains_changed = true;
        true
    }

    /// Puts a vehicle on a road, whole, its front to the end of the lane, going so fast \[km/h\], its middle at a distance from the
    /// start of the lane \[m\]: for [`rsz_track::road::RoadEffect::Put`]. Its driver is to be told the speed as by the command
    /// `Timetable:`, and forgets the road he knew. False: there is no such vehicle or lane, or the place makes no sense.
    pub fn put_on_road(
        &mut self,
        network: &mut Network,
        id: VehicleId,
        lane: TrackId,
        distance: f64,
        velocity: f64,
    ) -> bool {
        let Some(vehicle) = self.vehicle(id) else {
            return false;
        };
        let end = distance + 0.5 * vehicle.stock.definition.length();
        if network.track(lane).is_none() || !end.is_finite() || !velocity.is_finite() {
            return false;
        }
        self.order(id, VehicleCommand::RepairDamage);
        if let Some(body) = self.fleet.vehicle_mut(id) {
            body.state.body.velocity = velocity / 3.6;
            body.state.body.speed = velocity.abs();
        }
        self.move_to(network, id, lane, end, false)
    }

    /// Nothing joins an end any more, whatever held it.
    fn part_by_force(&mut self, id: VehicleId, end: End) {
        let coupled = |world: &Self, id: VehicleId, end: End| {
            world
                .fleet
                .vehicle(id)
                .and_then(|body| body.state.couplers[end].coupled)
        };
        let Some(other) = coupled(self, id, end) else {
            return;
        };
        for (id, end) in [(id, end), (other.vehicle, other.end)] {
            if let Some(body) = self.fleet.vehicle_mut(id) {
                let coupler = &mut body.state.couplers[end];
                (coupler.coupled, coupler.couplings) = (None, Couplings(0));
            }
        }
    }
}
