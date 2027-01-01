// SPDX-License-Identifier: MPL-2.0
//! What is in the way, the signals behind, and what he tells of the limits ahead.

use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::{Category, FizDef};

use crate::orders::Orders;
use crate::state::{BEYOND_SIGHT, LimitEnd, Obstacle};
use crate::testing::{Yard, signal, track};

fn car(fiz: &mut FizDef) {
    fiz.body.category = Category::Road;
    fiz.body.empty_mass = 1500.0;
    fiz.body.rotating_mass = 100.0;
    (fiz.body.length, fiz.body.width, fiz.body.height) = (4.5, 1.8, 1.5);
    (fiz.wheels.axles, fiz.wheels.bogie_distance) = (2, 2.6);
    (fiz.wheels.diameter, fiz.wheels.inertia) = (0.6, 10.0);
}

#[test]
fn the_vehicle_ahead_is_seen_the_way_the_train_goes() {
    let mut yard = Yard::new(&track("line", 0.0, 2000.0, ""));
    let id = yard.train("t", "line", 500.0, 2, false);
    yard.look(id);
    assert_eq!(yard.driver(id).obstacle, Obstacle::default());
    assert_eq!(yard.driver(id).obstacle_distance(), BEYOND_SIGHT);
    let ahead = yard.put("ahead", "line", 560.0, |_| {});
    let behind = yard.put("behind", "line", 432.0, |_| {});
    yard.look(id);
    // from end to end
    let obstacle = yard.driver(id).obstacle;
    assert_eq!((obstacle.vehicle, obstacle.end), (Some(ahead), End::Rear));
    assert!((obstacle.distance - 46.0).abs() < 0.2, "{obstacle:?}");
    // rolling back it is the one behind the train
    for name in ["t0", "t1"] {
        let own = yard.vehicles.find(name).expect("there");
        let body = &mut yard
            .vehicles
            .fleet_mut()
            .vehicle_mut(own)
            .expect("there")
            .state
            .body;
        (body.velocity, body.speed) = (-2.0, 7.2);
    }
    yard.look(id);
    let obstacle = yard.driver(id).obstacle;
    assert_eq!((obstacle.vehicle, obstacle.end), (Some(behind), End::Front));
    assert!((obstacle.distance - 40.0).abs() < 0.2, "{obstacle:?}");
}

#[test]
fn a_car_sees_a_crossing_a_train_keeps_closed() {
    let line = "node -1 0 line track normal 400 1.435 0.15 25 20 0 flat unvis
        0 0 -200 0 0 0 0 0 0 0 0 0 200 0 0 endtrack\n";
    let road = "node -1 0 street track road 400 6 0.5 25 20 0 flat unvis
        -200 0 0 0 0 0 0 0 0 0 200 0 0 0 0 endtrack\n";
    let mut yard = Yard::new(&format!("{line}{road}"));
    let id = yard.put("car", "street", 150.0, car);
    yard.man(id, false);
    assert!(yard.with(id, |driver, scene| driver.is_car(scene)));
    yard.look(id);
    assert_eq!(yard.driver(id).closed_crossing, None);
    let wagon = yard.put("wagon", "line", 205.0, |_| {});
    // the crossing is looked at now and then
    for _ in 0..100 {
        yard.step();
    }
    yard.look(id);
    let distance = yard.driver(id).closed_crossing.expect("a train stands on it");
    assert!((40.0..50.0).contains(&distance), "{distance}");
    // a train doesn't look for it
    yard.man(wagon, false);
    yard.look(wagon);
    assert_eq!(yard.driver(wagon).closed_crossing, None);
}

/// An engine which shunts, with a signal behind it for who goes back.
fn signal_behind(says: &str) -> (Yard, VehicleId) {
    let text = track("a", 0.0, 100.0, "")
        + &track("b", 100.0, 200.0, "event1 back_read")
        + &track("line", 200.0, 600.0, "")
        + &signal("back", 150.0, says);
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "line", 100.0, 1, false);
    yard.say(id, "Shunt", [-1.0, 0.0]);
    yard.look(id);
    (yard, id)
}

#[test]
fn a_signal_behind_lets_him_go_back() {
    let look = |yard: &mut Yard, id, next: f64| {
        yard.with(id, |driver, scene| {
            driver.speeds.next = next;
            driver.check_route_behind(scene, 1000.0);
            driver.assignment.list.current()
        })
    };
    let back = Orders::SHUNT.with(Orders::CHANGE_DIRECTION);
    let (mut yard, id) = signal_behind("ShuntVelocity 25 0");
    assert_eq!(look(&mut yard, id, 40.0), Orders::SHUNT, "the way ahead is free");
    assert_eq!(look(&mut yard, id, 0.0), back);
    assert_eq!(yard.driver(id).assignment.wanted_direction, -1);
    // one at stop doesn't, nor one for trains
    for says in ["ShuntVelocity 0 0", "SetVelocity 60 0"] {
        let (mut yard, id) = signal_behind(says);
        let expected = if says.starts_with("Set") {
            back
        } else {
            Orders::SHUNT
        };
        assert_eq!(look(&mut yard, id, 0.0), expected, "{says}");
    }
    // nor for a train on the line
    let (mut yard, id) = signal_behind("ShuntVelocity 25 0");
    yard.with(id, |driver, _| {
        driver.assignment.list.set_current(Orders::OBEY_TRAIN)
    });
    assert_eq!(look(&mut yard, id, 0.0), Orders::OBEY_TRAIN);
}

