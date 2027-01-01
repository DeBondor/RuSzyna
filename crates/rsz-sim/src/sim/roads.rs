// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadPoint.cpp in what the traffic does to the simulation
//! The traffic on the roads with lanes: the cars of the points where they appear, junctions and level crossings.

use rsz_core::VehicleId;
use rsz_events::{Contents, Events};
use rsz_physics::VehicleCommand;
use rsz_physics::types::{Scope, Side};
use rsz_text::Diagnostics;
use rsz_track::road::{RoadEffect, RoadPoint, SpawnVehicle, Traffic};
use rsz_vehicle::world::placing::{Placing, Seat};
use rsz_vehicle_def::fiz::Couplings;

use super::railway::Railway;
use crate::happening::Happening;
use crate::load::Content;
use crate::load::kind::KindKey;

/// The kind of a car a spawn point names.
pub(crate) fn kind_of(vehicle: &SpawnVehicle) -> KindKey {
    let skin = Some(vehicle.skin.as_str()).filter(|skin| !skin.is_empty());
    KindKey::new(&vehicle.folder, &vehicle.kind, skin)
}

/// The traffic of a scenery, with all its cars made and waiting for their turns.
pub(crate) fn begin(content: &Content, rail: &mut Railway, events: &mut Events) {
    let (traffic, wanted) = Traffic::new(&content.roads, content.seed);
    rail.traffic = traffic;
    for car in wanted {
        let point = content.roads.points().get(car.point);
        let Some(RoadPoint::Spawn { spawn, lane }) = point.map(|point| &point.what) else {
            continue;
        };
        let (Some(described), Some((track, distance))) = (spawn.vehicles.get(car.kind), *lane) else {
            continue;
        };
        let Some(kind) = content.depot.kind(&kind_of(described), &Diagnostics::default()) else {
            continue;
        };
        let length = kind.stock.definition.length();
        let mut placing = Placing::new(car.name, kind.stock.clone(), track, distance + 0.5 * length);
        placing.skin = Some(described.skin.clone()).filter(|skin| !skin.is_empty());
        placing.seat = Seat::HeadCab;
        placing.load = described.load_kind.clone();
        placing.load_amount = described.load as f32;
        // it is ready to go
        placing.velocity = 0.1;
        let id = match rail.vehicles.place(&mut rail.network, &placing) {
            Ok(id) => id,
            Err(error) => {
                tracing::warn!("a car of a spawn point: {error}");
                continue;
            }
        };
        rail.with_drivers(events, |drivers, around| {
            drivers.seat(around, id, Seat::HeadCab, false)
        });
        rail.traffic.keep(car.point, id, length);
        rail.vehicles.wait_off_road(&mut rail.network, id);
    }
}

/// The traffic goes on, before the drivers act.
pub(crate) fn step(content: &Content, rail: &mut Railway, events: &mut Events, dt: f64) {
    if content.roads.is_empty() {
        return;
    }
    let mut effects = Vec::new();
    let cells = |cell| events.cell(cell).map(|contents| contents.values);
    let users = rail.vehicles.road_users(&cells);
    content
        .roads
        .update(&mut rail.traffic, &rail.network, &users, dt, &mut effects);
    for effect in effects {
        match effect {
            RoadEffect::Put {
                vehicle,
                track,
                distance,
                velocity,
            } => {
                let speed = f64::from(velocity);
                if rail
                    .vehicles
                    .put_on_road(&mut rail.network, vehicle, track, distance, speed)
                {
                    let position = rail
                        .vehicles
                        .vehicle(vehicle)
                        .map(|vehicle| vehicle.state.frame.position)
                        .unwrap_or_default();
                    // whatever he knew of the road before is forgotten with the new driver
                    rail.with_drivers(events, |drivers, around| {
                        drivers.seat(around, vehicle, Seat::HeadCab, false)
                    });
                    let command = Contents::new("Timetable:", [speed, 0.0]);
                    rail.command_driver(events, vehicle, &command, position);
                    rail.out.push(Happening::OnRoad {
                        vehicle,
                        track,
                        distance,
                        velocity: speed,
                    });
                }
            }
            RoadEffect::Remove { vehicle, why } => {
                if rail.traffic.keeps(vehicle) {
                    rail.vehicles.wait_off_road(&mut rail.network, vehicle);
                } else {
                    rail.vehicles.remove(&mut rail.network, vehicle);
                }
                rail.out.push(Happening::OffRoad(vehicle, why));
            }
            RoadEffect::HoldBus { vehicle } => {
                if let Some(driver) = rail.drivers.get_mut(vehicle) {
                    driver.hold_at_bus_stop();
                }
            }
            RoadEffect::BusDoors { vehicle, right, open } => work_doors(rail, vehicle, right, open),
            RoadEffect::Cell { cell, closed } => {
                let value = if closed { 1.0 } else { 0.0 };
                events.write_cell(cell, None, [None, Some(value)]);
            }
        }
    }
}

/// The doors of a bus in its bay, and of all it pulls, on the side of the bay (`operate_doors`).
fn work_doors(rail: &mut Railway, bus: VehicleId, right: bool, open: bool) {
    let mut train = vec![bus];
    while let Some(next) = (train.last()).and_then(|last| rail.vehicles.next(*last, Couplings(!0))) {
        if train.contains(&next) {
            break;
        }
        train.push(next);
    }
    for id in train {
        let Some(vehicle) = rail.vehicles.vehicle(id) else {
            continue;
        };
        let side = if right == vehicle.state.along {
            Side::Right
        } else {
            Side::Left
        };
        let permit = vehicle.stock.definition.fiz.doors.permit_needed;
        let permit = permit.then_some(VehicleCommand::PermitDoors {
            side,
            on: open,
            scope: Scope::Local,
        });
        // those the passengers open, and those the driver does
        let doors =
            [Scope::Local, Scope::Consist].map(|scope| VehicleCommand::OperateDoors { side, open, scope });
        for command in permit.into_iter().chain(doors) {
            let _ = rail.vehicles.command(id, command);
        }
    }
}
