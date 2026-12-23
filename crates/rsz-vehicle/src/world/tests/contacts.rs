// SPDX-License-Identifier: MPL-2.0
//! What runs into what: buffer stops, vehicles at a switch, on a crossing, beside the track.

use rsz_physics::VehicleCommand;
use rsz_physics::settings::BufferStops;
use rsz_physics::types::{Damage, DerailReason};
use rsz_scenery::{Item, Name};
use rsz_text::Diagnostics;
use rsz_vehicle_def::fiz::{Category, Couplings};

use super::*;
use crate::num::near_eps;

/// A line of 300 m with a stop at its far end, as its attribute says, and a wagon 10 m from it.
fn siding(attribute: &str) -> (Scene, VehicleId) {
    let mut layout = Layout::default();
    layout.plain("siding", at(0.0, 0.0), at(0.0, 300.0)).buffer_stops[1] = Some(Name::from(attribute));
    let mut scene = Scene::new(&layout);
    let told = Diagnostics::default();
    let count = scene
        .world
        .install_buffer_stops(&scene.network, &layout.entries, &told);
    assert_eq!((count, told.list().len()), (1, 0));
    let id = scene.put("wagon", "siding", 290.0);
    (scene, id)
}

#[test]
fn a_buffer_stop_holds_a_slow_wagon_and_tells_of_it() {
    let (mut scene, id) = siding("rigid");
    scene.push(&[id], 1.0);
    let report = scene.run(120.0);
    let state = scene.state(id);
    assert!(!state.body.damage.has(Damage::DERAILED));
    let end = scene.world.vehicle(id).expect("there").end(End::Front).z;
    assert!(
        end < 300.2 && state.body.velocity <= 0.0,
        "{end} {}",
        state.body.velocity
    );
    let hits: Vec<_> = report
        .notices
        .iter()
        .filter(|notice| matches!(notice, Notice::BufferStop { .. }))
        .collect();
    assert!(!hits.is_empty(), "{:?}", report.notices);
    assert_eq!(hits[0].names()[1], "siding:bufferstop");
}

#[test]
fn a_fast_one_goes_through_it() {
    let (mut scene, id) = siding("rigid");
    scene.push(&[id], 25.0);
    let report = scene.run(20.0);
    assert!(scene.world.fleet().buffer_stops()[0].now.is_spent());
    assert!(scene.state(id).body.damage.has(Damage::DERAILED));
    assert!(
        report
            .notices
            .iter()
            .any(|notice| matches!(notice, Notice::BufferStop { .. }))
    );
    assert!(
        report
            .notices
            .iter()
            .any(|notice| matches!(notice, Notice::Derailed { .. }))
    );
}

#[test]
fn a_stop_where_none_can_stand_is_told_of() {
    let mut layout = Layout::default();
    layout.plain("first", at(0.0, 0.0), at(0.0, 100.0)).buffer_stops[1] = Some(Name::from("rigid"));
    layout
        .plain("second", at(0.0, 100.0), at(0.0, 200.0))
        .buffer_stops[1] = Some(Name::from("rubbish;x"));
    let mut scene = Scene::new(&layout);
    let told = Diagnostics::default();
    assert_eq!(
        scene
            .world
            .install_buffer_stops(&scene.network, &layout.entries, &told),
        0
    );
    let told: Vec<_> = told
        .list()
        .iter()
        .map(|fault| (fault.at.line, fault.message.clone()))
        .collect();
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        told[0].0 == 1 && told[0].1.contains("bufferstop2 of the track first"),
        "{told:?}"
    );
    assert!(told[1].0 == 2 && told[1].1.contains("rubbish"), "{told:?}");
}

#[test]
fn the_models_of_stops_count_where_asked_for() {
    let mut layout = Layout::default();
    layout.plain("siding", at(0.0, 0.0), at(0.0, 300.0));
    layout.item(Item::Model(Box::new(rsz_scenery::Model {
        node: Default::default(),
        position: at(0.3, 299.0),
        angles: Default::default(),
        scale: rsz_core::glam::Vec3::ONE,
        model: Name::from("tory/koziol_oporowy.t3d"),
        skin: None,
        lights: Box::default(),
        light_colours: Box::default(),
        light_transition: false,
        terrain: false,
    })));
    let install = |mode: BufferStops| {
        let physics = rsz_physics::Settings {
            buffer_stops: mode,
            ..Default::default()
        };
        let mut scene = Scene::with(&layout, physics, Settings::default());
        scene
            .world
            .install_buffer_stops(&scene.network, &layout.entries, &Diagnostics::default())
    };
    assert_eq!(
        [BufferStops::Off, BufferStops::Marked, BufferStops::Automatic].map(install),
        [0, 0, 1]
    );
}

