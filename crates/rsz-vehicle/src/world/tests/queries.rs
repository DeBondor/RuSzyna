// SPDX-License-Identifier: MPL-2.0
//! What the others ask of the vehicles.

use rsz_core::glam::DQuat;
use rsz_physics::types::Side;
use rsz_vehicle_def::fiz::{AcceptedLoad, HandleKind};

use super::*;
use crate::layout::curve;
use crate::num::near_eps;
use crate::odometer::{Day, Store};

#[test]
fn an_event_gets_the_facts_of_a_vehicle() {
    let mut scene = Scene::line(500.0);
    let id = scene.put_with("wagon", "line", 100.0, |placing| {
        placing.stock = stock_with(|fiz| {
            fiz.load.accepted = vec![AcceptedLoad {
                name: "coal".into(),
                min_offset: 0.0,
            }];
            fiz.load.max = 50.0;
        });
        (placing.load, placing.load_amount) = ("coal".into(), 20.0);
        placing.destination = "Somewhere".into();
        placing.turned = true;
    });
    let facts = scene.world.facts(id).expect("there");
    let expected = Facts {
        name: "wagon",
        type_name: "wagon",
        load: "coal",
        load_amount: 20.0,
        load_limit: 50.0,
        destination: "Somewhere",
        along: false,
        power: 0.0,
    };
    assert_eq!(facts, expected);
    assert_eq!(scene.world.facts(VehicleId(9)), None);
    let line = scene.network.find("line").expect("there");
    assert_eq!(scene.world.on_tracks().collect::<Vec<_>>(), [(id, line)]);
    scene.world.set_destination(id, "Elsewhere", "123");
    assert_eq!(scene.world.facts(id).expect("there").destination, "Elsewhere");
}

#[test]
fn a_train_has_its_length_and_its_mass() {
    let mut scene = Scene::line(500.0);
    let train = scene.train("wagon", "line", 300.0, 3);
    let alone = scene.put("alone", "line", 100.0);
    let measures = scene.world.train_measures(train[1]);
    assert_eq!(measures.vehicles, 3);
    assert!(
        near_eps(measures.length, 3.0 * length(), 1e-9) && near_eps(measures.mass, 60_000.0, 1e-6),
        "{measures:?}"
    );
    assert_eq!((measures.power, measures.max_speed), (0.0, 100.0));
    assert!(scene.world.same_train(train[0], train[2]) && !scene.world.same_train(train[0], alone));
    assert_eq!(
        scene.world.train_measures(VehicleId(77)),
        TrainMeasures::default()
    );
}

#[test]
fn the_people_in_a_vehicle_feel_the_curve() {
    // a quarter of a circle to the left of 300 m, from along +z to along +x
    let radius = 300.0;
    let arm = radius * 0.552_284_75;
    let mut layout = Layout::default();
    let turn = curve(
        at(0.0, 0.0),
        at(0.0, arm),
        at(radius - arm, radius),
        at(radius, radius),
    );
    layout.track("curve", rsz_scenery::TrackKind::Plain, vec![turn]);
    let mut scene = Scene::new(&layout);
    let id = scene.put("wagon", "curve", 200.0);
    scene.push(&[id], 15.0);
    scene.run(1.0);
    let before = scene.world.motion(id).expect("there");
    scene.frame();
    let after = scene.world.motion(id).expect("there");
    let speed = scene.state(id).body.velocity;
    // to the left is counter-clockwise seen from above
    assert!(
        near_eps(before.angular_velocity.y, speed / radius, 0.002),
        "{:?} {speed}",
        before.angular_velocity
    );
    assert!(near_eps(before.velocity.length(), speed, 0.01));
    // its place, its turn and its speed change as it tells
    let dt = 0.02;
    assert!(((after.pose.position - before.pose.position) / dt).distance(before.velocity) < 0.05);
    let turned = DQuat::from_rotation_y(before.angular_velocity.y * dt) * before.pose.rotation;
    assert!(turned.angle_between(after.pose.rotation) < 1e-4);
    let inwards = before.pose.rotation * DVec3::X;
    let across = before.acceleration.dot(inwards);
    assert!(near_eps(across, speed * speed / radius, 0.02), "{across}");
}

