// SPDX-License-Identifier: MPL-2.0
//! The speed table on small sceneries.

use rsz_core::{EventId, PlayerId, VehicleId};
use rsz_scenery::timetable::Timetable;
use rsz_vehicle::destination::Announcement;
use rsz_vehicle_def::fiz::Couplings;

use super::*;
use crate::hints::Hint;
use crate::orders::Orders;
use crate::scene::{Clock, SignId};
use crate::service::Conductor;
use crate::testing::{Yard, onward, road, sign, signal, stop, track};
use crate::told::{StationVisit, Told};

const PERSON: bool = true;
const COMPUTER: bool = false;

/// The places of the table with some flags: their distances, rounded, and their speeds.
fn places(yard: &Yard, id: VehicleId, with: PointFlags) -> Vec<(i64, f64)> {
    let points = yard
        .driver(id)
        .table
        .points
        .iter()
        .filter(|point| point.flags.has(with));
    points
        .map(|point| (point.distance.round() as i64, point.velocity))
        .collect()
}

fn runs(yard: &mut Yard, id: VehicleId, orders: Orders) {
    yard.with(id, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(orders);
        driver.flags.stop_here = false;
        // the way is free
        driver.speeds.signal = -1.0;
    });
}

#[test]
fn a_limit_ahead_comes_nearer_and_holds_until_the_train_has_left_it() {
    let text =
        track("a", 0.0, 500.0, "") + &track("b", 500.0, 700.0, "velocity 40") + &onward("c", 700.0, "");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 3, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.look(id);
    let tracks = PointFlags::ENABLED.with(PointFlags::TRACK);
    // the limited track, and the one after it where the limit ends
    assert_eq!(places(&yard, id, tracks), [(400, 40.0), (600, -1.0)]);
    yard.go(id, 150.0);
    assert_eq!(places(&yard, id, tracks)[0], (250, 40.0));
    yard.think(id);
    let speeds = &yard.driver(id).speeds;
    assert_eq!((speeds.next, speeds.distance.round()), (40.0, 250.0));
    assert!(speeds.desired > 40.0);
    // the head on the limited track, then only its tail: 40 all the time
    yard.go(id, 260.0);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.desired, 40.0);
    assert_eq!(yard.driver(id).speeds.limit_end.distance.round(), 190.0 + 42.0);
    yard.go(id, 225.0);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.desired, 40.0);
    yard.go(id, 15.0);
    yard.think(id);
    assert!(yard.driver(id).speeds.desired > 40.0, "all of it has left");
}

#[test]
fn a_track_closed_ahead_stops_the_train_until_it_is_opened() {
    // the derailer lies on a plain track between plain ones, so the search leaves it out of the table
    let text = signal("s", 900.0, "SetVelocity 0 0")
        + &track("a", 0.0, 500.0, "")
        + &track("b", 500.0, 600.0, "")
        + &track("c", 600.0, 1000.0, "event2 s_read");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 3, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.look(id);
    yard.think(id);
    let stop = |yard: &Yard| {
        (
            yard.driver(id).speeds.next,
            yard.driver(id).speeds.distance.round(),
        )
    };
    let signal = |yard: &Yard| {
        let table = &yard.driver(id).table;
        let place = table.next_stop_signal.expect("it is known");
        table.points[place].event().is_some()
    };
    assert_eq!(stop(&yard), (0.0, 800.0), "only the signal");
    let closed = rsz_core::TrackId(1);
    yard.network.set_damage(closed, 128);
    yard.think(id);
    assert_eq!(stop(&yard), (0.0, 400.0));
    assert!(signal(&yard), "the place of the signal moved on by one");
    yard.go(id, 50.0);
    yard.think(id);
    assert_eq!(stop(&yard), (0.0, 350.0), "it comes nearer");
    yard.network.set_damage(closed, 0);
    yard.think(id);
    assert_eq!(stop(&yard), (0.0, 750.0), "open again");
    assert!(signal(&yard));
}

