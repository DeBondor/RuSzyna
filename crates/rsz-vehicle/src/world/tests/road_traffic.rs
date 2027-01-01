// SPDX-License-Identifier: MPL-2.0
//! Cars of a spawn point on a road, put there by turns and taken off again.

use std::sync::Arc;

use rsz_core::MemCellId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Item, Node};
use rsz_text::Diagnostics;
use rsz_track::road::{RoadEffect, RoadPlan, Roads, Traffic, Vehicles};
use rsz_track::{Network, NoNames, Over, Wires};
use rsz_vehicle_def::fiz::{Category, Couplings};

use super::*;
use crate::world::placing::Seat;

fn other(layout: &mut Layout, kind: &str, name: &str, text: &str) {
    layout.item(Item::Other {
        kind: kind.into(),
        node: Node {
            name: Some(name.into()),
            ..Node::default()
        },
        place: Default::default(),
        words: text.split_whitespace().map(str::to_owned).collect(),
    });
}

fn car() -> Arc<Stock> {
    stock_with(|fiz| {
        fiz.body.category = Category::Road;
        (fiz.body.length, fiz.body.width) = (5.0, 1.8);
        (fiz.wheels.bogie_distance, fiz.wheels.bogie_axle_distance) = (0.0, 3.0);
    })
}

/// A road of 400 m along +z with a lane this way only, from a spawn point to where the cars go.
fn street() -> (Scene, Roads) {
    let mut layout = Layout::default();
    other(
        &mut layout,
        "road",
        "street",
        "0 0 0 0 0 0 0 0 0 0 0 0 400 0 0 lanes 1 0",
    );
    let car = "node -1 0 none dynamic cars red small none 0 headdriver 50 0 enddynamic";
    let spawn = format!("0 0 1 interval 10 variation 0 velocity 36 count 2 {car}");
    other(&mut layout, "spawn", "start", &spawn);
    other(&mut layout, "despawn", "end", "0 0 390 radius 3");
    let told = Diagnostics::default();
    let plan = RoadPlan::read(&layout.entries, &told);
    let tracks = rsz_track::Settings::default();
    let (network, roads) = Network::with_roads(&layout.entries, &plan, &NoNames, tracks, &told);
    assert!(told.is_empty(), "{:?}", told.list());
    let mut scene = Scene::new(&Layout::default());
    let physics = rsz_physics::Settings::default();
    scene.world = VehicleWorld::new(&network, physics, Settings::default(), 1);
    scene.wires = Wires::new(&layout.entries, &told);
    scene.network = network;
    (scene, roads)
}

#[test]
fn a_car_on_a_lane_keeps_to_the_middle_of_it() {
    let (mut scene, _) = street();
    let id = scene.put_with("car", "street:f1", 50.0, |placing| {
        placing.stock = car();
        placing.velocity = 36.0;
        placing.seat = Seat::HeadCab;
    });
    assert_eq!(scene.state(id).body.offset_across, 0.0);
    let lane = scene.network.find("street:f1").expect("there");
    let axis = scene.network.placement(lane, 0, 47.5);
    assert!((scene.place(id) - axis.position).length() < 0.01);
}

#[test]
fn cars_of_a_spawn_point_are_put_on_the_road_by_turns() {
    let (mut scene, roads) = street();
    let (mut traffic, wanted) = Traffic::new(&roads, 7);
    assert_eq!(wanted.len(), 2);
    let mut cars = Vec::new();
    for wanted in &wanted {
        let id = scene.put_with(&wanted.name, "street:f1", 6.0, |placing| {
            placing.stock = car();
            placing.velocity = 36.0;
            placing.seat = Seat::HeadCab;
        });
        assert!(traffic.keep(wanted.point, id, 5.0));
        assert!(scene.world.wait_off_road(&mut scene.network, id));
        cars.push(id);
    }
    let cells = |_: MemCellId| None;
    let is_there = |scene: &Scene, id| scene.world.road_users(&cells).vehicle(id).is_some();
    assert!(cars.iter().all(|id| !is_there(&scene, *id)));
    assert_eq!(scene.world.nearest_vehicle(DVec3::ZERO, 100.0), None);
    assert_eq!(scene.world.nearest_end(DVec3::ZERO, 100.0), None);
    assert_eq!(scene.world.on_tracks().count(), 0);

    let (mut put, mut removed) = (Vec::new(), 0);
    let mut effects = Vec::new();
    let mut last = f64::MIN;
    for frame in 0..6000 {
        let time = f64::from(frame) * 0.02;
        let users = scene.world.road_users(&cells);
        roads.update(&mut traffic, &scene.network, &users, 0.02, &mut effects);
        for effect in effects.drain(..) {
            match effect {
                RoadEffect::Put {
                    vehicle,
                    track,
                    distance,
                    velocity,
                } => {
                    assert!(!is_there(&scene, vehicle) && time - last > 9.9);
                    last = time;
                    let velocity = f64::from(velocity);
                    assert!(
                        scene
                            .world
                            .put_on_road(&mut scene.network, vehicle, track, distance, velocity)
                    );
                    let place = scene.place(vehicle);
                    assert!((place.z - distance).abs() < 0.01, "{place}");
                    let seen = scene
                        .world
                        .road_users(&cells)
                        .vehicle(vehicle)
                        .expect("on the road");
                    assert!(seen.on_road && !seen.by_player && seen.length == 5.0);
                    assert_eq!((seen.velocity, seen.position), (10.0, place));
                    put.push(vehicle);
                }
                RoadEffect::Remove { vehicle, .. } => {
                    assert!((384.0..392.0).contains(&scene.place(vehicle).z));
                    assert!(traffic.keeps(vehicle));
                    assert!(scene.world.wait_off_road(&mut scene.network, vehicle));
                    removed += 1;
                }
                RoadEffect::Cell { .. } => panic!("there is no crossing"),
                RoadEffect::HoldBus { .. } | RoadEffect::BusDoors { .. } => panic!("there is no bay"),
            }
        }
        // nobody drives them here
        for id in &cars {
            if is_there(&scene, *id) {
                scene.push(&[*id], 10.0);
            }
        }
        let report = scene.frame();
        assert!(
            report.removed.is_empty() && report.notices.is_empty(),
            "{report:?}"
        );
    }
    // each is 39 s under way, in 120 s
    assert!(
        put.len() >= 5 && removed >= 4,
        "{} put, {removed} removed",
        put.len()
    );
    assert!(cars.iter().all(|car| put.contains(car)));
}

