// SPDX-License-Identifier: MPL-2.0
//! A bank engine behind a train another driver leads.

use rsz_core::{End, VehicleId};
use rsz_physics::VehicleState;
use rsz_vehicle_def::fiz::{Couplings, EngineKind};

use crate::orders::Orders;
use crate::testing::{Yard, track};

fn state(yard: &mut Yard, id: VehicleId) -> &mut VehicleState {
    &mut (yard.vehicles.fleet_mut().vehicle_mut(id).expect("there")).state
}

/// A train of an engine and two wagons, and another engine coupled behind it. Each has its driver, who knows nothing of the other
/// yet.
fn train_and_bank(person: bool) -> (Yard, VehicleId, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
    let engine = |fiz: &mut rsz_vehicle_def::fiz::FizDef| {
        fiz.engine.kind = EngineKind::Dumb;
        fiz.control.main_positions = 20;
        fiz.body.power = 3000.0;
        for end in End::BOTH {
            fiz.couplers[end].buffer_force = 600_000.0;
        }
    };
    let leader = yard.put("leader", "line", 500.0, engine);
    let wagons = [
        yard.put("w1", "line", 486.0, |_| {}),
        yard.put("w2", "line", 472.0, |_| {}),
    ];
    let bank = yard.put("bank", "line", 458.0, engine);
    yard.couple(&[leader, wagons[0], wagons[1]]);
    yard.man(leader, false);
    yard.man(bank, person);
    let joined = Couplings::COUPLER.with(Couplings::BRAKE_HOSE);
    (yard.vehicles.fleet_mut()).join_line(&[leader, wagons[0], wagons[1], bank], joined);
    (yard, leader, bank)
}

fn leads(yard: &Yard, id: VehicleId) -> bool {
    yard.driver(id).flags.primary
}

/// The speed of all vehicles.
fn run_at(yard: &mut Yard, speed: f64) {
    for id in yard.vehicles.ids() {
        let body = &mut state(yard, id).body;
        (body.velocity, body.speed) = (speed / 3.6, speed);
    }
}

/// He looks round once.
fn turn(yard: &mut Yard, id: VehicleId) {
    yard.with(id, |driver, scene| {
        driver.timers.reaction = 10.0;
        driver.power.engine_active = true;
        driver.update(scene, 0.1);
    });
}

#[test]
fn the_order_is_the_one_he_does_or_the_next_after_coupling() {
    let (mut yard, _, bank) = train_and_bank(false);
    yard.with(bank, |driver, _| {
        let mut has = |orders: &[Orders]| {
            driver.assignment.list.clear();
            for order in orders {
                assert!(driver.assignment.list.push(*order));
            }
            driver.assignment.list.go_to(1);
            driver.has_bank_order()
        };
        assert!(has(&[Orders::BANK]));
        assert!(has(&[Orders::PREPARE_ENGINE, Orders::CONNECT, Orders::BANK]));
        assert!(!has(&[Orders::SHUNT, Orders::BANK]));
        assert!(!has(&[Orders::DISCONNECT, Orders::BANK]));
        assert!(!has(&[Orders::CONNECT]));
        assert!(!has(&[]));
    });
}

#[test]
fn he_leaves_the_train_to_its_leader() {
    let (mut yard, leader, bank) = train_and_bank(false);
    assert!(leads(&yard, leader) && leads(&yard, bank));
    yard.say(bank, "Bank", [0.0, 0.0]);
    assert!(leads(&yard, leader) && !leads(&yard, bank));
    assert!(yard.driver(bank).flags.banks);
    // and the leader keeps it, whoever of them looks it over
    for id in [leader, bank, leader] {
        yard.with(id, |driver, scene| driver.check_vehicles(scene, Orders::WAIT));
        assert!(leads(&yard, leader) && !leads(&yard, bank));
    }
    let brakes = &state(&mut yard, bank).air.brakes;
    let cut_off = brakes.handle.position(rsz_brakes::HandlePosition::CutOff);
    assert_eq!(f64::from(brakes.levers.handle), cut_off);
}