#[test]
fn a_track_closed_under_the_train_does_not_hold_it() {
    let mut yard = Yard::new(&(track("a", 0.0, 500.0, "") + &onward("b", 500.0, "")));
    let id = yard.train("t", "a", 300.0, 3, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.look(id);
    yard.go(id, 1.0);
    yard.think(id);
    let under = rsz_core::TrackId(0);
    yard.network.set_damage(under, 128);
    yard.think(id);
    assert!(yard.driver(id).speeds.next != 0.0);
    assert!(yard.driver(id).speeds.desired > 0.0);
}

#[test]
fn the_table_is_the_same_searched_at_once_or_on_the_way() {
    let mut text = String::new();
    for (index, limit) in ["", "velocity 60", "", "velocity 30", "", "velocity 80"]
        .iter()
        .enumerate()
    {
        let from = 300.0 * index as f64;
        text += &track(&format!("t{index}"), from, from + 300.0, limit);
    }
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "t0", 60.0, 2, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.look(id);
    yard.go(id, 400.0);
    let on_the_way: Vec<_> = places(&yard, id, PointFlags::TRACK)
        .into_iter()
        .filter(|place| place.0 > 0)
        .collect();
    yard.with(id, |driver, _| driver.table.clear());
    yard.look(id);
    let at_once: Vec<_> = places(&yard, id, PointFlags::TRACK)
        .into_iter()
        .filter(|place| place.0 > 0)
        .collect();
    assert!(at_once.len() >= 4);
    assert_eq!(on_the_way, at_once);
}

#[test]
fn a_signal_at_stop_ends_the_search_and_lets_the_train_go_later() {
    let text = signal("s1", 498.0, "SetVelocity 0 0")
        + &signal("s2", 1200.0, "SetVelocity 60 60")
        + &track("a", 0.0, 500.0, "event2 s1_read")
        + &track("b", 500.0, 900.0, "velocity 30")
        + &onward("c", 900.0, "event2 s2_read");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 3, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.think(id);
    let signals = PointFlags::ENABLED.with(PointFlags::SIGNAL);
    assert_eq!(places(&yard, id, signals), [(398, 0.0)]);
    let driver = yard.driver(id);
    assert_eq!((driver.speeds.next, driver.speeds.distance.round()), (0.0, 398.0));
    assert!(driver.flags.signal_found && driver.table.next_stop_signal.is_some());
    assert_eq!(driver.speeds.first_signal.round(), 398.0);
    assert_eq!(
        places(&yard, id, PointFlags::TRACK).last(),
        Some(&(400, 30.0)),
        "nothing beyond the next track"
    );
    // the signal lets it go at 40
    yard.write("s1", "SetVelocity", [40.0, 40.0]);
    yard.think(id);
    yard.think(id);
    let driver = yard.driver(id);
    // what lies beyond asks for even less
    assert_eq!((driver.speeds.next, driver.speeds.signal_next), (30.0, 40.0));
    assert_eq!(
        places(&yard, id, PointFlags::TRACK)
            .last()
            .map(|last| last.0 > 1000),
        Some(true)
    );
    yard.told();
    // past it its speed holds, for as long as there is another signal, a switch or a stop in sight
    yard.go(id, 410.0);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.signal_last, 40.0);
    let told = yard.told();
    let [Told::SignalPassed(passed)] = &told[..] else {
        panic!("{told:?}")
    };
    assert_eq!(
        (passed.speeds, passed.shunting, passed.at_stop),
        ([40.0, 40.0], false, false)
    );
    assert!((35.0..37.0).contains(&passed.train_speed) && (0.0..6.0).contains(&passed.overrun));
}

#[test]
fn a_signal_overrun_at_stop_is_told_of_and_goes_on_holding_the_train() {
    let text = signal("s1", 498.0, "SetVelocity 0 0")
        + &track("a", 0.0, 500.0, "event2 s1_read")
        + &onward("b", 500.0, "");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 450.0, 1, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.look(id);
    yard.go(id, 60.0);
    let told = yard.told();
    assert!(
        matches!(&told[..], [Told::PassedAtDanger(_), Told::SignalPassed(passed)] if passed.at_stop),
        "{told:?}"
    );
    yard.think(id);
    let driver = yard.driver(id);
    assert_eq!(driver.speeds.next, 0.0);
    assert!(driver.speeds.distance < 0.0);
}