#[test]
fn every_door_leaf_has_its_name_and_its_place() {
    let mut scene = Scene::line(500.0);
    let mut kind = (*stock()).clone();
    let mut mmd = kind.mmd.clone();
    mmd.models.doors = Some("door".into());
    mmd.models.animations.doors = 4;
    (mmd.models.wheels, mmd.models.animations.wheels) = (Some("wheel".into()), 4);
    let definition = rsz_vehicle_def::VehicleDef {
        folder: "test/".into(),
        type_name: "wagon".into(),
        fiz: kind.definition.fiz.clone(),
        mmd,
    };
    kind = (*Stock::new(definition, None).expect("it can be built")).clone();
    let id = scene.put_with("wagon", "line", 100.0, |placing| placing.stock = kind.into());
    let body = scene.world.fleet_mut().vehicle_mut(id).expect("there");
    body.state.doors.sides[Side::Left].position = 0.3;
    assert_eq!(scene.world.doors(id, Side::Left).openness, 0.5);
    let doors = |scene: &Scene| -> Vec<(String, Side, bool)> {
        let parts = scene.world.parts(id).filter_map(|(part, motion)| {
            let (_, side, _) = part.door()?;
            Some((part.name.clone(), side, motion != still(motion)))
        });
        parts.collect()
    };
    let expected: Vec<_> = [("door1", Side::Left, true), ("door2", Side::Right, false)]
        .into_iter()
        .chain([("door3", Side::Left, true), ("door4", Side::Right, false)])
        .map(|(name, side, moved)| (name.to_owned(), side, moved))
        .collect();
    assert_eq!(doors(&scene), expected);
    assert_eq!(
        scene
            .world
            .parts(id)
            .filter(|(part, _)| part.name.starts_with("wheel"))
            .count(),
        4
    );
    assert_eq!(scene.world.parts(VehicleId(50)).count(), 0);
}

/// The same kind of motion, by nothing.
fn still(motion: rsz_model::Motion) -> rsz_model::Motion {
    match motion {
        rsz_model::Motion::Translate(_) => rsz_model::Motion::Translate(Default::default()),
        rsz_model::Motion::Rotate { axis, .. } => rsz_model::Motion::Rotate { axis, degrees: 0.0 },
        other => other,
    }
}

#[test]
fn the_couplers_and_the_lamps_are_shown_as_they_are() {
    let mut scene = Scene::line(500.0);
    let train = scene.train("wagon", "line", 300.0, 2);
    let visible = |scene: &Scene, id: VehicleId| -> Vec<String> {
        scene
            .world
            .shown(id, false)
            .into_iter()
            .filter(|shown| shown.visible)
            .map(|shown| shown.name)
            .collect()
    };
    let before = visible(&scene, train[0]);
    scene.world.uncouple(train[0], End::Rear).expect("they stand");
    let after = visible(&scene, train[0]);
    assert_ne!(before, after);
    assert!(
        before.iter().any(|name| name.starts_with("coupler2")),
        "{before:?}"
    );
    assert!(scene.world.shown(VehicleId(20), false).is_empty());
    let place = scene.world.coupler_place(train[0], End::Rear).expect("there");
    assert!(near_eps(place.z, 300.0 - length(), 0.01) && place.y > 0.9);
}

#[test]
fn a_figure_of_a_driver_sits_where_he_does() {
    let mut scene = Scene::line(500.0);
    let id = scene.put_with("engine", "line", 300.0, |placing| {
        placing.stock = stock_with(|fiz| fiz.brakes.handle = HandleKind::FV4a);
        placing.seat = super::super::placing::Seat::HeadCab;
        placing.velocity = 0.1;
    });
    let figures = |scene: &Scene, from_cab: bool| {
        let shown = scene
            .world
            .shown(id, from_cab)
            .into_iter()
            .filter(|shown| shown.visible && shown.interior);
        shown.map(|shown| shown.name).collect::<Vec<_>>()
    };
    assert_eq!(figures(&scene, false), ["mechanik1_on", "mechanik2_off"]);
    // the player's own eyes are there
    assert_eq!(figures(&scene, true), ["mechanik1_off", "mechanik2_off"]);
    assert!(scene.world.has_driver(id));
    assert_eq!(scene.world.driver_in_charge(id), Some(id));
}

