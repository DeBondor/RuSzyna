// SPDX-License-Identifier: MPL-2.0
//! Coupling, uncoupling, and pushing without either.

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;

use crate::hints::Hint;
use crate::orders::Orders;
use crate::testing::{Yard, track};

fn state(yard: &Yard, id: VehicleId) -> &rsz_physics::VehicleState {
    &yard.vehicles.fleet().vehicle(id).expect("there").state
}

/// The driver turned the reverser, which the second half of the crate does for him.
fn turn(yard: &mut Yard, id: VehicleId, direction: i32) {
    let own = &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state;
    (own.controllers.direction, own.controllers.direction_absolute) = (direction, direction);
    yard.with(id, |driver, scene| driver.direction_change(scene));
}

fn acts(yard: &mut Yard, id: VehicleId) {
    yard.with(id, |driver, scene| driver.handle_orders(scene));
}

/// An engine, and a wagon 16 m ahead of it.
fn engine_and_wagon(person: bool) -> (Yard, VehicleId, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let engine = yard.train("t", "line", 200.0, 1, person);
    let wagon = yard.put("w", "line", 230.0, |_| {});
    yard.say(engine, "Shunt", [-1.0, 3.0]);
    (yard, engine, wagon)
}

#[test]
fn he_couples_with_what_stands_ahead() {
    let (mut yard, engine, wagon) = engine_and_wagon(false);
    acts(&mut yard, engine);
    assert!(!yard.driver(engine).flags.connect, "he hasn't seen it yet");
    yard.look(engine);
    let obstacle = yard.driver(engine).obstacle;
    assert_eq!(obstacle.vehicle, Some(wagon));
    assert!((obstacle.distance - 16.0).abs() < 0.2, "{obstacle:?}");
    acts(&mut yard, engine);
    assert!(yard.driver(engine).flags.connect);
    // too far for the couplers
    acts(&mut yard, engine);
    assert_eq!(state(&yard, engine).couplers[End::Front].couplings, Couplings(0));
    yard.go(engine, 15.0);
    yard.creep(engine, 1.05);
    acts(&mut yard, engine);
    assert_eq!(state(&yard, engine).couplers[End::Front].couplings, Couplings(3));
    let driver = yard.driver(engine);
    assert_eq!(driver.assignment.list.current(), Orders::SHUNT);
    assert!(!driver.flags.connect);
    assert_eq!((driver.train.vehicles, driver.train.length), (2, 28.0));
    assert_eq!(driver.train.ends[End::Front], wagon);
}

#[test]
fn a_person_couples_by_himself_unless_his_assistant_does() {
    let (mut yard, engine, wagon) = engine_and_wagon(true);
    yard.settings.trainman = false;
    yard.look(engine);
    acts(&mut yard, engine);
    yard.go(engine, 15.0);
    yard.creep(engine, 1.05);
    acts(&mut yard, engine);
    assert_eq!(state(&yard, engine).couplers[End::Front].couplings, Couplings(0));
    assert_eq!(yard.driver(engine).assignment.list.current(), Orders::CONNECT);
    // he does, and the order is done
    yard.vehicles
        .fleet_mut()
        .join_line(&[wagon, engine], Couplings(3));
    acts(&mut yard, engine);
    assert_eq!(yard.driver(engine).assignment.list.current(), Orders::SHUNT);

    let (mut yard, engine, _) = engine_and_wagon(true);
    yard.look(engine);
    acts(&mut yard, engine);
    yard.go(engine, 15.0);
    yard.creep(engine, 1.05);
    acts(&mut yard, engine);
    assert_eq!(state(&yard, engine).couplers[End::Front].couplings, Couplings(3));
}