#[test]
fn an_automatic_block_signal_is_passed_slowly_after_a_stop() {
    let text = signal("sbl", 498.0, "SetVelocity 0 20")
        + &track("a", 0.0, 500.0, "event2 sbl_read")
        + &onward("b", 500.0, "");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 1, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.next, 0.0, "a stop from afar");
    // 20 m before it, standing, and nothing in sight
    yard.go(id, 378.0);
    yard.think(id);
    let driver = yard.driver(id);
    assert!(driver.flags.by_sight && driver.table.skipped.is_some());
    assert_eq!((driver.speeds.restricted, driver.speeds.next), (20.0, 20.0));
    // with a vehicle ahead it waits
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 478.0, 1, COMPUTER);
    yard.put("other", "b", 300.0, |_| {});
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.think(id);
    let driver = yard.driver(id);
    assert!(!driver.flags.by_sight);
    assert_eq!(
        (driver.speeds.next, driver.obstacle.distance.round()),
        (0.0, 322.0)
    );
}

#[test]
fn a_shunting_signal_binds_only_who_shunts() {
    let text = signal("tm", 298.0, "ShuntVelocity 0 0")
        + &track("a", 0.0, 300.0, "event2 tm_read")
        + &onward("b", 300.0, "");
    for (orders, next) in [(Orders::SHUNT, 0.0), (Orders::OBEY_TRAIN, -1.0)] {
        let mut yard = Yard::new(&text);
        let id = yard.train("t", "a", 100.0, 1, COMPUTER);
        runs(&mut yard, id, orders);
        yard.think(id);
        assert_eq!(yard.driver(id).speeds.next.min(0.0), next, "{orders}");
    }
    // one which lets it go tells the driver to shunt at its speed
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 1, COMPUTER);
    runs(&mut yard, id, Orders::SHUNT);
    yard.write("tm", "ShuntVelocity", [25.0, 25.0]);
    yard.with(id, |driver, _| driver.speeds.signal = 0.0);
    yard.look(id);
    yard.with(id, |driver, scene| {
        driver.speeds.signal = 0.0;
        driver.check_route_ahead(scene, 1500.0);
    });
    assert_eq!(
        (
            yard.driver(id).assignment.shunt_speed,
            yard.driver(id).speeds.signal
        ),
        (25.0, 25.0)
    );
}

#[test]
fn a_switch_thrown_ahead_has_the_way_searched_again() {
    let switch = "node -1 0 sw track switch 30 1.435 0.15 25 20 0 flat unvis
        0 0 200 0 0 0 0 0 0 0 0 0 230 0 0
        0 0 200 0 0 0 10 1.5 0 -10 3 0 230 0 190 endtrack\n";
    let branch = "node -1 0 side track normal 300 1.435 0.15 25 20 0 flat unvis
        3 0 230 0 0 0 0 0 0 0 33 0 528.5 0 0 velocity 20 endtrack\n";
    let text = track("a", 0.0, 200.0, "") + switch + &track("main", 230.0, 1500.0, "") + branch;
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 2, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.think(id);
    let switches = PointFlags::ENABLED.with(PointFlags::SWITCH);
    assert_eq!(places(&yard, id, switches), [(100, -1.0)]);
    assert!(yard.driver(id).flags.switch_found);
    assert_eq!(yard.driver(id).speeds.switch_clear.round(), 130.0 + 28.0);
    let last = |yard: &Yard| yard.driver(id).table.points.last().expect("there").track();
    assert_eq!(last(&yard), yard.network.find("main"));
    let sw = yard.network.find("sw").expect("there");
    yard.network.throw(sw, 1, 0.0, 0.0, &mut Vec::new());
    yard.look(id);
    assert_eq!(last(&yard), yard.network.find("side"));
    assert!(
        places(&yard, id, PointFlags::TRACK).contains(&(130, 20.0)),
        "{:?}",
        yard.driver(id).table.points
    );
    // past the points it goes on by its own way whatever the switch does under it
    yard.go(id, 112.0);
    yard.network.throw(sw, 0, 0.0, 0.0, &mut Vec::new());
    yard.look(id);
    assert_eq!(last(&yard), yard.network.find("side"));
}

