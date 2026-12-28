// SPDX-License-Identifier: MPL-2.0
//! All trains of the scenery for a list, and the events its author put on keys.

use std::collections::BTreeSet;

use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_events::Program;
use rsz_sim::Simulation;

/// Of an event on a key so many of the events it sets off are named.
const NAMED: usize = 3;

/// Who drives a train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrivenBy {
    /// Nobody: it stands there.
    #[default]
    Nobody,
    /// The computer.
    Computer,
    /// A person, who isn't the player.
    Person,
    /// The player.
    Me,
}

/// A train of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainFact {
    /// The vehicle with the driver, or the first one with a cab, or the first one.
    pub vehicle: VehicleId,
    /// The cab to sit down in there; nothing in a vehicle without one.
    pub cab: Option<u8>,
    /// The number of the train by its timetable. Empty for one without.
    pub train: String,
    /// The name of the vehicle.
    pub name: String,
    /// Where it goes. Empty when nobody knows.
    pub to: String,
    /// The next station. Empty when nobody knows.
    pub next: String,
    /// Who drives.
    pub driver: DrivenBy,
    /// km/h.
    pub speed: f64,
    /// How many vehicles.
    pub vehicles: usize,
    /// Metres.
    pub length: f64,
    /// Where the vehicle is.
    pub position: DVec3,
}

/// An event on a key.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyEvent {
    /// The digit.
    pub key: u8,
    /// The names of what it does.
    pub does: Vec<String>,
    /// There is more than that.
    pub more: bool,
}

/// The lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrainFacts {
    /// The trains, those with a timetable first.
    pub trains: Vec<TrainFact>,
    /// The events.
    pub events: Vec<KeyEvent>,
}

/// The events `keyctrl00` to `keyctrl09`, with the names of what they set off.
fn key_events(program: &Program) -> Vec<KeyEvent> {
    let of_key = |key: u8| {
        let mut event = program.event(&format!("keyctrl{key:02}"))?;
        let mut does = Vec::new();
        loop {
            let children = program.children(event);
            does.extend(
                children.filter_map(|child| Some(program.event_name(child.event)?.replace('_', " "))),
            );
            let Some(next) = program.next_of_name(event) else {
                break;
            };
            event = next;
        }
        does.dedup();
        let more = does.len() > NAMED;
        does.truncate(NAMED);
        Some(KeyEvent { key, does, more })
    };
    (0..10).filter_map(of_key).collect()
}

/// The lists as they are now.
pub fn trains(simulation: &Simulation, me: PlayerId) -> TrainFacts {
    let world = simulation.vehicles();
    let fleet = world.fleet();
    let own = simulation.desks().of_player(me);
    let mut seen: BTreeSet<VehicleId> = BTreeSet::new();
    let mut trains = Vec::new();
    for vehicle in simulation.view().vehicles() {
        if !vehicle.vehicle().is_rail() || seen.contains(&vehicle.id()) {
            continue;
        }
        let train = super::train_of(simulation, vehicle.id());
        seen.extend(&train);
        let has_cab = |id: &VehicleId| {
            fleet
                .vehicle(*id)
                .is_some_and(|body| body.definition().is_drivable())
        };
        let leader = own
            .filter(|own| train.contains(own))
            .or_else(|| world.driver_in_charge(vehicle.id()))
            .or_else(|| train.iter().copied().find(|id| simulation.driver(*id).is_some()));
        let shown = leader
            .or_else(|| train.iter().copied().find(has_cab))
            .unwrap_or(vehicle.id());
        let Some(seen) = simulation.view().vehicle(shown) else {
            continue;
        };
        let driver = leader.and_then(|leader| simulation.driver(leader));
        let run = driver.map(|driver| &driver.service.run);
        let run = run.filter(|run| run.count() > 0);
        let occupied = fleet.vehicle(shown).map_or(0, |body| body.state.cab.occupied);
        let length = train
            .iter()
            .filter_map(|id| Some(fleet.vehicle(*id)?.definition().length()));
        trains.push(TrainFact {
            vehicle: shown,
            cab: has_cab(&shown).then_some(if occupied < 0 { 2 } else { 1 }),
            train: run.map_or_else(String::new, |run| run.name().to_owned()),
            name: seen.name().to_uppercase(),
            to: run.map_or_else(String::new, |run| {
                rsz_scenery::timetable::station_caption(&run.timetable.to.written)
            }),
            next: run
                .filter(|run| run.index <= run.count())
                .map_or_else(String::new, |run| run.caption(run.next_stop())),
            driver: match driver {
                _ if own.is_some_and(|own| train.contains(&own)) => DrivenBy::Me,
                Some(driver) if driver.person => DrivenBy::Person,
                Some(_) => DrivenBy::Computer,
                None => DrivenBy::Nobody,
            },
            speed: (seen.velocity().abs() * 3.6).round(),
            vehicles: train.len(),
            length: length.sum::<f64>().round(),
            position: seen.pose.position,
        });
    }
    trains.sort_by(|a, b| {
        let key = |train: &TrainFact| {
            (
                train.driver != DrivenBy::Me,
                train.train.is_empty(),
                train.driver == DrivenBy::Nobody,
            )
        };
        key(a)
            .cmp(&key(b))
            .then_with(|| (&a.train, &a.name).cmp(&(&b.train, &b.name)))
    });
    TrainFacts {
        trains,
        events: key_events(&simulation.content().program),
    }
}