#[test]
fn he_goes_on_up_to_a_farther_signal_if_the_one_ahead_lets_him_go() {
    // the signal ahead lets him go, one farther is at stop, and one behind would let him go back
    for (found, next_signal, distance, expected) in [
        (true, 25.0, 60.0, Orders::SHUNT),
        // the signal ahead lets him go without a limit
        (true, -1.0, 60.0, Orders::SHUNT),
        // no room is left: short of vehicles just past it there is no way to go
        (true, 25.0, 50.0, Orders::SHUNT.with(Orders::CHANGE_DIRECTION)),
        (true, 0.0, 60.0, Orders::SHUNT.with(Orders::CHANGE_DIRECTION)),
        (false, 25.0, 60.0, Orders::SHUNT.with(Orders::CHANGE_DIRECTION)),
    ] {
        let (mut yard, id) = signal_behind("ShuntVelocity 25 0");
        let orders = yard.with(id, |driver, scene| {
            driver.margins.farthest = 50.0;
            driver.flags.signal_found = found;
            (driver.speeds.next, driver.speeds.signal_next) = (0.0, next_signal);
            driver.speeds.distance = distance;
            driver.check_route_behind(scene, 1000.0);
            driver.assignment.list.current()
        });
        assert_eq!(orders, expected, "{found} {next_signal} {distance}");
    }
}

#[test]
fn of_two_signals_behind_the_nearer_one_counts() {
    // the farther one at stop is the first of the events of the track
    for (near, far, turns) in [
        ("ShuntVelocity 25 0", "ShuntVelocity 0 0", true),
        ("ShuntVelocity 0 0", "ShuntVelocity 25 0", false),
    ] {
        let text = track("a", 0.0, 100.0, "")
            + &track("b", 100.0, 200.0, "event1 far_read event1 near_read")
            + &track("line", 200.0, 600.0, "")
            + &signal("far", 130.0, far)
            + &signal("near", 170.0, near);
        let mut yard = Yard::new(&text);
        let id = yard.train("t", "line", 100.0, 1, false);
        yard.say(id, "Shunt", [-1.0, 0.0]);
        yard.look(id);
        let orders = yard.with(id, |driver, scene| {
            driver.speeds.next = 0.0;
            driver.check_route_behind(scene, 1000.0);
            driver.assignment.list.current()
        });
        assert_eq!(orders.any(Orders::CHANGE_DIRECTION), turns, "{near}");
    }
}

#[test]
fn vehicles_behind_hide_the_signal() {
    let (mut yard, id) = signal_behind("ShuntVelocity 25 0");
    yard.put("other", "b", 90.0, |_| {});
    yard.with(id, |driver, scene| {
        driver.speeds.next = 0.0;
        driver.check_route_behind(scene, 1000.0);
        assert_eq!(driver.assignment.list.current(), Orders::SHUNT);
    });
}

#[test]
fn the_next_change_of_the_limit_is_told() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.train("t", "line", 200.0, 1, true);
    let mut limit = |desired: f64, end: Option<(f64, f64)>, (next, at): (f64, f64)| {
        yard.with(id, |driver, _| {
            driver.assignment.list.set_current(Orders::OBEY_TRAIN);
            driver.speeds.desired = desired;
            let (velocity, distance) = end.unwrap_or((desired, -1.0));
            driver.speeds.limit_end = LimitEnd { velocity, distance };
            (driver.speeds.next, driver.speeds.distance) = (next, at);
            driver.next_speed_limit()
        })
    };
    // a lower one ahead
    assert_eq!(limit(80.0, None, (40.0, 300.0)), (40, 300.0));
    // the end of the one now, then a lower one before it
    assert_eq!(limit(40.0, Some((80.0, 200.0)), (80.0, 300.0)), (80, 200.0));
    assert_eq!(limit(40.0, Some((80.0, 200.0)), (30.0, 100.0)), (30, 100.0));
    // nothing worth telling: standing, out of sight, or only a vehicle ahead
    assert_eq!(limit(0.0, None, (40.0, 300.0)), (0, f64::MAX));
    assert_eq!(limit(80.0, None, (40.0, 20_000.0)).0, 80);
    yard.with(id, |driver, _| {
        driver.obstacle.distance = 300.0;
        assert_eq!(driver.next_speed_limit().0, 80);
    });
}