#[test]
fn the_end_of_the_rails_is_a_stop_and_that_of_a_road_a_slow_place() {
    let mut yard = Yard::new(&track("a", 0.0, 600.0, ""));
    let id = yard.train("t", "a", 100.0, 1, COMPUTER);
    runs(&mut yard, id, Orders::SHUNT);
    yard.think(id);
    let speeds = &yard.driver(id).speeds;
    assert_eq!((speeds.next, speeds.distance.round()), (0.0, 500.0));
    let mut yard = Yard::new(&road("r", 0.0, 600.0, ""));
    let car = yard.put("car", "r", 100.0, |fiz| {
        fiz.body.category = rsz_vehicle_def::fiz::Category::Road
    });
    yard.man(car, COMPUTER);
    runs(&mut yard, car, Orders::OBEY_TRAIN);
    yard.look(car);
    let ends = PointFlags::ENABLED.with(PointFlags::TRACK_END);
    assert_eq!(
        places(&yard, car, ends)
            .iter()
            .map(|end| end.1)
            .collect::<Vec<_>>(),
        [20.0]
    );
}

#[test]
fn the_speed_of_the_line_rises_for_the_rear_and_falls_for_the_head() {
    let text = sign("w60", 400.0, "RoadVelocity 60 0")
        + &sign("w90", 700.0, "RoadVelocity 90 0")
        + &track("a", 0.0, 500.0, "event2 w60")
        + &onward("b", 500.0, "event2 w90");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 200.0, 5, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.with(id, |driver, _| driver.speeds.road = 80.0);
    let think = |yard: &mut Yard| yard.think(id);
    think(&mut yard);
    assert_eq!(yard.driver(id).speeds.road, 80.0);
    yard.go_with(id, 206.0, think);
    assert_eq!(yard.driver(id).speeds.road, 60.0, "from the head on");
    yard.go_with(id, 300.0, think);
    assert_eq!(
        yard.driver(id).speeds.road,
        60.0,
        "the higher one waits for the rear"
    );
    yard.go_with(id, 72.0, think);
    assert_eq!(yard.driver(id).speeds.road, 90.0);
    let signs = PointFlags::ENABLED.with(PointFlags::ROAD_SPEED);
    assert_eq!(places(&yard, id, signs), [], "both are done with");
}

#[test]
fn a_limit_for_a_stretch_ends_by_its_length() {
    let text = sign("w9", 400.0, "SectionVelocity 30 200") + &onward("a", 0.0, "event2 w9");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 300.0, 2, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    let think = |yard: &mut Yard| yard.think(id);
    think(&mut yard);
    assert_eq!(
        (yard.driver(id).speeds.limit_last, yard.driver(id).speeds.next),
        (-1.0, 30.0)
    );
    yard.go_with(id, 106.0, think);
    assert_eq!(yard.driver(id).speeds.limit_last, 30.0);
    yard.go_with(id, 215.0, think);
    assert_eq!(yard.driver(id).speeds.limit_last, 30.0, "the rear is on it");
    yard.go_with(id, 20.0, think);
    assert_eq!(yard.driver(id).speeds.limit_last, -1.0);
}

