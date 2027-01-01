// SPDX-License-Identifier: MPL-2.0
//! The end of the rails ahead: what the driver makes for, with the numbers of the original's `test_speed_target.cpp`.

use rsz_core::TrackId;

use crate::orders::Orders;
use crate::state::{LimitEnd, Speeds};
use crate::table::{PointFlags, SpeedPoint};
use crate::testing::{Yard, onward, sign, track};

/// What a driver likes with nothing in the way.
const PREFERRED: f64 = 0.5;

fn braking_to_stop(speed: f64, distance: f64) -> f64 {
    -speed * speed / (25.92 * distance)
}

/// A place of the table made by hand: a track so far ahead, so long, with a speed, or a stop for passengers.
#[derive(Clone, Copy)]
enum Place {
    Track(f64, f64, f64),
    /// The last track, with nothing past it.
    Last(f64, f64, f64),
}

/// What he makes of these places at a speed, with a train 100 m long.
fn go_through(places: &[Place], speed: f64) -> Speeds {
    let text: String = (places.iter().enumerate())
        .map(|(index, place)| {
            let (Place::Track(_, length, _) | Place::Last(_, length, _)) = *place;
            let start = 1000.0 * index as f64;
            track(&format!("t{index}"), start, start + length, "")
        })
        .collect();
    let mut yard = Yard::new(&(text + &onward("home", 10_000.0, "")));
    let id = yard.train("t", "home", 500.0, 1, false);
    let body = &mut (yard.vehicles.fleet_mut().vehicle_mut(id).expect("there"))
        .state
        .body;
    (body.velocity, body.speed) = (speed / 3.6, speed);
    yard.look(id);
    yard.with(id, |driver, scene| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        driver.table.clear();
        for (index, place) in places.iter().enumerate() {
            let (Place::Track(distance, _, velocity) | Place::Last(distance, _, velocity)) = *place;
            let id = TrackId(index as u32);
            let mut flags = PointFlags::ENABLED;
            if distance < 0.0 {
                flags = flags.with(PointFlags::ELAPSED);
            }
            let mut point = SpeedPoint::of_track(scene.around.network, Some(id), distance, flags);
            point.velocity = velocity;
            driver.table.points.push(point);
            if let Place::Last(..) = place {
                let end = SpeedPoint::rails_end(scene.around.network, id, distance, false);
                driver.table.points.push(end);
            }
        }
        driver.train.length = 100.0;
        driver.margins.nearest = 8.0;
        // 0.5 m/s² of the brakes
        driver.braking.distance = speed * speed / 25.92 / 0.5;
        driver.speeds = Speeds {
            desired: 100.0,
            distance: 1000.0,
            next: -1.0,
            acceleration: PREFERRED,
            preferred_acceleration: PREFERRED,
            limit_end: LimitEnd {
                velocity: 100.0,
                distance: -1.0,
            },
            ..Speeds::default()
        };
        driver.read_table(scene);
        driver.speeds
    })
}

#[track_caller]
fn makes_for(speeds: &Speeds, velocity: f64, distance: f64, acceleration: f64) {
    assert_eq!(speeds.next, velocity);
    assert!((speeds.distance - distance).abs() < 1e-6, "{}", speeds.distance);
    assert!(
        (speeds.acceleration - acceleration).abs() < 1e-6,
        "{}",
        speeds.acceleration
    );
}

#[test]
fn a_running_train_makes_for_a_stop_at_the_end() {
    let before = go_through(&[Place::Last(150.0, 250.0, -1.0)], 60.0);
    makes_for(&before, 0.0, 400.0, braking_to_stop(60.0, 400.0));
    assert_eq!(before.desired, 100.0);
    let on_it = go_through(&[Place::Last(-150.0, 250.0, -1.0)], 60.0);
    makes_for(&on_it, 0.0, 100.0, braking_to_stop(60.0, 100.0));
    assert_eq!(on_it.desired, 100.0);
}

#[test]
fn the_speed_of_the_last_track_holds_and_the_train_stops_at_its_end() {
    let speeds = go_through(&[Place::Last(-150.0, 250.0, 40.0)], 40.0);
    makes_for(&speeds, 0.0, 100.0, braking_to_stop(40.0, 100.0));
    assert_eq!(speeds.desired, 40.0);
    // close to the end it is to stand
    assert_eq!(go_through(&[Place::Last(-245.0, 250.0, 40.0)], 5.0).desired, 0.0);
    assert_eq!(go_through(&[Place::Last(-240.0, 250.0, 40.0)], 5.0).desired, 40.0);
}