#[test]
fn a_vehicle_foul_of_the_other_way_is_hit_from_the_side() {
    let mut layout = Layout::default();
    layout.plain("before", at(0.0, -200.0), at(0.0, 0.0));
    layout.switch("switch", at(0.0, 0.0));
    layout.plain("straight", at(0.0, 30.0), at(0.0, 300.0));
    layout.plain("aside", at(3.0, 30.0), at(30.0, 300.0));
    let mut scene = Scene::new(&layout);
    // its end 15 m behind the points, where the ways are less than a metre apart
    let standing = scene.put("standing", "straight", -15.0 + length());
    let coming = scene.put("coming", "aside", 60.0);
    scene.frame();
    let foul = scene.world.foul_vehicles();
    assert!(foul.iter().any(|(id, ..)| *id == standing), "{foul:?}");
    assert!(!foul.iter().any(|(id, ..)| *id == coming), "{foul:?}");
    // nobody is in anybody's way while they stand
    let from = scene.place(standing);
    assert_eq!(scene.run(2.0).notices, []);
    assert!(scene.place(standing).distance(from) < 0.01);

    scene.push(&[coming], -12.0);
    scene.run(10.0);
    assert!(scene.state(coming).body.damage.has(Damage::DERAILED));
    assert!(scene.place(coming).distance(scene.place(standing)) > 2.0);
}

/// A level crossing: a road along x over a line along z, both 400 m long, with their middles there.
fn crossing(yields: bool) -> (Scene, VehicleId) {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, -200.0), at(0.0, 200.0));
    layout.road("road", at(-200.0, 0.0), at(200.0, 0.0), 6.0);
    let settings = Settings {
        road_yield: yields,
        ..Settings::default()
    };
    let mut scene = Scene::with(&layout, rsz_physics::Settings::default(), settings);
    let car = stock_with(|fiz| {
        fiz.body.category = Category::Road;
        fiz.body.empty_mass = 1500.0;
        fiz.body.rotating_mass = 100.0;
        (fiz.body.length, fiz.body.width, fiz.body.height) = (4.5, 1.8, 1.5);
        (fiz.wheels.axles, fiz.wheels.bogie_distance) = (2, 2.6);
        (fiz.wheels.diameter, fiz.wheels.inertia) = (0.6, 10.0);
    });
    let car = scene.put_with("car", "road", 202.0, |placing| placing.stock = car);
    (scene, car)
}

#[test]
fn a_train_throws_a_car_off_the_crossing() {
    let (mut scene, car) = crossing(true);
    assert_eq!(scene.world.level_crossings().count(), 1);
    let train = scene.train("wagon", "line", 150.0, 3);
    scene.push(&train, 80.0 / 3.6);
    let report = scene.run(8.0);
    let hits = |(_, sign): &&(VehicleId, Sign)| matches!(sign, Sign::Hit(..));
    assert_eq!(report.signs.iter().filter(hits).count(), 1, "{:?}", report.signs);
    assert!(scene.state(car).body.damage.has(Damage::DERAILED) && scene.state(car).off_track.active);
    let thrown = scene.place(car);
    assert!(thrown.z > 3.0, "{thrown}");
    // the train goes on, 60 t against 1.5 t
    let speed = scene.state(train[0]).body.speed;
    assert!((74.0..80.0).contains(&speed), "{speed}");
    assert!(!scene.state(train[0]).body.damage.has(Damage::DERAILED));
}