#[test]
fn a_limit_at_a_point_holds_past_its_sign_and_past_a_new_table() {
    let text = sign("osp", 400.0, "PointVelocity 20 150") + &onward("a", 0.0, "event2 osp");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 300.0, 2, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    let think = |yard: &mut Yard| yard.think(id);
    think(&mut yard);
    assert_eq!(
        (
            yard.driver(id).speeds.next,
            yard.driver(id).speeds.distance.round()
        ),
        (20.0, 250.0)
    );
    yard.go_with(id, 130.0, think);
    let kept = |yard: &Yard| {
        yard.driver(id)
            .point_limits
            .limits
            .iter()
            .map(|limit| limit.distance.round())
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(&yard), [120.0]);
    yard.with(id, |driver, _| driver.table.clear());
    think(&mut yard);
    assert_eq!(
        kept(&yard),
        [120.0],
        "once, though the sign is found anew under the train"
    );
    assert_eq!(
        (
            yard.driver(id).speeds.next,
            yard.driver(id).speeds.distance.round()
        ),
        (20.0, 120.0)
    );
    yard.go_with(id, 125.0, think);
    assert_eq!(kept(&yard), [0.0; 0], "the head is past the point");
}

#[test]
fn the_end_of_the_area_of_a_signal_ends_its_speed() {
    let text = signal("s1", 298.0, "SetVelocity 40 40")
        + &sign("area", 600.0, "SignalAreaEnd 0 0")
        + &track("a", 0.0, 300.0, "event2 s1_read")
        + &onward("b", 300.0, "event2 area");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 280.0, 4, COMPUTER);
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    // a signal farther on, so that the way isn't clear for another reason
    let think = |yard: &mut Yard| {
        yard.with(id, |driver, _| driver.flags.switch_found = true);
        yard.think(id);
    };
    think(&mut yard);
    yard.go(id, 30.0);
    yard.with(id, |driver, scene| {
        driver.read_table(scene);
        assert_eq!(driver.speeds.area_end.round(), 290.0 + 56.0);
        driver.speeds.signal_last = 40.0;
    });
    yard.go(id, 340.0);
    yard.with(id, |driver, scene| {
        driver.speeds.signal_last = 40.0;
        driver
            .table
            .points
            .iter_mut()
            .for_each(|point| point.come_nearer(0.0));
        driver.read_table(scene);
        assert_eq!(
            (driver.speeds.signal_last, driver.speeds.area_end.round()),
            (-1.0, 6.0)
        );
    });
    yard.go(id, 12.0);
    yard.with(id, |driver, scene| {
        driver.read_table(scene);
        assert!(
            !driver
                .table
                .points
                .iter()
                .any(|point| point.flags.any(PointFlags::AREA_END)),
            "it is done with"
        );
    });
}

/// A station 500 m on, with a platform on the left 200 m long; the stop point is at its end.
fn station(person: bool, ware: &str) -> (Yard, VehicleId) {
    let text = sign("w4", 600.0, "PassengerStopPoint:Dębowo 0 201") + &onward("a", 0.0, "event2 w4");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 50.0, 3, person);
    if ware == "@" {
        // a unit, driven from either end
        let train: Vec<_> = yard.vehicles.ids();
        yard.vehicles
            .fleet_mut()
            .join_line(&train, Couplings::COUPLER.with(Couplings::CONTROL));
        yard.with(id, |driver, scene| driver.check_vehicles(scene, Orders::WAIT));
    }
    let timetable = Timetable {
        train: "os_1".into(),
        stops: vec![
            stop("Zakole", None, (9, 50.0), ""),
            stop("Debowo", Some((10, 5.0)), (10, 7.0), ware),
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
        // past the preparing of the engine
        driver.assignment.list.go_to(2);
        driver.flags.stop_here = false;
    });
    yard.told();
    (yard, id)
}

fn visits(told: &[Told]) -> Vec<(StationVisit, String)> {
    let visit = |told: &Told| match told {
        Told::Station(visit) => Some((visit.kind, visit.station.clone())),
        _ => None,
    };
    told.iter().filter_map(visit).collect()
}

fn said(told: &[Told]) -> Vec<(Announcement, String)> {
    let said = |told: &Told| match told {
        Told::Announcement { what, station, .. } => Some((*what, station.clone())),
        _ => None,
    };
    told.iter().filter_map(said).collect()
}