#[test]
fn one_which_waits_is_kept_in_a_state_and_comes_back_whole() {
    let (mut scene, _) = street();
    let lane = scene.network.find("street:f1").expect("there");
    let [first, second] = [("first", 100.0), ("second", 95.0)]
        .map(|(name, offset)| scene.put_with(name, "street:f1", offset, |placing| placing.stock = car()));
    scene
        .world
        .attach_next(first, second, Couplings::COUPLER, &mut scene.network);
    let body = scene.world.fleet.vehicle_mut(first).expect("there");
    body.state.body.wheels.flat = 0.5;
    assert!(scene.world.wait_off_road(&mut scene.network, first));
    assert_eq!(scene.world.train_measures(second).vehicles, 1);
    // it isn't taken away for having no track, and lies still
    let place = scene.place(first);
    let report = scene.run(1.0);
    assert!(report.removed.is_empty());
    assert_eq!(scene.place(first), place);

    let saved = scene.world.snapshot();
    let mut another = VehicleWorld::new(
        &scene.network,
        rsz_physics::Settings::default(),
        Settings::default(),
        1,
    );
    another
        .restore(&saved, &scene.network, &mut |_| Some(car()))
        .expect("the same scenery");
    assert!(another.vehicle(first).expect("there").state.waiting);
    scene.world = another;
    assert!(
        scene
            .world
            .put_on_road(&mut scene.network, first, lane, 200.0, 36.0)
    );
    let state = &scene.world.vehicle(first).expect("there").state;
    assert!(!state.waiting && state.enabled);
    assert_eq!(scene.state(first).body.wheels.flat, 0.0);
    scene.run(1.0);
    assert!(
        (208.0..210.5).contains(&scene.place(first).z),
        "{}",
        scene.place(first)
    );

    // what makes no sense changes nothing
    let nowhere = rsz_core::TrackId(999);
    for (track, distance, velocity) in [(nowhere, 1.0, 1.0), (lane, f64::NAN, 1.0), (lane, 1.0, f64::NAN)] {
        let network = &mut scene.network;
        assert!(!scene.world.put_on_road(network, first, track, distance, velocity));
    }
    let nobody = VehicleId(77);
    assert!(!scene.world.wait_off_road(&mut scene.network, nobody));
    assert!(
        !scene
            .world
            .put_on_road(&mut scene.network, nobody, lane, 1.0, 1.0)
    );
}

#[test]
fn the_roads_are_told_the_way_of_a_driver_and_who_is_a_player() {
    let (mut scene, _) = street();
    let id = scene.put_with("car", "street:f1", 50.0, |placing| placing.stock = car());
    let crossing = rsz_core::TrackId(5);
    let left = Over::from_number(1).expect("there is such a way");
    let mut crew = Crew {
        ways: vec![(crossing, left)],
        ..Crew::default()
    };
    scene.world.set_crew(id, Some(crew.clone()));
    let cells = |cell: MemCellId| (cell == MemCellId(3)).then_some([7.0, 1.0]);
    let users = scene.world.road_users(&cells);
    assert_eq!(users.way_over(id, crossing), Some(left));
    assert_eq!(users.way_over(id, rsz_core::TrackId(6)), None);
    assert_eq!((users.cell(MemCellId(3)), users.cell(MemCellId(4))), (7.0, 0.0));
    let by_player = |scene: &Scene| {
        let found = scene.world.road_users(&cells).vehicle(id);
        found.expect("on the road").by_player
    };
    assert!(!by_player(&scene));
    crew.person = true;
    scene.world.set_crew(id, Some(crew));
    assert!(by_player(&scene));
    scene.world.set_crew(id, None);
    scene.world.set_riders(id, 1);
    assert!(by_player(&scene));
}
