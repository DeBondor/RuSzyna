// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_elf_controller.cpp
//! The controller of the Elf, and the position of the emergency brake under the others which `EIMCtrlMainEmergency` adds, on
//! the units of the installation.

use rsz_brakes::HandlePosition;
use rsz_physics::VehicleCommand as C;
use rsz_physics::cab::driving::is_cab_master;
use rsz_physics::controllers::positions;

use crate::common::{move_to, start_up, state, train_of};
use crate::driven::Driven;
use crate::train::{assert_near, changed};

/// The definitions of a unit.
#[derive(Clone, Copy, PartialEq)]
enum Data {
    /// Without the position of the emergency brake.
    Plain,
    /// With it, in files written for it.
    Emergency,
    /// With its key alone, in files as they were.
    KeyAlone,
}
use Data::{Emergency, KeyAlone, Plain};

const CARS: [&str; 3] = ["pkp/elf_v1/21we-a", "pkp/elf_v1/21we-b", "pkp/elf_v1/21we-c"];
const KEY: (&str, &str, &str) = ("Cntrl.", "EIMCtrlMainEmergency", "Yes");

fn keys(car: &str, data: Data) -> Vec<(&'static str, &'static str, &'static str)> {
    let mut keys = Vec::new();
    if data != Plain {
        keys.push(KEY);
    }
    if data == Emergency {
        keys.push(("Cntrl.", "MCPN", "5"));
        if car != CARS[1] {
            // the cars with a cab: at neutral, one up with the key
            keys.push(("Cntrl.", "DirChangeMaxPos", "4"));
        }
    }
    keys
}

/// Units coupled with each other, ready to run, standing with their brakes released and the driver in the first cab.
fn elf(units: &[Data]) -> Option<Driven> {
    let mut cars = Vec::new();
    for &data in units {
        for car in CARS {
            cars.push(changed(car, &keys(car, data))?);
        }
    }
    let mut elf = train_of(cars);
    start_up(&mut elf);
    // the start leaves the controller at 0, where the driver doesn't leave it
    elf.forward();
    while state(&elf).controllers.main < neutral(&elf, 0) && elf.cab(C::IncMainCtrl { speed: 1 }) {}
    elf.release_brakes();
    recharge(&mut elf);
    assert!(elf.train.pipe(0) > 4.5, "{} bar", elf.train.pipe(0));
    Some(elf)
}

/// The pipe charged again: the Elf locks an emptied one off the handle until its button is held.
fn recharge(elf: &mut Driven) {
    elf.train.handle_to(0, HandlePosition::Running);
    elf.cab(C::UniversalBrakeButton { button: 0, on: true });
    elf.drive(30);
    elf.cab(C::UniversalBrakeButton { button: 0, on: false });
    elf.drive(30);
}

fn neutral(elf: &Driven, car: usize) -> i32 {
    positions::no_power(elf.train.vehicle(car).definition())
}

fn position(elf: &Driven, car: usize) -> i32 {
    elf.train.state(car).controllers.main
}

fn is_emergency(elf: &Driven, car: usize) -> bool {
    let vehicle = elf.train.vehicle(car);
    positions::is_emergency(vehicle.definition(), &vehicle.state)
}

/// The controller of a car straight to a position, which the others don't get to know.
fn set(elf: &mut Driven, car: usize, position: i32) {
    elf.train.command(car, C::SetMainCtrlPos { position });
    assert_eq!(self::position(elf, car), position);
}

