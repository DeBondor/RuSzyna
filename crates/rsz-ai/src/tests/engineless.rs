// SPDX-License-Identifier: MPL-2.0
//! The brakes of a train whose engine doesn't run: the line breaker open, the wire dead, the engine stalled.

use rsz_core::VehicleId;
use rsz_vehicle_def::fiz::{BrakeSystem, Category, HandleKind, LocalBrakeKind};

use super::powerless::motor;
use super::surroundings::own;
use crate::orders::Orders;
use crate::testing::{Yard, onward, signal, track};

/// An electric engine at 50 km/h under a dead wire, 150 m before a signal at stop.
fn rolling(person: bool) -> (Yard, VehicleId) {
    let text = track("line", 0.0, 650.0, "event2 s_read")
        + &signal("s", 650.0, "SetVelocity 0 0")
        + &onward("on", 650.0, "");
    let mut yard = Yard::new(&text);
    let id = yard.put("engine", "line", 500.0, |fiz| {
        motor(fiz);
        fiz.brakes.system = BrakeSystem::Pneumatic;
        fiz.brakes.handle = HandleKind::FV4a;
        fiz.brakes.handle_positions = 6;
        fiz.brakes.local = LocalBrakeKind::Pneumatic;
    });
    yard.man(id, person);
    at(&mut yard, id, 50.0);
    own(&mut yard, id).air.supply.main_reservoir_pressure = 8.0;
    yard.with(id, |driver, scene| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        driver.flags.stop_here = false;
        driver.power.engine_active = false;
        driver.take_controls(scene);
    });
    (yard, id)
}

fn at(yard: &mut Yard, id: VehicleId, speed: f64) {
    let body = &mut own(yard, id).body;
    (body.velocity, body.speed) = (speed / 3.6, speed);
}

/// Whether he puts a brake on within some seconds: that of the locomotive, which goes alone.
fn brakes(yard: &mut Yard, id: VehicleId) -> bool {
    for _ in 0..40 {
        yard.with(id, |driver, scene| driver.update(scene, 0.5));
        assert!(!yard.driver(id).power.engine_active, "no voltage");
        at(yard, id, 50.0);
        let handle = yard.driver(id).braking.handle;
        if handle > 0.0 || own(yard, id).air.brakes.levers.independent > 0.0 {
            return true;
        }
    }
    false
}

#[test]
fn he_stops_before_a_signal_with_the_line_breaker_open() {
    let (mut yard, id) = rolling(false);
    assert!(brakes(&mut yard, id));
    // a train which is only prepared is left alone, and so is a person
    let (mut yard, id) = rolling(false);
    yard.with(id, |driver, _| {
        driver.assignment.list.set_current(Orders::PREPARE_ENGINE)
    });
    assert!(!brakes(&mut yard, id));
    let (mut yard, id) = rolling(true);
    assert!(!brakes(&mut yard, id));
}

#[test]
fn he_works_the_brakes_only_of_a_train_on_its_way() {
    let (mut yard, id) = rolling(false);
    let works = |yard: &mut Yard| yard.with(id, |driver, scene| driver.brakes_without_engine(scene));
    assert!(works(&mut yard));
    at(&mut yard, id, 0.0);
    assert!(!works(&mut yard), "it stands on them");
    at(&mut yard, id, 20.0);
    own(&mut yard, id).body.wheels.slipping = true;
    assert!(!works(&mut yard));
    own(&mut yard, id).body.wheels.slipping = false;
    yard.with(id, |driver, _| driver.assignment.list.set_current(Orders::WAIT));
    assert!(!works(&mut yard));
}

#[test]
fn a_bus_with_its_engine_stopped_is_braked_whatever_its_orders() {
    let mut yard = Yard::new(&crate::testing::road("street", 0.0, 500.0, ""));
    let bus = yard.put("bus", "street", 100.0, |fiz| fiz.body.category = Category::Road);
    yard.man(bus, false);
    yard.with(bus, |driver, _| driver.assignment.list.set_current(Orders::WAIT));
    at(&mut yard, bus, 30.0);
    assert!(yard.with(bus, |driver, scene| driver.brakes_without_engine(scene)));
}

#[test]
fn the_last_of_the_air_isnt_spent_on_a_release() {
    let (mut yard, id) = rolling(false);
    let keeps = |yard: &mut Yard| yard.with(id, |driver, scene| driver.keeps_brake(scene));
    assert!(!keeps(&mut yard));
    own(&mut yard, id).air.supply.main_reservoir_pressure = 5.9;
    assert!(keeps(&mut yard));
    // a compressor gives it back
    yard.with(id, |driver, _| driver.power.engine_active = true);
    assert!(!keeps(&mut yard));
}
