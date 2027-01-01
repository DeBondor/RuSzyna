// SPDX-License-Identifier: MPL-2.0
//! Shunting: told to stand, at the stop points of the timetable, up to a signal, and with wagons pushed ahead.

use rsz_core::{End, VehicleId};
use rsz_scenery::timetable::Timetable;
use rsz_vehicle::world::placing::Seat;
use rsz_vehicle_def::fiz::{BrakeSystem, HandleKind, LocalBrakeKind};

use crate::orders::Orders;
use crate::testing::{Yard, onward, sign, signal, stop, track};

fn orders(yard: &Yard, id: VehicleId) -> Orders {
    yard.driver(id).assignment.list.current()
}

/// The whole train has this speed.
fn run_at(yard: &mut Yard, speed: f64) {
    for id in yard.vehicles.ids() {
        let body = &mut (yard.vehicles.fleet_mut().vehicle_mut(id).expect("there"))
            .state
            .body;
        (body.velocity, body.speed) = (speed / 3.6, speed);
    }
}

#[test]
fn told_to_stand_while_shunting_he_stops_wherever_he_is() {
    let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
    let id = yard.train("t", "line", 300.0, 2, false);
    yard.say(id, "ShuntVelocity", [25.0, 0.0]);
    run_at(&mut yard, 20.0);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.desired, 25.0);
    yard.say(id, "ShuntVelocity", [0.0, 0.0]);
    for _ in 0..2 {
        yard.think(id);
        let speeds = &yard.driver(id).speeds;
        assert_eq!((speeds.signal, speeds.desired), (0.0, 0.0));
        assert!(speeds.acceleration < 0.0);
    }
    // and goes on as soon as he is told to
    yard.say(id, "ShuntVelocity", [25.0, 0.0]);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.desired, 25.0);
}

#[test]
fn another_order_ends_his_standing() {
    for (text, values) in [
        ("Shunt", [-1.0, 0.0]),
        ("Change_direction", [0.0, 0.0]),
        ("SetVelocity", [60.0, 60.0]),
    ] {
        let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
        let id = yard.train("t", "line", 300.0, 2, false);
        yard.say(id, "ShuntVelocity", [25.0, 0.0]);
        yard.say(id, "ShuntVelocity", [0.0, 0.0]);
        assert!(yard.driver(id).flags.shunt_hold);
        yard.say(id, text, values);
        yard.think(id);
        assert!(!yard.driver(id).flags.shunt_hold, "{text}");
    }
}

/// A train of three with a timetable, its head so many metres before the stop point of its next stop, shunting.
fn at_stop_point(before: f64) -> (Yard, VehicleId) {
    let text = sign("w4", 600.0, "PassengerStopPoint:Debowo 0 0") + &onward("a", 0.0, "event2 w4");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 600.0 - before, 3, false);
    let timetable = Timetable {
        train: "os_1".into(),
        stops: vec![
            stop("Zakole", None, (9, 50.0), ""),
            stop("Debowo", Some((10, 5.0)), (10, 7.0), ""),
            stop("Lasek", Some((10, 20.0)), (10, 20.0), ""),
        ],
        ..Timetable::default()
    };
    yard.tables.known.insert("os_1".into(), timetable);
    yard.say(id, "Timetable:os_1", [10.0, 0.0]);
    yard.with(id, |driver, scene| {
        driver.service.run.arrive(scene.around.clock, "Zakole");
        driver.service.run.advance();
        driver.service.next_stop = driver.service.run.next_stop().to_owned();
        driver.assignment.direction = 1;
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::SHUNT);
        driver.flags.stop_here = false;
    });
    (yard, id)
}

#[test]
fn who_is_told_to_shunt_at_his_stop_point_goes_on_shunting() {
    // on his way there by shunting he becomes a train at it, as ever
    let (mut yard, id) = at_stop_point(3.0);
    yard.think(id);
    assert_eq!(orders(&yard, id), Orders::OBEY_TRAIN);
    // told to shunt where he stands at it
    let (mut yard, id) = at_stop_point(3.0);
    yard.with(id, |driver, _| driver.service.at_stop = true);
    yard.say(id, "Shunt", [-1.0, 0.0]);
    for _ in 0..3 {
        yard.think(id);
        assert_eq!(orders(&yard, id), Orders::SHUNT);
    }
    assert!(yard.driver(id).speeds.desired > 0.0, "nor does it hold him");
    // a train again, he stops at his stops
    yard.say(id, "SetVelocity", [60.0, 60.0]);
    yard.think(id);
    assert!(!yard.driver(id).flags.shunt_past_stop);
}

#[test]
fn the_table_tells_of_the_stop_point_while_he_prepares_the_engine() {
    for (before, passes) in [(3.0, true), (450.0, false)] {
        let (mut yard, id) = at_stop_point(before);
        yard.look(id);
        yard.with(id, |driver, _| {
            driver.assignment.list.set_current(Orders::PREPARE_ENGINE);
        });
        yard.say(id, "Shunt", [-1.0, 0.0]);
        assert_eq!(yard.driver(id).flags.shunt_past_stop, passes, "{before}");
    }
}