#[test]
fn a_crossing_is_closed_before_a_train_and_open_behind_it() {
    let (mut scene, car) = crossing(true);
    let road = scene.network.find("road").expect("there");
    assert!(scene.world.move_to(&mut scene.network, car, road, 150.0, false));
    let train = scene.train("wagon", "line", 60.0, 2);
    scene.push(&train, 60.0 / 3.6);
    scene.frame();
    let ahead = |scene: &mut Scene| {
        scene
            .world
            .find_closed_crossing(car, End::Front, 100.0, &scene.network)
    };
    let gap = ahead(&mut scene).expect("a train comes");
    // up to where the rails need their room, with its middle at 200 m
    let (place, gate) = scene.world.level_crossings().next().expect("one");
    assert!(
        gate.closed && (190.0..199.0).contains(&place.on_road[0]),
        "{place:?}"
    );
    assert!(near_eps(gap, place.on_road[0] - 150.0, 0.01), "{gap}");
    assert_eq!(
        scene
            .world
            .find_closed_crossing(car, End::Rear, 100.0, &scene.network),
        None
    );
    scene.run(15.0);
    assert_eq!(ahead(&mut scene), None);
    let (mut scene, _) = crossing(false);
    scene.put("wagon", "line", 205.0);
    scene.frame();
    assert_eq!(ahead(&mut scene), None);
}

#[test]
fn a_derailed_vehicle_pulls_its_neighbours_and_hits_who_stands_there() {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 600.0));
    layout.plain("beside", at(4.5, 0.0), at(4.5, 600.0));
    let mut scene = Scene::new(&layout);
    let train = scene.train("wagon", "line", 200.0, 4);
    let standing = scene.train("standing", "beside", 330.0, 6);
    scene.push(&train, 25.0);
    scene.run(0.5);
    let side = VehicleCommand::DerailFlank {
        side: 1,
        acceleration: 2.0,
        why: "a test".into(),
    };
    scene.world.command(train[0], side).expect("it can");
    let report = scene.run(25.0);
    assert!(scene.state(train[0]).off_track.active);
    let derailed = report
        .notices
        .iter()
        .filter(|notice| matches!(notice, Notice::Derailed { .. }))
        .count();
    assert!(derailed >= 1);
    for id in scene.world.ids() {
        let state = scene.state(id);
        assert!(scene.place(id).is_finite() && state.body.velocity.is_finite());
        assert!(
            !state.off_track.active || state.off_track.is_at_rest(),
            "{id:?} still slides"
        );
    }
    // still in the order of the train, none in another one's place
    let first = scene.place(train[0]);
    assert!(first.z > 200.0 && standing.iter().all(|id| scene.place(*id).distance(first) > 2.0));
}

#[test]
fn a_derailed_vehicle_is_put_back() {
    let mut scene = Scene::line(500.0);
    let id = scene.put("wagon", "line", 100.0);
    scene.push(&[id], 8.0);
    scene.run(0.5);
    scene
        .world
        .command(
            id,
            VehicleCommand::Derail {
                reason: DerailReason::TooFast,
            },
        )
        .expect("it can");
    let report = scene.run(20.0);
    assert_eq!(report.notices.len(), 1, "{:?}", report.notices);
    let place = scene.place(id);
    assert!(place.x.abs() > 0.05 || place.y != 0.0);
    scene.world.command(id, VehicleCommand::Rerail).expect("it can");
    scene.run(1.0);
    let state = scene.state(id);
    assert!(!state.body.damage.has(Damage::DERAILED) && !state.off_track.active);
    // on the heads of the rails
    let place = scene.place(id);
    assert!(
        near_eps(place.x, 0.0, 1e-6) && near_eps(place.y, 0.18, 0.001),
        "{place}"
    );
    // and it may derail again, which is told anew
    scene.push(&[id], 8.0);
    scene
        .world
        .command(
            id,
            VehicleCommand::Derail {
                reason: DerailReason::TooFast,
            },
        )
        .expect("it can");
    assert_eq!(scene.run(1.0).notices.len(), 1);
}

#[test]
fn coupled_vehicles_do_not_meet_at_a_switch() {
    let mut layout = Layout::default();
    layout.plain("before", at(0.0, -200.0), at(0.0, 0.0));
    layout.switch("switch", at(0.0, 0.0));
    layout.plain("aside", at(3.0, 30.0), at(3.0, 300.0));
    let mut scene = Scene::new(&layout);
    let switch = scene.network.find("switch").expect("there");
    scene.network.throw(switch, 1, -1.0, -1.0, &mut Vec::new());
    let train = scene.train("wagon", "before", 190.0, 4);
    scene.push(&train, 8.0);
    let report = scene.run(12.0);
    assert_eq!(report.notices, []);
    assert!(
        train
            .windows(2)
            .all(|pair| scene.world.are_connected(pair[0], pair[1], Couplings::COUPLER))
    );
    assert!(
        near_eps(scene.place(train[0]).x, 3.0, 0.05),
        "{}",
        scene.place(train[0])
    );
}