#[test]
fn a_standing_train_sees_the_end_and_isnt_held_by_it_from_afar() {
    let speeds = go_through(&[Place::Last(8.0, 216.0, -1.0)], 0.0);
    makes_for(&speeds, 0.0, 224.0, 0.0);
    assert_eq!(speeds.desired, 100.0);
}

#[test]
fn a_lower_speed_close_ahead_comes_before_the_end() {
    let braking = (40.0 * 40.0 - 80.0 * 80.0) / (25.92 * 100.0);
    let of_the_last = go_through(&[Place::Last(100.0, 900.0, 40.0)], 80.0);
    makes_for(&of_the_last, 40.0, 100.0, braking);
    // the last track has no speed of its own, and used to take the place of the limit with that
    let before_it = [Place::Track(100.0, 200.0, 40.0), Place::Last(300.0, 600.0, -1.0)];
    makes_for(&go_through(&before_it, 80.0), 40.0, 100.0, braking);
}

#[test]
fn at_a_closed_last_track_the_train_stops_before_it() {
    // it used to make for its end from afar
    let afar = go_through(&[Place::Last(700.0, 200.0, 0.0)], 40.0);
    makes_for(&afar, 0.0, 700.0, PREFERRED);
    let near = go_through(&[Place::Last(100.0, 200.0, 0.0)], 40.0);
    assert_eq!((near.next, near.distance), (0.0, 100.0));
    assert!(near.acceleration < PREFERRED);
}

#[test]
fn a_limit_in_force_up_to_the_end_reaches_there() {
    // a track without a limit is behind, so the limit doesn't go on beyond what he sees
    let places = [
        Place::Track(-400.0, 250.0, -1.0),
        Place::Last(-150.0, 250.0, 40.0),
    ];
    let speeds = go_through(&places, 40.0);
    assert!(
        (speeds.limit_end.distance - 200.0).abs() < 1e-6,
        "{}",
        speeds.limit_end.distance
    );
}

#[test]
fn a_stop_before_the_end_comes_first() {
    let text = sign("osp", 400.0, "SectionVelocity 0 200") + &track("a", 0.0, 600.0, "event2 osp");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 200.0, 1, false);
    yard.with(id, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        driver.flags.stop_here = false;
        driver.speeds.signal = -1.0;
    });
    yard.think(id);
    let speeds = &yard.driver(id).speeds;
    assert_eq!((speeds.next, speeds.distance.round()), (0.0, 200.0));
}

#[test]
fn the_end_has_a_place_of_its_own_and_goes_with_it() {
    // the switch leads nowhere by its second way
    let switch = "node -1 0 sw track switch 30 1.435 0.15 25 20 0 flat unvis
        0 0 200 0 0 0 0 0 0 0 0 0 230 0 0
        0 0 200 0 0 0 10 1.5 0 -10 3 0 230 0 190 endtrack\n";
    let text = track("a", 0.0, 200.0, "") + switch + &track("last", 230.0, 600.0, "velocity 40");
    let mut yard = Yard::new(&text);
    let id = yard.train("t", "a", 100.0, 1, false);
    yard.with(id, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::SHUNT);
    });
    let ends = |yard: &Yard| {
        let points = yard.driver(id).table.points.iter();
        points
            .filter(|point| point.is_rails_end())
            .map(|end| (end.distance.round(), end.beyond.round(), end.position.z.round()))
            .collect::<Vec<_>>()
    };
    yard.look(id);
    assert_eq!(ends(&yard), [(130.0, 370.0, 600.0)]);
    // the last track keeps its speed beside it
    let last = yard.network.find("last");
    let points = yard.driver(id).table.points.iter();
    let kept: Vec<_> = points
        .filter(|point| point.track() == last && !point.is_rails_end())
        .map(|point| point.velocity)
        .collect();
    assert_eq!(kept, [40.0]);
    // looked at again there is still one, and the switch thrown there is another
    yard.look(id);
    assert_eq!(ends(&yard).len(), 1);
    let sw = yard.network.find("sw").expect("there");
    yard.network.throw(sw, 1, 0.0, 0.0, &mut Vec::new());
    yard.look(id);
    assert_eq!(ends(&yard).iter().map(|end| end.0).collect::<Vec<_>>(), [100.0]);
    yard.network.throw(sw, 0, 0.0, 0.0, &mut Vec::new());
    yard.look(id);
    assert_eq!(ends(&yard), [(130.0, 370.0, 600.0)]);
}
