// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (log_foul_vehicles, foul_of, corners_of)
//! Checks whether rail vehicles placed at the start of a scenery stand foul of a switch, short of its fouling point.

use std::collections::HashMap;

use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use rsz_scenery::{Entry, Item, Trainset, Vehicle};
use rsz_text::{Diagnostics, Location};
use rsz_track::{Follower, Network, Run, Train};
use rsz_vehicle::flank::fouling::NOMINAL;
use rsz_vehicle::flank::zones::FlankZones;
use rsz_vehicle_def::read_fiz;

use crate::fault::{By, Fault, Kind};
use crate::work::Work;

/// Half the spacing of the axes at the fouling point \[m\]: how far from the axis of a way a vehicle's room reaches.
const FOUL_ROOM: f64 = 0.5 * NOMINAL;
/// The nudge which settles an axle's placement on a track \[m\].
const NUDGE: f64 = 0.0001;
/// A trainset placed on a track with an event for standing trains is moved here if it doesn't reach far enough \[m\].
const REACH_EVENT: f32 = 8.0;
/// Nameless switch label.
const NAMELESS: &str = "none";

/// Dimensions of a rail vehicle needed to place its axles and check its four corners.
#[derive(Clone, Copy, Debug)]
struct Dimensions {
    length: f64,
    width: f64,
    axle_distance: f64,
}

/// A rail vehicle placed on the tracks at the start of the scenery.
struct Placed<'e> {
    name: String,
    entry: &'e Entry,
    axles: [Follower; 2],
    length: f64,
    width: f64,
}

/// Reads the dimensions of a rail vehicle from its `.fiz` file. None for road vehicles or unreadable files.
fn dimensions(
    work: &Work<'_>,
    cache: &mut HashMap<(String, String), Option<Dimensions>>,
    vehicle: &Vehicle,
) -> Option<Dimensions> {
    let key = (vehicle.folder.to_lowercase(), vehicle.definition.to_lowercase());
    if let Some(found) = cache.get(&key) {
        return *found;
    }
    let folder = format!("dynamic/{}/", vehicle.folder.trim_matches(['/', '\\']));
    let file = format!("{}.fiz", vehicle.definition);
    let loaded = read_fiz(&work.finder.vfs, &folder, &file, &Diagnostics::default())
        .ok()
        .and_then(|fiz| {
            // only rail vehicles (category flag bit 0)
            if fiz.body.category.flag() & 1 == 0 {
                return None;
            }
            let length = fiz.body.length;
            if !length.is_finite() || length <= 0.0 {
                return None;
            }
            // as `footprint_of` of the original takes a vehicle without a width
            let width = Some(fiz.body.width).filter(|width| *width > 0.5).unwrap_or(3.0);
            let raw_axle = fiz.wheels.bogie_distance.max(fiz.wheels.bogie_axle_distance);
            let axle_distance = if raw_axle.is_finite() {
                raw_axle.clamp(0.2, (length - 0.2).max(0.2))
            } else {
                (0.5 * length).clamp(0.2, (length - 0.2).max(0.2))
            };
            Some(Dimensions {
                length,
                width,
                axle_distance,
            })
        });
    cache.insert(key, loaded);
    loaded
}

/// Puts the two axles of a vehicle onto the network, as `VehicleWorld::stand_on_track` does.
fn place_axles(
    network: &mut Network,
    id: VehicleId,
    track: TrackId,
    offset: f64,
    along: bool,
    dim: Dimensions,
) -> Option<[Follower; 2]> {
    if !offset.is_finite() {
        return None;
    }
    let middle = offset - 0.5 * dim.length;
    let middle = if along { middle } else { -middle };
    let half = 0.5 * dim.axle_distance;
    let mut axles = [Follower::default(), Follower::default()];
    let mut effects = Vec::new();
    let mut wish = |_: &Network, _| None;
    for (axle, place) in axles.iter_mut().zip([middle + half, middle - half]) {
        let mut run = Run {
            vehicle: id,
            train: Train::default(),
            primary: false,
            on_rails: false,
            driver: false,
            cab_occupied: false,
            intended: None,
            others: &[],
            wish: &mut wish,
        };
        if !axle.put(network, track, along, &mut run, &mut effects) {
            return None;
        }
        if !axle.advance(network, place, &mut run, &mut effects) {
            return None;
        }
        if !axle.advance(network, NUDGE, &mut run, &mut effects) {
            return None;
        }
    }
    Some(axles)
}

/// Horizontal corners of the body of a vehicle, as `corners_of` in `vehicle/dynamic/vehicletable.cpp`.
fn corners_of(axles: &[Follower; 2], length: f64, width: f64) -> [DVec3; 4] {
    let front = axles[0].placement().position;
    let rear = axles[1].placement().position;
    let centre = 0.5 * (front + rear);
    let raw = DVec3::new(front.x - rear.x, 0.0, front.z - rear.z);
    let axis = if raw.length_squared() > 1e-12 {
        raw.normalize()
    } else {
        DVec3::Z
    };
    let side = DVec3::new(axis.z, 0.0, -axis.x);
    let half_l = 0.5 * length;
    let half_w = 0.5 * width;
    [
        centre + axis * half_l + side * half_w,
        centre + axis * half_l - side * half_w,
        centre - axis * half_l + side * half_w,
        centre - axis * half_l - side * half_w,
    ]
}