#[test]
fn a_train_stops_at_its_station_and_leaves_by_the_timetable() {
    let (mut yard, id) = station(COMPUTER, "");
    yard.tables.call = None;
    yard.think(id);
    let think = |yard: &mut Yard| yard.think(id);
    // 42 m of train and a platform of 201 m, the middle asked for: the head is to stop up to the end
    let wanted = yard.driver(id).stop_ahead().expect("in sight").distance;
    yard.go_with(id, wanted - 2.0, think);
    assert_eq!(yard.driver(id).speeds.next, 0.0);
    assert!(yard.driver(id).speeds.next_is_stop);
    think(&mut yard);
    let told = yard.told();
    assert_eq!(visits(&told), [(StationVisit::Stopped, "Debowo".into())]);
    assert_eq!(
        said(&told),
        [
            (Announcement::Approaching, "Debowo".into()),
            (Announcement::Current, "Debowo".into())
        ]
    );
    let driver = yard.driver(id);
    assert!(driver.service.at_stop && !driver.flags.late);
    assert_eq!(driver.speeds.desired, 0.0);
    assert!(
        driver.service.platforms.left && !driver.service.platforms.right,
        "the last figure of its length: 1"
    );
    assert!(yard.driver(id).stop_ahead().is_some());
    // until its time
    yard.clock = Clock {
        hour: 10,
        minute: 6,
        second: 59.0,
    };
    think(&mut yard);
    assert_eq!(yard.told(), []);
    assert!(yard.driver(id).service.at_stop);
    yard.clock = Clock {
        hour: 10,
        minute: 7,
        second: 0.0,
    };
    think(&mut yard);
    assert_eq!(visits(&yard.told()), [(StationVisit::Ready, "Debowo".into())]);
    let driver = yard.driver(id);
    assert!(!driver.service.at_stop && driver.stop_ahead().is_none());
    assert_eq!(
        (driver.service.next_stop.as_str(), driver.service.run.index),
        ("Lasek", 3)
    );
    // the next one is said once the platform is behind
    let update = |yard: &mut Yard| yard.with(id, |driver, scene| driver.update_next_stop(scene));
    yard.go_with(id, 100.0, |_| {});
    update(&mut yard);
    let told = yard.told();
    assert_eq!(said(&told), [(Announcement::Next, "Lasek".into())]);
    assert_eq!(yard.driver(id).service.run.shown_from, 3);
}

/// A train at its stop, a little after its time, which a person serves as its conductor.
fn with_conductor(person: bool, signal: Option<usize>) -> (Yard, VehicleId) {
    let (mut yard, id) = station(person, "");
    yard.think(id);
    let wanted = yard.driver(id).stop_ahead().expect("in sight").distance;
    yard.go_with(id, wanted - 2.0, |yard| yard.think(id));
    yard.think(id);
    yard.told();
    let conductor = Conductor {
        player: PlayerId(3),
        vehicle: id,
        signal,
    };
    yard.with(id, |driver, _| driver.conductor = Some(conductor));
    yard.clock = Clock {
        hour: 10,
        minute: 9,
        second: 0.0,
    };
    (yard, id)
}

#[test]
fn a_train_with_a_person_as_its_conductor_waits_for_their_signal() {
    // that of the stop before doesn't count
    let (mut yard, id) = with_conductor(COMPUTER, Some(1));
    for _ in 0..5 {
        yard.think(id);
    }
    assert_eq!(visits(&yard.told()), []);
    let driver = yard.driver(id);
    assert!(driver.waits_for_conductor() && driver.service.at_stop);
    assert_eq!(driver.speeds.desired, 0.0);
    let row = driver.service.run.index;
    yard.with(id, |driver, _| {
        if let Some(own) = &mut driver.conductor {
            own.signal = Some(row);
        }
    });
    yard.think(id);
    let told = yard.told();
    assert_eq!(visits(&told), [(StationVisit::Ready, "Debowo".into())]);
    assert!(!yard.driver(id).waits_for_conductor());
    assert!(yard.driver(id).stop_ahead().is_none());
}

