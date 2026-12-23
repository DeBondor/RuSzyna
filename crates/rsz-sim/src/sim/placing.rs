// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp (insert_trainsets, deserialize_endtrainset), simulation/simulation.cpp (consistteleport, resetconsist)
//! Trains put on the tracks: those of the scenery at the start, others while the simulation runs, and those moved elsewhere.

use rsz_core::{End, TrackId, VehicleId};
use rsz_events::Events;
use rsz_scenery::{Item, Options, Scenery};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_vehicle::world::placing::{Order, PlacedTrain, Seat};
use rsz_vehicle_def::fiz::Couplings;

use super::railway::Railway;
use crate::action::Refusal;
use crate::happening::Happening;
use crate::load::Content;
use crate::load::kind::KindKey;

/// A text with trainsets is at most so long.
pub const MOST_TEXT: usize = 256 * 1024;
/// The most vehicles put down by one text.
const MOST_VEHICLES: usize = 500;

/// Puts a trainset or a vehicle by itself on its track.
fn put(content: &Content, rail: &mut Railway, item: &Item, faults: &Diagnostics) -> PlacedTrain {
    let mut find = |vehicle: &rsz_scenery::Vehicle| {
        let kind = content.depot.kind(&KindKey::of(vehicle), faults)?;
        Some(kind.stock.clone())
    };
    match item {
        Item::Trainset(trainset) => {
            rail.vehicles
                .place_trainset(&mut rail.network, trainset, &mut find, &mut |_| None)
        }
        Item::Vehicle(vehicle) => {
            let mut placed = PlacedTrain::default();
            let Some(stock) = find(vehicle) else {
                return placed;
            };
            match rail.vehicles.place_alone(&mut rail.network, vehicle, stock, None) {
                Ok((id, order)) => (placed.vehicles, placed.order) = (vec![id], order),
                Err(error) => placed.errors.push(error),
            }
            placed
        }
        _ => PlacedTrain::default(),
    }
}

/// Puts trains on the tracks, seats their crews and gives them their first orders.
pub(crate) fn put_all<'i>(
    content: &Content,
    rail: &mut Railway,
    events: &mut Events,
    items: impl IntoIterator<Item = &'i Item>,
    faults: &Diagnostics,
) -> Vec<VehicleId> {
    let mut all = Vec::new();
    let mut orders: Vec<Order> = Vec::new();
    for item in items {
        let placed = put(content, rail, item, faults);
        for error in &placed.errors {
            tracing::warn!("{error}");
        }
        for id in &placed.vehicles {
            let vehicle = rail.vehicles.vehicle(*id);
            let crew = vehicle.and_then(|vehicle| vehicle.state.crew.as_ref());
            let Some(crew) = crew else { continue };
            // where he sits was told to the vehicle already
            let seat = if crew.primary { Seat::HeadCab } else { Seat::Rider };
            rail.with_drivers(events, |drivers, around| drivers.seat(around, *id, seat, false));
        }
        orders.extend(placed.order);
        all.extend(placed.vehicles);
    }
    for order in &orders {
        rail.with_drivers(events, |drivers, around| drivers.begin(around, order));
    }
    all
}

/// Puts the trainsets of a text on the tracks, written as in a scenery.
pub(crate) fn put_text(
    content: &Content,
    rail: &mut Railway,
    events: &mut Events,
    text: &str,
) -> Result<Vec<VehicleId>, Refusal> {
    if text.len() > MOST_TEXT {
        return Err(Refusal::Impossible);
    }
    let mut files = MemoryFiles::default();
    files.insert("scenery/session.scn", text);
    let faults = Diagnostics::default();
    let options = Options {
        geometry: false,
        overhead_line: false,
        parallel: false,
        ..Options::default()
    };
    let read = Scenery::read(&files, "session.scn", &options, &faults).map_err(|_| Refusal::Impossible)?;
    let mut count = 0;
    let trains: Vec<Item> = read
        .entries
        .into_iter()
        .map(|entry| entry.item)
        .filter(|item| {
            count += match item {
                Item::Trainset(trainset) => trainset.vehicles.len(),
                Item::Vehicle(_) => 1,
                _ => return false,
            };
            count <= MOST_VEHICLES
        })
        .collect();
    let placed = put_all(content, rail, events, &trains, &faults);
    for fault in faults.take() {
        tracing::warn!("a train put on the tracks: {}", fault.message);
    }
    for id in &placed {
        rail.out.push(Happening::Added(*id));
    }
    if placed.is_empty() {
        Err(Refusal::NoSuchThing)
    } else {
        Ok(placed)
    }
}

/// The vehicles of a train from its front to its rear, each with whether it looks the same way as the first one asked about.
pub(crate) fn train_of(rail: &Railway, id: VehicleId) -> Vec<(VehicleId, bool)> {
    rail.vehicles.train(id, End::Front, Couplings::COUPLER)
}

/// Puts a whole train on another track, the front of its first vehicle so far from its start.
pub(crate) fn move_train(
    rail: &mut Railway,
    id: VehicleId,
    track: TrackId,
    offset: f64,
) -> Result<(), Refusal> {
    let is_sound = offset.is_finite() && offset.abs() < 1e6;
    if rail.network.track(track).is_none() || !is_sound {
        return Err(Refusal::NoSuchThing);
    }
    let train = train_of(rail, id);
    if train.is_empty() {
        return Err(Refusal::NoSuchThing);
    }
    let mut end = offset;
    for (id, same_way) in train {
        let length = rail
            .vehicles
            .vehicle(id)
            .map_or(0.0, |vehicle| vehicle.stock.definition.length());
        rail.vehicles
            .move_to(&mut rail.network, id, track, end, !same_way);
        end -= length;
    }
    Ok(())
}

/// Takes a whole train away.
pub(crate) fn remove_train(rail: &mut Railway, id: VehicleId) -> Result<(), Refusal> {
    let train = train_of(rail, id);
    if train.is_empty() {
        return Err(Refusal::NoSuchThing);
    }
    for (id, _) in train {
        // it is told with the next report
        rail.vehicles.remove(&mut rail.network, id);
    }
    Ok(())
}