#[test]
fn a_leader_who_looks_first_makes_the_other_one_bank() {
    let (mut yard, leader, bank) = train_and_bank(false);
    yard.with(bank, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::BANK);
    });
    // with no direction of his own he would have given the train away
    state(&mut yard, leader).controllers.direction_absolute = 0;
    yard.with(leader, |driver, scene| driver.check_vehicles(scene, Orders::WAIT));
    assert!(leads(&yard, leader) && !leads(&yard, bank));
    assert!(yard.driver(bank).flags.banks);
}

#[test]
fn a_person_in_the_bank_engine_works_it_alone() {
    let (mut yard, leader, bank) = train_and_bank(true);
    let handle = state(&mut yard, bank).air.brakes.levers.handle;
    yard.say(bank, "Bank", [0.0, 0.0]);
    assert!(leads(&yard, leader) && !leads(&yard, bank));
    assert!(!yard.driver(bank).flags.banks);
    assert_eq!(state(&mut yard, bank).air.brakes.levers.handle, handle);
}

#[test]
fn he_pushes_while_the_leader_pulls() {
    let (mut yard, leader, bank) = train_and_bank(false);
    yard.say(bank, "Bank", [0.0, 0.0]);
    run_at(&mut yard, 30.0);
    state(&mut yard, bank).traction.main.line_breaker.closed = true;
    state(&mut yard, bank).electrics.converter.allowed = true;
    yard.with(leader, |driver, _| driver.speeds.desired = 60.0);
    // where his controller goes from position 8, and whether he wants to speed up
    let works = |yard: &mut Yard, pull: f64, cylinder: f64, push: f64| {
        state(yard, leader).traction.force = pull;
        let bank_state = state(yard, bank);
        bank_state.controllers.main = 8;
        bank_state.air.brakes.cylinder_pressure = cylinder;
        bank_state.air.brake_pipe.pressure = bank_state.air.brakes.handle.running_pressure();
        // he is at the rear, the train before his front
        bank_state.couplers[End::Front].force = -push;
        turn(yard, bank);
        let driver = yard.driver(bank);
        assert!(driver.power.engine_active);
        assert_eq!(driver.speeds.desired, 60.0);
        let speeds_up = driver.speeds.acceleration == driver.speeds.preferred_acceleration;
        (state(yard, bank).controllers.main, speeds_up)
    };
    assert_eq!(works(&mut yard, 100_000.0, 0.0, 0.0), (9, true));
    assert_eq!(
        works(&mut yard, 0.0, 0.0, 0.0),
        (0, false),
        "the leader doesn't pull"
    );
    assert_eq!(
        works(&mut yard, 100_000.0, 1.0, 0.0),
        (0, false),
        "the train brakes"
    );
    // half of the 84.8 t at 0.1 m/s² are his: 4240 N
    assert_eq!(works(&mut yard, 100_000.0, 0.0, 4000.0), (8, false), "enough");
    assert_eq!(works(&mut yard, 100_000.0, 0.0, 5000.0), (2, false), "too much");
}

#[test]
fn told_to_come_off_he_does_once_the_train_stands() {
    let (mut yard, leader, bank) = train_and_bank(false);
    yard.say(bank, "Bank", [0.0, 0.0]);
    yard.with(leader, |driver, scene| driver.check_vehicles(scene, Orders::WAIT));
    assert_eq!(yard.driver(leader).train.vehicles, 4);
    run_at(&mut yard, 30.0);
    yard.say(bank, "Shunt", [0.0, 0.0]);
    turn(&mut yard, bank);
    assert!(yard.driver(bank).flags.banks, "not on the way");
    run_at(&mut yard, 0.0);
    turn(&mut yard, bank);
    assert!(leads(&yard, bank) && !yard.driver(bank).flags.banks);
    assert_eq!(yard.driver(bank).assignment.list.current(), Orders::SHUNT);
    assert_eq!(yard.driver(bank).train.vehicles, 1);
    assert_eq!(yard.driver(leader).train.vehicles, 3);
}

#[test]
fn with_its_leader_gone_he_leads_the_train_again() {
    let (mut yard, leader, bank) = train_and_bank(false);
    yard.say(bank, "Bank", [0.0, 0.0]);
    yard.with(leader, |driver, _| driver.flags.primary = false);
    turn(&mut yard, bank);
    assert!(leads(&yard, bank) && !yard.driver(bank).flags.banks);
    assert_eq!(yard.driver(bank).train.vehicles, 4, "nothing was uncoupled");
}