#[test]
fn an_engine_told_to_leave_its_vehicles_isnt_the_train_of_the_timetable() {
    let (mut yard, id) = at_stop_point(200.0);
    yard.say(id, "Shunt", [-1.0, 0.0]);
    assert!(!yard.driver(id).flags.shunt_past_stop, "it keeps them");
    yard.say(id, "Shunt", [0.0, 0.0]);
    assert!(yard.driver(id).flags.shunt_past_stop);
    // another timetable has other stops
    yard.say(id, "Timetable:os_1", [10.0, 0.0]);
    assert!(!yard.driver(id).flags.shunt_past_stop);
    // past his last stop there is none to pass
    let (mut yard, id) = at_stop_point(200.0);
    yard.with(id, |driver, _| {
        driver.service.run.index = driver.service.run.count()
    });
    yard.say(id, "Shunt", [0.0, 0.0]);
    assert!(!yard.driver(id).flags.shunt_past_stop);
}

/// An engine alone at 10 km/h, its signal at stop so far ahead, and an independent brake of some kind.
fn up_to_signal(before: f64, valve: HandleKind) -> (Yard, VehicleId) {
    let text = signal("s", 998.0, "ShuntVelocity 0 0")
        + &track("a", 0.0, 1000.0, "event2 s_read")
        + &onward("b", 1000.0, "");
    let mut yard = Yard::new(&text);
    let id = yard.put("engine", "a", 998.0 - before, |fiz| {
        fiz.brakes.system = BrakeSystem::Pneumatic;
        fiz.brakes.local = LocalBrakeKind::Pneumatic;
        fiz.brakes.independent_handle = valve;
        fiz.brakes.max_cylinder_pressure.local = 4.1;
    });
    yard.man(id, false);
    yard.say(id, "Shunt", [-1.0, 0.0]);
    run_at(&mut yard, 10.0);
    (yard, id)
}

#[test]
fn a_brake_worked_by_time_is_applied_sooner_before_a_signal() {
    // the last metres begin at 11 m, and 11.1 m sooner with such a brake at 10 km/h
    for (before, valve, brakes) in [
        (18.0, HandleKind::Knorr, true),
        (26.0, HandleKind::Knorr, false),
        (18.0, HandleKind::FD1, false),
        (9.0, HandleKind::FD1, true),
    ] {
        let (mut yard, id) = up_to_signal(before, valve);
        yard.think(id);
        let driver = yard.driver(id);
        assert_eq!(driver.margins.farthest, 11.0);
        assert_eq!(driver.speeds.desired == 0.0, brakes, "{before} {valve:?}");
    }
    // onto vehicles he coasts
    let (mut yard, id) = up_to_signal(18.0, HandleKind::Knorr);
    yard.put("other", "b", 30.0, |_| {});
    yard.think(id);
    assert!(yard.driver(id).speeds.desired > 0.0);
    // locomotives in multiple have slowed down before: with their valves not charged yet they too take the independent brake
    let (mut yard, id) = up_to_signal(18.0, HandleKind::Knorr);
    yard.with(id, |driver, _| {
        (driver.train.vehicles, driver.train.engines) = (2, 2);
        driver.braking.system = BrakeSystem::Pneumatic;
    });
    yard.think(id);
    let driver = yard.driver(id);
    assert_eq!(
        (driver.train.engines, driver.braking.system),
        (2, BrakeSystem::Pneumatic)
    );
    assert!(driver.speeds.desired > 0.0);
}

#[test]
fn a_command_past_wagons_he_pushes_is_his() {
    let text = signal("order", 298.0, "ShuntVelocity 0 0") + &track("a", 0.0, 2000.0, "event2 order_read");
    let take = |order: Orders, driven: bool| {
        let mut yard = Yard::new(&text);
        yard.write("order", "Wait_for_orders", [0.0, 0.0]);
        let id = yard.train("t", "a", 275.0, 1, false);
        let wagon = yard.put("wagon", "a", 289.5, |_| {});
        if driven {
            yard.act(|around, drivers| assert!(drivers.seat(around, wagon, Seat::HeadCab, false)));
        }
        yard.with(id, |driver, _| {
            driver.assignment.list.go_to(1);
            driver.assignment.list.set_current(order);
            // he takes it at once
            driver.flags.stop_here = true;
        });
        yard.look(id);
        assert_eq!(yard.driver(id).obstacle.end, End::Rear);
        yard.with(id, |driver, scene| driver.check_route_ahead(scene, 1500.0));
        orders(&yard, id) != order
    };
    assert!(take(Orders::LOOSE_SHUNT, false));
    assert!(take(Orders::BANK, false));
    assert!(!take(Orders::SHUNT, false), "who doesn't push leaves it");
    assert!(!take(Orders::LOOSE_SHUNT, true), "it is that driver's");
}