#[test]
fn a_person_who_drives_is_reminded_of_the_conductor() {
    let (mut yard, id) = with_conductor(PERSON, None);
    yard.think(id);
    // the timetable goes on: nobody has to wait for somebody who sleeps
    assert_eq!(visits(&yard.told()), [(StationVisit::Ready, "Debowo".into())]);
    assert!(yard.driver(id).hints.has(Hint::WaitConductor));
    let row = yard.driver(id).service.run.index - 1;
    yard.with(id, |driver, scene| {
        driver.update_hints(scene);
        assert!(driver.hints.has(Hint::WaitConductor));
        if let Some(own) = &mut driver.conductor {
            own.signal = Some(row);
        }
        driver.update_hints(scene);
    });
    assert!(!yard.driver(id).hints.has(Hint::WaitConductor));
}

#[test]
fn a_person_who_runs_through_a_stop_has_missed_it() {
    let (mut yard, id) = station(PERSON, "");
    yard.think(id);
    yard.go_with(id, 920.0, |yard| yard.think(id));
    assert_eq!(visits(&yard.told()), [(StationVisit::Missed, "Debowo".into())]);
    assert_eq!(yard.driver(id).service.next_stop, "Debowo");
}

#[test]
fn a_multiple_unit_turns_round_where_its_timetable_says() {
    let (mut yard, id) = station(COMPUTER, "@");
    assert!(yard.driver(id).flags.push_pull);
    yard.think(id);
    let wanted = yard.driver(id).stop_ahead().expect("in sight").distance;
    yard.go_with(id, wanted - 2.0, |yard| yard.think(id));
    yard.think(id);
    let list = &yard.driver(id).assignment.list;
    assert_eq!(list.current(), Orders::CHANGE_DIRECTION, "{:?}", list.all());
    assert_eq!(list.following(), Orders::OBEY_TRAIN);
    assert!(yard.driver(id).flags.stop_here);
    assert_eq!(yard.driver(id).assignment.wanted_direction, -1);
}

#[test]
fn a_stop_point_of_another_station_moves_the_timetable_there() {
    let text = sign("w4", 300.0, "PassengerStopPoint:Lasek 0 0") + &onward("a", 0.0, "event2 w4");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 50.0, 1, COMPUTER);
    yard.with(id, |driver, _| {
        driver.service.run = crate::service::Run::new(Timetable {
            stops: vec![
                stop("Zakole", None, (9, 50.0), ""),
                stop("Lasek", Some((10, 20.0)), (10, 20.0), ""),
            ],
            ..Timetable::default()
        });
        driver.service.next_stop = "Zakole".into();
    });
    runs(&mut yard, id, Orders::OBEY_TRAIN);
    yard.think(id);
    assert_eq!(
        (
            yard.driver(id).service.next_stop.as_str(),
            yard.driver(id).service.run.index
        ),
        ("Lasek", 2)
    );
}

#[test]
fn a_command_in_a_cell_is_taken_once_the_train_stands_before_it() {
    // the event of a cell is read ahead only if it is a signal as the scenery is loaded
    let text = signal("order", 298.0, "ShuntVelocity 0 0") + &track("a", 0.0, 2000.0, "event2 order_read");
    let mut yard = Yard::new(&text);
    yard.write("order", "Shunt", [0.0, 0.0]);
    let id = yard.train("t", "a", 100.0, 3, COMPUTER);
    runs(&mut yard, id, Orders::SHUNT);
    yard.think(id);
    assert_eq!(yard.driver(id).speeds.next, 0.0, "it stops there");
    assert_eq!(yard.driver(id).assignment.list.current(), Orders::SHUNT);
    yard.go(id, 188.0);
    yard.think(id);
    let assignment = &yard.driver(id).assignment;
    assert_eq!(
        (assignment.list.current(), assignment.keep_vehicles),
        (Orders::DISCONNECT, Some(0))
    );
    let cell = yard.events.program().event("order_read").expect("there");
    assert!(!yard.events.sign(cell).expect("there").to_take);
}