fn demand(elf: &Driven) -> f64 {
    state(elf).controllers.integrated.demand
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_key_the_positions_are_as_they_were() {
    let Some(mut elf) = elf(&[Plain]) else { return };
    let definition = elf.train.vehicle(0).definition();
    assert_eq!(positions::emergency_positions(definition), 0);
    assert_eq!(definition.fiz.control.main_positions, 4);
    assert_eq!((neutral(&elf, 0), position(&elf, 0)), (3, 3));
    // the lowest one brakes fully, and leaves the pipe alone
    set(&mut elf, 0, 0);
    assert!(!is_emergency(&elf, 0));
    elf.drive(10);
    assert_near(demand(&elf), -1.0, 1e-5);
    assert!(elf.train.pipe(0) > 4.5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_key_shifts_the_positions_up() {
    let Some(mut elf) = elf(&[Emergency]) else { return };
    let definition = elf.train.vehicle(0).definition();
    assert_eq!(positions::emergency_positions(definition), 1);
    assert_eq!(definition.fiz.control.main_positions, 5);
    assert_eq!((neutral(&elf, 0), position(&elf, 0)), (4, 4));
    assert!(!is_emergency(&elf, 0));
    elf.drive(5);
    assert_near(demand(&elf), 0.0, 1e-5);

    // the one which brakes by and by, formerly 1
    set(&mut elf, 0, 2);
    elf.drive(1);
    assert!(demand(&elf) < 0.0 && demand(&elf) > -1.0);
    assert!(elf.train.pipe(0) > 4.5);
    // the full brake, formerly 0
    set(&mut elf, 0, 1);
    elf.drive(10);
    assert_near(demand(&elf), -1.0, 1e-5);
    assert!(elf.train.pipe(0) > 4.5);

    // the emergency brake, from neutral: full in one step, and the pipe empty
    set(&mut elf, 0, 4);
    elf.drive(10);
    assert_near(demand(&elf), 0.0, 1e-5);
    set(&mut elf, 0, 0);
    assert!(is_emergency(&elf, 0));
    elf.train.step();
    assert_near(demand(&elf), -1.0, 1e-5);
    elf.drive(10);
    println!(
        "Elf: {:.2} bar in the pipe, {:.2} bar in the cylinders",
        elf.train.pipe(0),
        elf.cylinder(0)
    );
    assert!(elf.train.pipe(0) < 0.5);
    assert!(elf.cylinder(0) > 1.0);
    // out of it the pipe charges again
    set(&mut elf, 0, 4);
    assert!(!is_emergency(&elf, 0));
    recharge(&mut elf);
    assert!(elf.train.pipe(0) > 4.5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn files_as_they_were_get_the_position_by_the_key_alone() {
    for data in [KeyAlone, Emergency] {
        let Some(car) = changed(CARS[0], &keys(CARS[0], data)) else {
            return;
        };
        assert_eq!(car.fiz.control.main_positions, 5);
        assert_eq!(positions::no_power(&car), 4);
        assert_eq!(car.fiz.control.max_direction_change_position, 4);
    }
    let Some(mut elf) = elf(&[KeyAlone]) else { return };
    assert_eq!(position(&elf, 0), neutral(&elf, 0));
    let direction = |elf: &Driven| state(elf).controllers.direction;
    assert_eq!(direction(&elf), 1);
    assert!(elf.cab(C::DirectionBackward));
    assert_eq!(direction(&elf), 0);
    assert!(elf.cab(C::DirectionForward));
    assert_eq!(direction(&elf), 1);
    // but not under power
    move_to(&mut elf, 5);
    assert!(!elf.cab(C::DirectionBackward));
    assert_eq!(direction(&elf), 1);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn only_the_cab_driven_from_empties_the_pipe() {
    let Some(mut elf) = elf(&[Emergency]) else { return };
    set(&mut elf, 2, 0);
    assert!(is_emergency(&elf, 2));
    assert!(!is_cab_master(elf.train.state(2)));
    elf.drive(10);
    assert!(elf.train.pipe(0) > 4.5 && elf.train.pipe(2) > 4.5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_unit_with_the_position_leads_one_without() {
    let Some(mut elf) = elf(&[Emergency, Plain]) else {
        return;
    };
    assert_eq!((position(&elf, 0), position(&elf, 3)), (4, 3));
    assert_eq!(neutral(&elf, 3), 3);
    move_to(&mut elf, 5);
    assert_eq!(position(&elf, 3), 4);
    move_to(&mut elf, 1);
    assert_eq!(position(&elf, 3), 0);
    elf.drive(10);
    assert!(elf.train.pipe(0) > 4.5);
    // the emergency brake of the lead is the full brake of the other, whose pipe the lead empties
    move_to(&mut elf, 0);
    assert!(is_emergency(&elf, 0));
    assert_eq!(position(&elf, 3), 0);
    elf.drive(10);
    assert!(elf.train.pipe(0) < 0.5 && elf.train.pipe(3) < 0.5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_unit_without_the_position_leads_one_with_it() {
    let Some(mut elf) = elf(&[Plain, Emergency]) else {
        return;
    };
    assert_eq!((position(&elf, 0), position(&elf, 3)), (3, 4));
    assert_eq!(neutral(&elf, 3), 4);
    move_to(&mut elf, 4);
    assert_eq!(position(&elf, 3), 5);
    // the full brake of the lead is the full brake of the other, not its emergency brake
    move_to(&mut elf, 0);
    assert_eq!(position(&elf, 3), 1);
    assert!(!is_emergency(&elf, 3));
    elf.drive(10);
    assert!(elf.train.pipe(0) > 4.5 && elf.train.pipe(3) > 4.5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_controller_of_the_impuls_knows_no_such_key() {
    let Some(definition) = changed("pkp/impuls_v1/31we-a_pr", &[KEY]) else {
        return;
    };
    assert_eq!(positions::emergency_positions(&definition), 0);
    assert_eq!(definition.fiz.control.main_positions, 10);
    let mut impuls = Driven::alone(definition);
    set(&mut impuls, 0, 0);
    assert!(!is_emergency(&impuls, 0));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_full_braking_position_asks_for_all_of_it_at_once() {
    // in the original since eu07/maszyna#1540
    for data in [Plain, Emergency] {
        let Some(mut elf) = elf(&[data]) else { return };
        let full = positions::emergency_positions(elf.train.vehicle(0).definition());
        let (brake, hold, release) = (full + 1, full + 2, full + 3);
        assert_eq!((release, position(&elf, 0)), (neutral(&elf, 0), release));
        assert_near(demand(&elf), 0.0, 1e-5);
        let charged = elf.train.pipe(0);

        // the ordinary braking goes up with time
        move_to(&mut elf, brake);
        elf.train.step();
        assert_near(demand(&elf), -0.01, 1e-5);
        elf.drive(2);
        assert!(demand(&elf) < -0.05 && demand(&elf) > -0.5, "{}", demand(&elf));

        // the full one is there after a step
        move_to(&mut elf, full);
        assert!(!is_emergency(&elf, 0));
        elf.train.step();
        assert_near(demand(&elf), -1.0, 1e-5);
        elf.drive(5);
        assert_near(demand(&elf), -1.0, 1e-5);

        // kept in the holding position, and in the braking one on the way there
        move_to(&mut elf, brake);
        elf.drive(2);
        assert_near(demand(&elf), -1.0, 1e-5);
        move_to(&mut elf, hold);
        elf.drive(10);
        assert_near(demand(&elf), -1.0, 1e-5);

        // the releasing position lets it go with time
        move_to(&mut elf, release);
        elf.drive(2);
        assert!(demand(&elf) > -0.95 && demand(&elf) < -0.5, "{}", demand(&elf));
        elf.drive(10);
        assert_near(demand(&elf), 0.0, 1e-5);
        // all of it with the brake pipe left charged
        assert!(elf.train.pipe(0) > charged - 0.05);
    }
}
