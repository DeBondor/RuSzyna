// SPDX-License-Identifier: MPL-2.0
//! Real vehicles brought from cold to moving by somebody who only does what the assistant says.

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use rayon::prelude::*;
use rsz_physics::VehicleDefinition;
use rsz_vehicle_def::fiz::{Category, Couplings};
use support::{Disk, Models, Trip, definitions, from_cold_to_moving, installation, kit, vehicle};

/// The unit: the driving trailer, the motor car and the other trailer.
const UNIT: [&str; 3] = [
    "pkp/en57_v1/6baiii_led",
    "pkp/en57_v1/6bsiii",
    "pkp/en57_v1/6bbiii_led",
];

fn trip(folder: PathBuf, train: &[&str]) -> Trip {
    let disk = Disk(folder);
    let mut cars: Vec<_> = train
        .iter()
        .map(|path| vehicle(&disk, path).expect("the vehicle can be read"))
        .collect();
    for car in &mut cars {
        // our own vehicles don't say yet how big their distributor is, and then it moves no air
        if car.folder.contains("testowo") && car.fiz.brakes.distributor_size == 0 {
            car.fiz.brakes.distributor_size = 16;
        }
    }
    let cabs = kit(&disk, &cars[0], &mut Models::new());
    let definitions: Vec<_> = cars
        .into_iter()
        .map(|car| VehicleDefinition::new(car.type_name, car.fiz).expect("a vehicle comes of it"))
        .collect();
    Trip::new(&definitions, Arc::clone(&cabs), Couplings(255), 3300.0)
}

fn drive(train: &[&str]) {
    if let Some(folder) = installation() {
        drive_from(folder, train);
    }
}

fn drive_from(folder: PathBuf, train: &[&str]) {
    let mut trip = trip(folder, train);
    match from_cold_to_moving(&mut trip) {
        Ok((ready, moving)) => {
            println!(
                "{}: ready after {ready:.0} s, moving after {moving:.0} s\n{}",
                train[0],
                trip.story()
            );
        }
        Err(story) => panic!("{}: {story}", train[0]),
    }
}

/// The locomotive of our own content, whose cab has the submodels its models have.
#[test]
fn our_own_locomotive_goes_from_cold_to_moving() {
    let content = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content/testowo");
    drive_from(PathBuf::from(content), &["testowo/tek4"]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn eu07_goes_from_cold_to_moving() {
    drive(&["pkp/303e_v1/303e"]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn en57_goes_from_cold_to_moving() {
    drive(&UNIT);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn sm42_goes_from_cold_to_moving() {
    drive(&["pkp/sm42_v1/6da"]);
}

/// Not a promise, but a measure: one vehicle with motors of every folder of the installation, alone under the wire. What the
/// assistant can't bring to moving is told with its last advice.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn how_many_kinds_the_assistant_gets_moving() {
    let Some(folder) = installation() else { return };
    let disk = Disk(folder.clone());
    let mut kinds: Vec<_> = definitions(&folder.join("dynamic")).into_values().collect();
    kinds.retain(|paths| !paths.is_empty());
    let outcomes: Vec<_> = kinds
        .par_iter()
        .filter_map(|paths| {
            let (path, car) = paths.iter().find_map(|path| {
                let car = vehicle(&disk, path).ok()?;
                let is_train = car.fiz.body.category == Category::Train;
                (is_train && car.fiz.body.power > 1.0 && car.mmd.cabs.front.is_some()).then_some((path, car))
            })?;
            let cabs = kit(&disk, &car, &mut Models::new());
            let engine = car.fiz.engine.kind;
            let definition = VehicleDefinition::new(car.type_name, car.fiz).ok()?;
            let mut trip = Trip::new(&[definition], cabs, Couplings(255), 3300.0);
            let is_moving = from_cold_to_moving(&mut trip).is_ok();
            let last = trip.log.last().map(|(time, line)| format!("{time:.0} s: {line}"));
            let brakes = trip.brakes();
            Some((
                path.clone(),
                engine,
                is_moving,
                last.unwrap_or_default() + "\n" + &brakes,
            ))
        })
        .collect();
    let moving = outcomes.iter().filter(|(_, _, is_moving, _)| *is_moving).count();
    println!("SUMMARY {moving} of {} kinds get moving", outcomes.len());
    for (path, engine, _, last) in outcomes.iter().filter(|(_, _, is_moving, _)| !is_moving) {
        println!("SUMMARY   {path} ({engine:?}) {last}");
    }
    assert!(moving > 0);
}