#[test]
fn purging_and_sorting_keep_the_signals_found() {
    let sign = |event: u32| SignId::Event(EventId(event));
    let at = |distance: f64, event: u32| SpeedPoint {
        source: Some(Source::Event(sign(event))),
        distance,
        flags: PointFlags::ENABLED.with(PointFlags::EVENT),
        ..SpeedPoint::default()
    };
    let mut table = SpeedTable {
        points: vec![at(50.0, 1), at(-5.0, 2), at(20.0, 3), at(10.0, 4)],
        next_signal: Some(2),
        next_stop_signal: Some(0),
        ..SpeedTable::default()
    };
    table.sort();
    let order = |table: &SpeedTable| {
        table
            .points
            .iter()
            .filter_map(SpeedPoint::event)
            .collect::<Vec<_>>()
    };
    // the last one stays where it is
    assert_eq!(order(&table), [2, 3, 1, 4].map(sign));
    assert_eq!((table.next_signal, table.next_stop_signal), (Some(1), Some(2)));
    table.points[0].drop_flags();
    table.points[2].drop_flags();
    table.purge();
    assert_eq!(order(&table), [3, 4].map(sign));
    assert_eq!((table.next_signal, table.next_stop_signal), (Some(0), None));
    assert!(!table.lacks(sign(3), 60.0) && table.lacks(sign(3), 121.0) && table.lacks(sign(9), 0.0));
}

#[test]
fn a_magnet_works_under_the_vehicle_of_the_driver() {
    // the magnet of the vehicle he drives is 5 m behind its front, and he pushes two vehicles of 14 m
    let text = sign("shp", 300.0, "CabSignal 0 0") + &onward("a", 0.0, "event2 shp");
    for (driven, works, over) in [(0, 5.0, 6.0), (2, 33.0, 34.0)] {
        let mut yard = Yard::new(&text);
        let train: Vec<_> = (0..3)
            .map(|number| {
                yard.put(
                    &format!("v{number}"),
                    "a",
                    295.0 - 14.0 * f64::from(number),
                    |fiz| {
                        fiz.control.security.magnet_location = 5.0;
                    },
                )
            })
            .collect();
        yard.couple(&train);
        let id = train[driven];
        yard.man(id, COMPUTER);
        runs(&mut yard, id, Orders::OBEY_TRAIN);
        yard.look(id);
        let known = |yard: &mut Yard, ahead: f64| {
            yard.with(id, |driver, scene| {
                for point in &mut driver.table.points {
                    if point.event().is_some() {
                        point.distance = ahead;
                    }
                }
                driver.read_table(scene);
                driver
                    .table
                    .points
                    .iter()
                    .any(|point| point.event().is_some() && point.flags.any(PointFlags::ENABLED))
            })
        };
        assert!(known(&mut yard, 2.0), "ahead");
        assert!(known(&mut yard, -works - 0.5), "right under it");
        assert!(!known(&mut yard, -over - 0.1), "{driven}: done");
    }
}

#[test]
fn a_car_turns_a_corner_by_its_radius() {
    let text = "node -1 0 cross track cross 20 6 0.5 25 20 0 flat unvis
        0 0 0 0 0 0 5.5 0 0 -5.5 0 0 20 0 0
        -10 0 10 0 5.5 0 0 -5.5 0 0 10 0 10 0 0 endtrack\n";
    let yard = Yard::new(text);
    let crossing = yard.network.find("cross").expect("there");
    let speed = |route: i8| {
        let flags = PointFlags::ENABLED.with(PointFlags::TRACK);
        let mut point = SpeedPoint::of_track(&yard.network, Some(crossing), 50.0, flags);
        point.route = route;
        assert!(!point.update(&yard.network, |_| None));
        point.velocity
    };
    assert_eq!([speed(0), speed(1)], [-1.0, -1.0], "none picked, and straight on");
    // straight on across the main road, or from its other end
    assert_eq!([speed(2), speed(-1)], [30.0, 30.0]);
    // a corner with a radius of 10 m
    for route in [3, 4, 5, 6, -3] {
        assert!((15.0..20.0).contains(&speed(route)), "{route}: {}", speed(route));
    }
}
