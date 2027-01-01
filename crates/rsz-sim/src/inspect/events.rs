// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_eventqueue, update_section_scenario, update_section_vehicle, update_section_engine)
//! Read-only debug snapshots of queued events, vehicle activity counts, consist pressures and pantograph wire contacts.

use rsz_core::{End, EventId, VehicleId, WireId};
use rsz_vehicle_def::fiz::Couplings;

use crate::sim::Simulation;

/// Hard upper bound on queued event rows returned per call, preventing hostile-count allocations.
const MAX_QUEUED_EVENTS: usize = 256;
/// Maximum number of cars shown in the consist cylinder pressure column (`ch1..ch0`).
const MAX_CONSIST_PRESSURES: usize = 10;

/// An event currently waiting in the simulation queue.
#[derive(Clone, Debug, PartialEq)]
pub struct QueuedEvent {
    /// Its identifier.
    pub id: EventId,
    /// Its name.
    pub name: String,
    /// The simulation time when it is scheduled to run \[s\].
    pub launch_time: f64,
    /// Seconds remaining until it runs (`max(0.0, launch_time - now)`).
    pub delay: f64,
    /// Whether another event of the same name follows it (`m_sibling`).
    pub joint: bool,
    /// The vehicle which set it off, and its name (`m_activator`).
    pub activator: Option<(VehicleId, String)>,
}

/// Wire and substation details for one pantograph of a vehicle.
#[derive(Clone, Debug, PartialEq)]
pub struct PantographWire {
    /// Zero-based index of the pantograph.
    pub index: usize,
    /// The wire span it touches, if any.
    pub wire: Option<WireId>,
    /// Names of the substations feeding the two ends of that wire.
    pub power_sources: [Option<String>; 2],
    /// First endpoint of the wire span \[m\].
    pub point1: Option<[f64; 3]>,
    /// Arc strength at this pantograph, 0 to 1.
    pub arc: f32,
}

impl Simulation {
    /// Active and enabled vehicle counts (`vehicles active: {} of {} enabled`).
    pub fn vehicle_counts(&self) -> (usize, usize) {
        let fleet = self.rail.vehicles.fleet();
        let mut active = 0;
        let mut enabled = 0;
        for vehicle in self.rail.vehicles.vehicles() {
            if vehicle.state.enabled && !vehicle.state.waiting {
                enabled += 1;
                if fleet
                    .vehicle(vehicle.id())
                    .is_some_and(|body| body.state.body.awake)
                {
                    active += 1;
                }
            }
        }
        (active, enabled)
    }

    /// Events waiting in the queue, in the order they will run, at most `limit` of them: those whose name with the vehicle which set
    /// them off contains `search`, whatever the case of its letters, and with `of` only those this vehicle set off. Ignored events and
    /// those which only drivers read are left out, as in the original.
    pub fn queued_events(&self, search: &str, of: Option<VehicleId>, limit: usize) -> Vec<QueuedEvent> {
        let program = self.events.program();
        let now = self.time();
        let filter = search.trim().to_lowercase();
        let name_of = |id: VehicleId| {
            let vehicle = self.rail.vehicles.vehicle(id)?;
            Some((id, vehicle.name().to_owned()))
        };
        let queue = self.events.state().queue();
        queue
            .filter(|run| !program.is_ignored(run.event) && !program.is_passive(run.event))
            .filter(|run| of.is_none() || run.activator == of)
            .filter_map(|run| {
                let name = program.event_name(run.event).map_or("", |name| &**name);
                let activator = run.activator.and_then(name_of);
                let is_meant = filter.is_empty() || {
                    let by = activator.as_ref().map(|(_, by)| format!(" (by: {by})"));
                    format!("{name}{}", by.unwrap_or_default())
                        .to_lowercase()
                        .contains(&filter)
                };
                is_meant.then(|| QueuedEvent {
                    id: run.event,
                    name: name.to_owned(),
                    launch_time: run.time,
                    delay: (run.time - now).max(0.0),
                    joint: program.next_of_name(run.event).is_some(),
                    activator,
                })
            })
            .take(limit.min(MAX_QUEUED_EVENTS))
            .collect()
    }

    /// Brake cylinder pressures \[bar\] of up to 10 vehicles along the consist of `vehicle` (`TTrain::fPress[0..10][0]`).
    pub fn vehicle_consist_pressures(&self, vehicle: VehicleId) -> Vec<f64> {
        let fleet = self.rail.vehicles.fleet();
        let Some(own) = fleet.vehicle(vehicle) else {
            return Vec::new();
        };
        let lead_end = if own.state.cab.active < 0 {
            End::Rear
        } else {
            End::Front
        };
        let train = self.rail.vehicles.train(vehicle, lead_end, Couplings::COUPLER);
        train
            .into_iter()
            .take(MAX_CONSIST_PRESSURES)
            .filter_map(|(id, _)| {
                fleet
                    .vehicle(id)
                    .map(|body| body.state.air.brakes.cylinder_pressure)
            })
            .collect()
    }

    /// Overhead wire contact and arc information for each pantograph of `vehicle`.
    pub fn vehicle_pantograph_wires(&self, vehicle: VehicleId) -> Vec<PantographWire> {
        let Some(world_vehicle) = self.rail.vehicles.vehicle(vehicle) else {
            return Vec::new();
        };
        let wires = &self.rail.wires;
        let sources = wires.sources();
        world_vehicle
            .state
            .contacts
            .iter()
            .enumerate()
            .map(|(index, contact)| {
                let wire = contact.wire.and_then(|id| wires.wire(id));
                let power_sources = wire.map_or([None, None], |w| {
                    w.power.map(|src| {
                        src.and_then(|id| sources.get(id.index()))
                            .and_then(|s| s.name.as_ref())
                            .map(|name| name.to_string())
                    })
                });
                let point1 = wire.map(|w| w.ends[0].to_array());
                PantographWire {
                    index,
                    wire: contact.wire,
                    power_sources,
                    point1,
                    arc: contact.arc,
                }
            })
            .collect()
    }
}
