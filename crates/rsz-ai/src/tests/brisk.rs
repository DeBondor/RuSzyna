// SPDX-License-Identifier: MPL-2.0
//! The traction of a road vehicle the computer drives is held to what a driver in traffic would ask of it.

use rsz_core::VehicleId;
use rsz_vehicle_def::fiz::Category;

use crate::testing::{Yard, road};

fn cap(yard: &Yard, id: VehicleId) -> f64 {
    let vehicle = yard.vehicles.fleet().vehicle(id).expect("there");
    vehicle.state.security.acceleration_cap
}

fn manned(category: Category, person: bool) -> (Yard, VehicleId) {
    let mut yard = Yard::new(&road("street", 0.0, 500.0, ""));
    let id = yard.put("bus", "street", 100.0, |fiz| fiz.body.category = category);
    yard.man(id, person);
    yard.with(id, |driver, scene| driver.update(scene, 0.01));
    (yard, id)
}

#[test]
fn the_computer_drives_a_car_briskly_and_no_harder() {
    let (mut yard, bus) = manned(Category::Road, false);
    assert_eq!(cap(&yard, bus), 3.0);
    // a person takes the wheel, and gives it back
    yard.with(bus, |driver, scene| driver.take_control(scene, false, true));
    assert_eq!(cap(&yard, bus), 0.0);
    yard.with(bus, |driver, scene| driver.update(scene, 0.01));
    assert_eq!(cap(&yard, bus), 0.0);
    yard.with(bus, |driver, scene| {
        driver.take_control(scene, true, true);
        driver.update(scene, 0.01);
    });
    assert_eq!(cap(&yard, bus), 3.0);
}

#[test]
fn a_person_and_a_train_have_all_their_force() {
    for (category, person) in [(Category::Road, true), (Category::Train, false)] {
        let (yard, id) = manned(category, person);
        assert_eq!(cap(&yard, id), 0.0, "{category:?} {person}");
    }
}
