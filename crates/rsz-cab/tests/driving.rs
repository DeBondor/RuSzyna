// SPDX-License-Identifier: MPL-2.0
//! Real vehicles brought from cold to moving by somebody who only does what the assistant says.

mod support;

use std::path::PathBuf;
use std::sync::Arc;

use rsz_physics::VehicleDefinition;
use rsz_vehicle_def::fiz::Couplings;
use support::{Disk, Models, Trip, from_cold_to_moving, installation, kit, vehicle};

/// The unit: the driving trailer, the motor car and the other trailer.
const UNIT: [&str; 3] = [
    "pkp/en57_v1/6baiii_led",
    "pkp/en57_v1/6bsiii",
    "pkp/en57_v1/6bbiii_led",
];

fn trip(folder: PathBuf, train: &[&str]) -> Trip {
    let disk = Disk(folder);
    let cars: Vec<_> = train
        .iter()
        .map(|path| vehicle(&disk, path).expect("the vehicle can be read"))
        .collect();
    let cabs = kit(&disk, &cars[0], &mut Models::new());
    let definitions: Vec<_> = cars
        .into_iter()
        .map(|car| VehicleDefinition::new(car.type_name, car.fiz).expect("a vehicle comes of it"))
        .collect();
    Trip::new(&definitions, Arc::clone(&cabs), Couplings(255), 3300.0)
}

fn drive(train: &[&str]) {
    let Some(folder) = installation() else { return };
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
