// SPDX-License-Identifier: MPL-2.0
//! The roads of newer sceneries: what is ordered at the end of a lane holds a car as a signal holds a train.

use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use rsz_track::Over;
use rsz_track::road::{RoadVehicle, Vehicles};
use rsz_vehicle_def::fiz::Category;

use crate::command::SignKind;
use crate::orders::Orders;
use crate::scene::SignId;
use crate::testing::Yard;

/// A train near the crossing, or none.
struct Rails(Option<DVec3>);

impl Vehicles for Rails {
    fn vehicle(&self, _: VehicleId) -> Option<RoadVehicle> {
        Some(RoadVehicle {
            position: self.0?,
            velocity: 0.0,
            length: 14.0,
            ..RoadVehicle::default()
        })
    }
    fn way_over(&self, _: VehicleId, _: TrackId) -> Option<Over> {
        None
    }
}

/// A road of 300 m along +z in two pieces, with rails over it at 150 m, and a car on its way to them.
fn yard() -> (Yard, VehicleId) {
    let text = "node -1 0 rails track normal 600 1.435 0.15 25 20 0 flat unvis
         -300 0 150 0 0 0 0 0 0 0 300 0 150 0 0 endtrack
         node -1 0 a road 0 0 0 0 0 0 0 0 0 0 0 0 100 0 0 endroad
         node -1 0 b road 0 0 100 0 0 0 0 0 0 0 0 0 300 0 0 endroad
         node -1 0 gate crossing 0.5 0 150 warning 800 clearance 8 endcrossing\n";
    let mut yard = Yard::new(text);
    let car = yard.put("car", "a:f1", 40.0, |fiz| {
        fiz.body.category = Category::Road;
        fiz.body.empty_mass = 1500.0;
        fiz.body.rotating_mass = 100.0;
        (fiz.body.length, fiz.body.width, fiz.body.height) = (4.5, 1.8, 1.5);
        (fiz.wheels.axles, fiz.wheels.bogie_distance) = (2, 2.6);
        (fiz.wheels.diameter, fiz.wheels.inertia) = (0.6, 10.0);
    });
    yard.man(car, false);
    yard.with(car, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        driver.flags.stop_here = false;
    });
    (yard, car)
}

fn watch(yard: &mut Yard, train: Option<DVec3>) {
    if train.is_some() && yard.vehicles.find("train").is_none() {
        yard.put("train", "rails", 307.0, |_| {});
    }
    let (roads, network) = (&yard.roads, &yard.network);
    roads.update(&mut yard.traffic, network, &Rails(train), 5.0, &mut Vec::new());
}

#[test]
fn a_closed_crossing_holds_a_car_and_an_open_one_lets_it_go() {
    let (mut yard, car) = yard();
    watch(&mut yard, None);
    yard.think(car);
    // the first thing ahead is to turn round at the end of the road
    let speeds = &yard.driver(car).speeds;
    assert_eq!((speeds.next, speeds.distance.round()), (10.0, 260.0));
    watch(&mut yard, Some(DVec3::new(0.0, 0.0, 150.0)));
    yard.think(car);
    let driver = yard.driver(car);
    // the stop is 8 m before the rails, the car 40 m from the start
    let orders = driver.table.points.iter();
    let order = orders
        .filter_map(|point| Some((point.event()?, point.distance)))
        .find(|(sign, _)| matches!(sign, SignId::Road(..)))
        .expect("he sees it");
    assert!((order.1 - 102.0).abs() < 1.0, "{order:?}");
    assert_eq!(driver.speeds.next, 0.0, "{:?}", driver.speeds);
    assert!((driver.speeds.distance - 102.0).abs() < 1.0);
    let kind = yard.act(|around, _| {
        around
            .signs
            .read(order.0)
            .map(|reading| (reading.kind, reading.of_road))
    });
    assert_eq!(kind, Some((SignKind::SetVelocity, true)));
}

#[test]
fn a_bus_held_in_a_bay_stands_until_it_is_no_longer_told_to() {
    let (mut yard, bus) = yard();
    watch(&mut yard, None);
    yard.think(bus);
    assert!(
        yard.driver(bus).speeds.desired > 0.0,
        "{:?}",
        yard.driver(bus).speeds
    );
    yard.with(bus, |driver, _| driver.hold_at_bus_stop());
    yard.think(bus);
    assert_eq!(yard.driver(bus).speeds.desired, 0.0);
    yard.with(bus, |driver, _| driver.timers.elapsed += 1.1);
    yard.think(bus);
    assert!(yard.driver(bus).speeds.desired > 0.0);
}
