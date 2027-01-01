// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_coupler, render_section_coupler)
//! Finding, inspecting and tuning couplers from a debug panel.

use rsz_core::glam::DVec3;
use rsz_core::{End, VehicleId};
use rsz_dynamics::coupler::EndParameters;
use rsz_physics::settings::CouplerModel;

use crate::sim::Simulation;

/// The coupler nearest to a point in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CouplerPick {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Which of its ends.
    pub end: End,
    /// How far the coupler is from the point \[m\].
    pub distance: f64,
}

fn parameters_finite(p: &EndParameters) -> bool {
    let spring_ok = |s: &rsz_dynamics::coupler::SpringCurve| {
        s.stiffness.is_finite()
            && s.stiffness > 0.0
            && s.travel.is_finite()
            && s.travel >= 0.0
            && s.progression.is_finite()
            && (0.0..1.0).contains(&s.progression)
    };
    spring_ok(&p.buffers)
        && spring_ok(&p.draw_gear)
        && p.slack.is_finite()
        && p.buffers_unloading.is_finite()
        && p.draw_gear_unloading.is_finite()
        && p.damping.is_finite()
        && p.damping >= 0.0
        && p.link_stiffness.is_finite()
        && p.link_stiffness > 0.0
        && p.crush_force.is_finite()
        && p.crush_force > 0.0
        && p.solid_restitution.is_finite()
        && (0.05..=0.95).contains(&p.solid_restitution)
        && p.link.yield_force.is_finite()
        && p.link.ultimate.is_finite()
        && p.link.hardening.is_finite()
        && p.link.hardening > 0.0
}

impl Simulation {
    /// The coupler nearest to `point` within `radius` \[m\]. None if none is within reach or the inputs are not finite.
    pub fn nearest_coupler(&self, point: DVec3, radius: f64) -> Option<CouplerPick> {
        if !point.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return None;
        }
        let max_sq = radius * radius;
        let mut best: Option<(f64, VehicleId, End)> = None;
        for vehicle in self.rail.vehicles.vehicles() {
            if !vehicle.state.enabled || vehicle.state.waiting {
                continue;
            }
            // Quick coarse cull by vehicle centre plus half-length and radius.
            let centre_dist_sq = vehicle.state.frame.position.distance_squared(point);
            let bound = vehicle.stock.definition.length() * 0.5 + radius + 2.0;
            if centre_dist_sq > bound * bound {
                continue;
            }
            for end in End::BOTH {
                let place = vehicle.end(end);
                let dist_sq = place.distance_squared(point);
                if dist_sq <= max_sq && best.is_none_or(|(best_sq, ..)| dist_sq < best_sq) {
                    best = Some((dist_sq, vehicle.id(), end));
                }
            }
        }
        best.map(|(dist_sq, vehicle, end)| CouplerPick {
            vehicle,
            end,
            distance: dist_sq.sqrt(),
        })
    }

    /// Whether the physical coupler model reckons the coupling at an end of a vehicle (`coupler_physics_at`).
    pub fn coupler_physical_at(&self, vehicle: VehicleId, end: End) -> bool {
        let fleet = self.rail.vehicles.fleet();
        let Some(own) = fleet.vehicle(vehicle) else {
            return false;
        };
        match fleet.settings().couplers {
            CouplerModel::Linear => false,
            CouplerModel::All => true,
            CouplerModel::Marked => {
                own.state.body.coupler_physics
                    || own.state.neighbours[end]
                        .and_then(|neighbour| fleet.vehicle(neighbour.vehicle))
                        .is_some_and(|other| other.state.body.coupler_physics)
            }
        }
    }

    /// The neighbour at an end, if this machine moves it: what another one moves isn't touched here.
    fn own_neighbour(&self, vehicle: VehicleId, end: End) -> Option<rsz_physics::Neighbour> {
        let vehicles = &self.rail.vehicles;
        let neighbour = vehicles.fleet().vehicle(vehicle)?.state.neighbours[end]?;
        let is_own = |known: &rsz_vehicle::world::WorldVehicle| !known.is_replica();
        vehicles
            .vehicle(neighbour.vehicle)
            .is_some_and(is_own)
            .then_some(neighbour)
    }

    /// Sets the physical coupler parameters of an end (and optionally of the neighbour's facing end) for live tuning in debug mode.
    /// Returns false if the simulation is a network client, the vehicle is absent or a replica, or any number is out of range.
    pub fn set_coupler_parameters(
        &mut self,
        vehicle: VehicleId,
        end: End,
        mut parameters: EndParameters,
        both_ends: bool,
    ) -> bool {
        if !self.rail.leads || !parameters_finite(&parameters) {
            return false;
        }
        if self.rail.vehicles.vehicle(vehicle).is_none_or(|v| v.is_replica()) {
            return false;
        }
        parameters.link.yield_force = parameters.link.yield_force.min(parameters.link.ultimate);
        let neighbour = self.own_neighbour(vehicle, end);
        let fleet = self.rail.vehicles.fleet_mut();
        let Some(body) = fleet.vehicle_mut(vehicle) else {
            return false;
        };
        body.state.couplers[end].parameters = parameters;
        if both_ends
            && let Some(neighbour) = neighbour
            && let Some(other) = fleet.vehicle_mut(neighbour.vehicle)
        {
            other.state.couplers[neighbour.end].parameters = parameters;
        }
        true
    }

    /// Resets the permanent plastic elongation of a coupler (and optionally of the neighbour's facing end).
    /// Returns false if the simulation is a network client or the vehicle is absent or a replica.
    pub fn reset_coupler_stretch(&mut self, vehicle: VehicleId, end: End, both_ends: bool) -> bool {
        if !self.rail.leads {
            return false;
        }
        if self.rail.vehicles.vehicle(vehicle).is_none_or(|v| v.is_replica()) {
            return false;
        }
        let neighbour = self.own_neighbour(vehicle, end);
        let fleet = self.rail.vehicles.fleet_mut();
        let Some(body) = fleet.vehicle_mut(vehicle) else {
            return false;
        };
        body.state.couplers[end].pair.elongation = 0.0;
        if both_ends
            && let Some(neighbour) = neighbour
            && let Some(other) = fleet.vehicle_mut(neighbour.vehicle)
        {
            other.state.couplers[neighbour.end].pair.elongation = 0.0;
        }
        true
    }
}