#[test]
fn the_snow_is_thrown_up_by_a_running_vehicle() {
    let physics = rsz_physics::Settings {
        weather: rsz_dynamics::weather::Settings {
            enabled: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, 0.0), at(0.0, 800.0));
    let mut scene = Scene::with(
        &layout,
        physics,
        Settings {
            snow: true,
            ..Settings::default()
        },
    );
    scene.weather.snowfall = rsz_track::Snowfall {
        depth: 0.15,
        ..Default::default()
    };
    (scene.weather.snow_density, scene.weather.loose) = (100.0, 1.0);
    let id = scene.put("wagon", "line", 100.0);
    scene.frame();
    assert!(scene.world.snow_wake(id).is_none());
    scene.push(&[id], 20.0);
    scene.run(1.0);
    let wake = scene.world.snow_wake(id).expect("it throws snow up");
    assert!(wake.strength > 0.0 && near_eps(wake.speed, scene.state(id).body.velocity, 1e-9));
    assert_eq!(wake.middle, scene.place(id));
}

#[test]
fn the_snow_is_cleared_where_it_holds_nobody_back() {
    let run = |snow: bool| {
        let mut layout = Layout::default();
        layout.plain("line", at(0.0, 0.0), at(0.0, 800.0));
        let settings = Settings {
            snow,
            ..Settings::default()
        };
        let mut scene = Scene::with(&layout, rsz_physics::Settings::default(), settings);
        let line = scene.network.find("line").expect("there");
        let id = scene.put("wagon", "line", 100.0);
        scene.push(&[id], 20.0);
        scene.run(1.0);
        // nothing is kept of a summer, unless the physics wants to know
        assert_eq!(scene.network.swept().is_empty(), !snow);
        scene.weather.snowfall = rsz_track::Snowfall {
            brought: 0.1,
            depth: 0.15,
            drift: 0.0,
        };
        scene.weather.snow_density = 200.0;
        scene.run(1.0);
        let depth = |distance| {
            scene
                .network
                .snow_at(line, distance, 0.0, &scene.weather.snowfall)
        };
        assert_eq!((depth(130.0), depth(50.0), depth(300.0)), (0.0, 0.1, 0.1));
        (scene.state(id).body.velocity, scene.world.snow_wake(id).is_some())
    };
    let ((free, no_wake), (held, wake)) = (run(false), run(true));
    assert!(!no_wake && wake);
    assert!(held < free, "{held} {free}: deep snow holds it back");
}

#[test]
fn the_odometers_of_the_vehicles_with_a_cab_are_kept() {
    let mut scene = Scene::line(800.0);
    let engine = scene.put_with("engine", "line", 300.0, |placing| {
        placing.stock = stock_with(|fiz| fiz.brakes.handle = HandleKind::FV4a);
        placing.odometer = Some(crate::odometer::started(1234.0, Default::default()));
    });
    let wagon = scene.put("wagon", "line", 200.0);
    scene.push(&[engine], 20.0);
    scene.run(10.0);
    assert!(scene.world.odometer(wagon).is_none());
    let mut store = Store::default();
    let today = Day::of(2026, 5, 1).expect("a day");
    scene.world.record_odometers(&mut store, today);
    let kept = store.find("engine").expect("kept");
    assert!(kept > 1234.15 && kept < 1234.25, "{kept}");
    assert_eq!((store.len(), store.updated("engine")), (1, Some(today)));
}

/// `driverfigure.followsdirection`: with one desk for both ways a player turns round with the reverser, unless it is switched off.
#[test]
fn the_figure_of_a_player_turns_with_the_reverser_if_it_may() {
    let mut scene = Scene::line(800.0);
    let mut single = stock();
    let own = std::sync::Arc::get_mut(&mut single).expect("nobody else has it");
    own.mmd.internal.single_desk = true;
    let id = scene.put_with("engine", "line", 300.0, |placing| placing.stock = single);
    let crew = |person| {
        Some(Crew {
            person,
            primary: true,
            ..Crew::default()
        })
    };
    scene.world.set_crew(id, crew(true));
    let body = scene.world.fleet.vehicle_mut(id).expect("there");
    body.state.cab.occupied = 1;
    body.state.controllers.direction_absolute = -1;
    let seen = |scene: &Scene| {
        let shown = scene.world.shown(id, false).into_iter();
        let figures = shown
            .filter(|part| part.visible && part.name.ends_with("_on") && part.name.starts_with("mechanik"));
        figures.map(|part| part.name).collect::<Vec<_>>()
    };
    assert_eq!(seen(&scene), ["mechanik2_on"]);
    scene.world.settings.figure_follows = false;
    assert_eq!(seen(&scene), ["mechanik1_on"]);
    scene.world.settings.figure_follows = true;
    scene.world.set_crew(id, crew(false));
    assert_eq!(
        seen(&scene),
        ["mechanik1_on"],
        "the computer looks out of its cab"
    );
}