/// How far a vehicle reaches into the room of the other way of each switch whose zone it stands in \[m\].
fn foul_of(placed: &Placed<'_>, zones: &FlankZones) -> Vec<(TrackId, f64)> {
    let corners = corners_of(&placed.axles, placed.length, placed.width);
    let mut result: Vec<(TrackId, f64)> = Vec::new();
    for axle in &placed.axles {
        let Some(track) = axle.track() else { continue };
        for zone in zones.of_track(track) {
            let way = zone.path.unwrap_or_else(|| axle.path());
            let other_way = 1 - (way & 1);
            let nearest = corners
                .iter()
                .map(|corner| zones.clearance(zone.switch, other_way, *corner))
                .fold(f64::MAX, f64::min);
            if nearest >= FOUL_ROOM {
                continue;
            }
            let depth = FOUL_ROOM - nearest;
            if let Some((_, existing)) = result.iter_mut().find(|(switch, _)| *switch == zone.switch) {
                *existing = existing.max(depth);
            } else {
                result.push((zone.switch, depth));
            }
        }
    }
    result
}

fn name_of(vehicle: &Vehicle) -> String {
    vehicle
        .node
        .name
        .as_deref()
        .filter(|name| !name.is_empty())
        .unwrap_or(NAMELESS)
        .to_owned()
}

fn place_trainset<'e>(
    work: &Work<'_>,
    network: &mut Network,
    entry: &'e Entry,
    trainset: &Trainset,
    cache: &mut HashMap<(String, String), Option<Dimensions>>,
    next_id: &mut u32,
    out: &mut Vec<Placed<'e>>,
) {
    let Some(track) = network.find(&trainset.track) else {
        return;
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
    for vehicle in &trainset.vehicles {
        let Some(dim) = dimensions(work, cache, vehicle) else {
            continue;
        };
        let place = if trainset.reversed {
            f64::from(offset) + vehicle.offset + dim.length
        } else {
            f64::from(offset) - vehicle.offset
        };
        let turned = vehicle.turned != trainset.reversed;
        let id = VehicleId(*next_id);
        *next_id = next_id.saturating_add(1);
        if let Some(axles) = place_axles(network, id, track, place, !turned, dim) {
            out.push(Placed {
                name: name_of(vehicle),
                entry,
                axles,
                length: dim.length,
                width: dim.width,
            });
            offset = if trainset.reversed {
                (f64::from(offset) + dim.length) as f32
            } else {
                (f64::from(offset) - dim.length) as f32
            };
        }
    }
}

fn place_alone<'e>(
    work: &Work<'_>,
    network: &mut Network,
    entry: &'e Entry,
    vehicle: &Vehicle,
    cache: &mut HashMap<(String, String), Option<Dimensions>>,
    next_id: &mut u32,
    out: &mut Vec<Placed<'e>>,
) {
    let Some(own) = &vehicle.own_track else { return };
    let Some(track) = network.find(&own.track) else {
        return;
    };
    let Some(dim) = dimensions(work, cache, vehicle) else {
        return;
    };
    let has_event = network
        .track(track)
        .is_some_and(|track| !track.events.driven[0].is_empty());
    let start = if has_event && own.velocity.abs() <= 1.0 {
        REACH_EVENT
    } else {
        0.0
    };
    let id = VehicleId(*next_id);
    *next_id = next_id.saturating_add(1);
    if let Some(axles) = place_axles(
        network,
        id,
        track,
        f64::from(start) - vehicle.offset,
        !vehicle.turned,
        dim,
    ) {
        out.push(Placed {
            name: name_of(vehicle),
            entry,
            axles,
            length: dim.length,
            width: dim.width,
        });
    }
}

/// Checks all rail vehicles placed in the scenery for standing foul of a switch at the start.
pub(crate) fn check_foul_vehicles(work: &Work<'_>, network: &mut Network, trains: &[Entry], user: &str) {
    if trains.is_empty() {
        return;
    }
    let zones = FlankZones::new(network);
    if zones.is_empty() {
        return;
    }
    let mut cache = HashMap::new();
    let mut placed = Vec::new();
    let mut next_id = 0_u32;
    for entry in trains {
        if work.watch.cancel.is_cancelled() {
            return;
        }
        match &entry.item {
            Item::Trainset(trainset) => {
                place_trainset(
                    work,
                    network,
                    entry,
                    trainset,
                    &mut cache,
                    &mut next_id,
                    &mut placed,
                );
            }
            Item::Vehicle(vehicle) => {
                place_alone(
                    work,
                    network,
                    entry,
                    vehicle,
                    &mut cache,
                    &mut next_id,
                    &mut placed,
                );
            }
            _ => {}
        }
    }
    for vehicle in &placed {
        if work.watch.cancel.is_cancelled() {
            return;
        }
        for (switch, depth) in foul_of(vehicle, &zones) {
            let switch_name = network
                .track(switch)
                .and_then(|track| track.name.as_deref())
                .unwrap_or(NAMELESS);
            let detail = format!("{depth:.2} m into the other way of switch \"{switch_name}\"");
            let fault = Fault::new(
                Kind::VehicleFoul,
                Location::new(vehicle.entry.at.file.clone(), vehicle.entry.at.line),
                vehicle.name.clone(),
            )
            .detail(detail)
            .by(By {
                name: user,
                from: Some(&vehicle.entry.from),
            });
            work.faults.add(fault);
        }
    }
}
