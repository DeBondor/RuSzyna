// SPDX-License-Identifier: MPL-2.0
//! Signals beside crossings of roads, on the roads of the original's cases `golf_td_signal_*_crossroads`: a crossing of four
//! roads 12 m across, 200 m on.

use rsz_core::VehicleId;

use crate::orders::Orders;
use crate::testing::Yard;

/// A road along +x or +z, between two points.
fn lane(name: &str, from: [f64; 2], to: [f64; 2], more: &str) -> String {
    format!(
        "node -1 0 {name} track road 0 8 0.15 25 20 0 flat unvis
         {} 0 {} 0 0 0 0 0 0 0 {} 0 {} 0 0 {more} endtrack\n",
        from[0], from[1], to[0], to[1]
    )
}

/// The crossing with its roads, and a signal at stop at a place, which the event of one of the roads reads.
fn crossroads(signal: [f64; 2], read_by: &str) -> String {
    // the road straight on is in two, the second one near enough to look back from it over the crossing
    let first = if read_by == "b2" { 10.0 } else { 100.0 };
    let reads = |road: &str| if road == read_by { "event2 s_read" } else { "" };
    let crossing = "node -1 0 cross track cross 0 8 0.15 25 20 0 flat unvis
        200 0 0 0 4 0 0 -4 0 0 212 0 0 0 0
        206 0 -6 0 0 0 4 0 0 -4 206 0 6 0 0 endtrack\n";
    format!(
        "node -1 0 s memcell {} 0 {} SetVelocity 0 0 none endmemcell
         event s_read getvalues 0 s endevent\n",
        signal[0], signal[1]
    ) + &lane("a", [0.0, 0.0], [200.0, 0.0], reads("a"))
        + crossing
        + &lane("b", [212.0, 0.0], [212.0 + first, 0.0], "")
        + &lane("b2", [212.0 + first, 0.0], [500.0, 0.0], reads("b2"))
        + &lane("c", [206.0, -100.0], [206.0, -6.0], "")
        + &lane("d", [206.0, 6.0], [206.0, 100.0], "")
}

/// How far ahead a car at an offset of a road takes the signal to be.
fn sees(signal: [f64; 2], road: &str, offset: f64) -> f64 {
    let mut yard = Yard::new(&crossroads(signal, road));
    let car: VehicleId = yard.put("car", road, offset, |fiz| {
        fiz.body.category = rsz_vehicle_def::fiz::Category::Road
    });
    yard.man(car, false);
    yard.with(car, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
    });
    yard.look(car);
    let points = &yard.driver(car).table.points;
    let signal = points.iter().find(|point| point.event().is_some());
    signal.expect("it is read").distance
}

#[track_caller]
fn is_near(found: f64, expected: f64) {
    // the search goes in steps of a metre
    assert!((found - expected).abs() < 1.5, "{found}, not {expected}");
}

#[test]
fn a_signal_past_the_crossing_is_as_far_as_it_is() {
    // on the road straight on, 38 m past the crossing: REF counted to the crossing only, 50 m short
    is_near(sees([250.0, 0.0], "a", 20.0), 230.0);
    // and on one to the side, over the crossing as the crow flies
    let across = (6.0_f64 * 6.0 + 6.0 * 6.0).sqrt();
    is_near(sees([210.0, 40.0], "a", 20.0), 180.0 + across + 34.0);
}

#[test]
fn a_signal_behind_him_before_the_crossing_stays_behind() {
    // 60 m before the crossing, and he is 30 m past it: the way across counts backwards too
    is_near(sees([140.0, 0.0], "b2", 20.0), -102.0);
}

#[test]
fn a_signal_at_the_corner_before_the_crossing_stays_before_it() {
    is_near(sees([200.0, 9.0], "a", 20.0), 180.0);
    // beside none of the roads
    is_near(sees([230.0, 40.0], "a", 20.0), 180.0);
}