#[test]
fn couplers_which_dont_fit_need_an_adapter() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let engine = yard.train("t", "line", 200.0, 1, true);
    yard.settings.trainman = false;
    yard.put("w", "line", 214.0, |fiz| {
        for coupler in &mut fiz.couplers.0 {
            coupler.kind = rsz_vehicle_def::fiz::CouplerKind::Automatic;
        }
    });
    yard.say(engine, "Shunt", [-1.0, 3.0]);
    yard.step();
    yard.look(engine);
    acts(&mut yard, engine);
    acts(&mut yard, engine);
    assert!(yard.driver(engine).hints.has(Hint::AdapterAttach));
}

#[test]
fn he_brakes_the_train_presses_the_buffers_and_uncouples() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let engine = yard.train("t", "line", 200.0, 3, false);
    yard.say(engine, "Shunt", [0.0, 0.0]);
    acts(&mut yard, engine);
    assert_eq!(yard.driver(engine).braking.handle, 3.0, "the train brake");
    assert!(!yard.driver(engine).flags.press);
    // with the train braked he turns round
    yard.with(engine, |driver, _| driver.train.braked = true);
    acts(&mut yard, engine);
    let driver = yard.driver(engine);
    assert!(driver.flags.press);
    assert_eq!(
        (
            driver.assignment.wanted_direction,
            driver.assignment.direction_before
        ),
        (-1, Some(1))
    );
    turn(&mut yard, engine, -1);
    assert_eq!(yard.driver(engine).assignment.direction, -1);
    acts(&mut yard, engine);
    assert_eq!(state(&yard, engine).couplers[End::Rear].couplings, Couplings(0));
    let driver = yard.driver(engine);
    assert_eq!(
        (driver.train.vehicles, driver.assignment.keep_vehicles),
        (1, None)
    );
    // and back, and only then it is done
    assert_eq!(driver.assignment.wanted_direction, 1);
    assert_eq!(driver.assignment.list.current(), Orders::DISCONNECT);
    turn(&mut yard, engine, 1);
    acts(&mut yard, engine);
    let driver = yard.driver(engine);
    assert_eq!(driver.assignment.list.current(), Orders::SHUNT);
    assert!(!driver.flags.press);
}

#[test]
fn he_takes_as_many_vehicles_as_he_is_told() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let engine = yard.train("t", "line", 200.0, 4, false);
    yard.say(engine, "Shunt", [2.0, 0.0]);
    yard.with(engine, |driver, _| driver.train.braked = true);
    acts(&mut yard, engine);
    turn(&mut yard, engine, -1);
    acts(&mut yard, engine);
    assert_eq!(yard.driver(engine).train.vehicles, 3);
}

#[test]
fn it_doesnt_matter_how_a_person_uncoupled() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let engine = yard.train("t", "line", 200.0, 3, true);
    yard.settings.trainman = false;
    yard.say(engine, "Shunt", [1.0, 0.0]);
    acts(&mut yard, engine);
    assert_eq!(yard.driver(engine).assignment.keep_vehicles, Some(1));
    let second = yard.vehicles.find("t1").expect("there");
    yard.vehicles.detach(second, End::Rear);
    acts(&mut yard, engine);
    assert_eq!(yard.driver(engine).assignment.keep_vehicles, None);
}

#[test]
fn he_lets_the_brakes_go_of_what_he_pushes() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let engine = yard.train("t", "line", 200.0, 1, false);
    let wagon = yard.put("w", "line", 214.5, |_| {});
    yard.say(engine, "Loose_shunt", [-1.0, 0.0]);
    let own = &mut yard.vehicles.fleet_mut().vehicle_mut(wagon).expect("there").state;
    own.air.brakes.cylinder_pressure = 1.5;
    yard.look(engine);
    let releaser = |yard: &Yard| state(yard, wagon).air.brakes.distributor.base().releaser();
    yard.with(engine, |driver, _| driver.speeds.acceleration = 0.0);
    acts(&mut yard, engine);
    assert!(!releaser(&yard));
    yard.with(engine, |driver, _| driver.speeds.acceleration = 0.5);
    acts(&mut yard, engine);
    assert!(releaser(&yard));
}
