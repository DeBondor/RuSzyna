// SPDX-License-Identifier: MPL-2.0
use rsz_physics::VehicleCommand;

use super::*;
use crate::num::near_eps;

/// A train of four at 50 km/h led by a computer in its first vehicle, on a line of 20 km; everybody is far away.
fn far_train() -> (Scene, Vec<VehicleId>) {
    let mut layout = Layout::default();
    for part in 0..20 {
        let start = 1000.0 * f64::from(part);
        layout.plain(&format!("line{part}"), at(0.0, start), at(0.0, start + 1000.0));
    }
    let settings = Settings {
        kinematic_radius: 1000.0,
        ..Settings::default()
    };
    let mut scene = Scene::with(&layout, rsz_physics::Settings::default(), settings);
    scene.observers = vec![at(0.0, 50_000.0)];
    let train = scene.train("wagon", "line2", 900.0, 4);
    lead(
        &mut scene,
        train[0],
        Plan {
            velocity: 60.0,
            acceleration: 0.3,
            ..going()
        },
    );
    scene.world.take_train(train[0], End::Front);
    scene.push(&train, 50.0 / 3.6);
    (scene, train)
}

/// Nothing to stop for.
fn going() -> Plan {
    Plan {
        next_velocity: 100.0,
        next_distance: 10_000.0,
        ..Plan::default()
    }
}

fn lead(scene: &mut Scene, id: VehicleId, plan: Plan) {
    let crew = Crew {
        primary: true,
        direction: 1,
        plan: Some(plan),
        ..Crew::default()
    };
    scene.world.set_crew(id, Some(crew));
}

fn is_kinematic(scene: &Scene, id: VehicleId) -> bool {
    scene.world.vehicle(id).expect("there").state.kinematics.active
}

#[test]
fn a_train_far_from_everybody_goes_without_its_forces() {
    let (mut scene, train) = far_train();
    scene.run(1.0);
    assert!(train.iter().all(|id| is_kinematic(&scene, *id)));
    let gaps = |scene: &Scene| -> Vec<f64> {
        train
            .windows(2)
            .map(|pair| scene.place(pair[0]).z - scene.place(pair[1]).z)
            .collect()
    };
    let before = gaps(&scene);
    let from = scene.place(train[0]).z;
    scene.run(60.0);
    // up to the speed its driver wants, 0.3 m/s2 for 9 s, and no farther
    let speed = scene.state(train[0]).body.speed;
    assert!(near_eps(speed, 60.0, 1e-6), "{speed}");
    let gone = scene.place(train[0]).z - from;
    assert!((970.0..1000.0).contains(&gone), "{gone}");
    for (before, now) in before.iter().zip(gaps(&scene)) {
        assert!(near_eps(*before, now, 1e-6), "{before} {now}");
    }
    // the odometer and the wheels went along
    assert!(near_eps(
        scene.world.vehicle(train[3]).expect("there").state.travelled,
        gone + 14.0,
        1.0
    ));
}

#[test]
fn the_track_under_such_a_train_goes_on() {
    let (mut scene, train) = far_train();
    let network = |scene: &Scene, name: &str| {
        let id = scene.network.find(name).expect("there");
        scene.network.state(id).vehicles.clone()
    };
    assert_eq!(network(&scene, "line2"), train);
    let report = scene.run(20.0);
    assert!(is_kinematic(&scene, train[0]));
    assert!(network(&scene, "line2").is_empty());
    assert_eq!(network(&scene, "line3"), train);
    assert_eq!(report.notices, []);
}

#[test]
fn it_goes_by_its_forces_again_near_somebody() {
    let (mut scene, train) = far_train();
    scene.run(1.0);
    scene.observers.push(scene.place(train[0]) + at(500.0, 500.0));
    scene.run(1.0);
    assert!(!train.iter().any(|id| is_kinematic(&scene, *id)));
    assert!(scene.state(train[0]).body.speed > 45.0);
    // and stays so until he is well out of the radius
    scene.observers = vec![scene.place(train[0]) + at(0.0, 1500.0)];
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
}

#[test]
fn it_goes_by_its_forces_with_a_vehicle_ahead_or_a_passenger() {
    let (mut scene, train) = far_train();
    scene.world.set_riders(train[2], 1);
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
    scene.world.set_riders(train[2], 0);
    scene.run(1.0);
    assert!(is_kinematic(&scene, train[0]));
    // somebody 900 m ahead
    let place = scene.place(train[0]).z;
    let track = format!("line{}", ((place + 900.0) / 1000.0) as u32);
    scene.put("ahead", &track, (place + 900.0) % 1000.0);
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
}

#[test]
fn it_goes_by_its_forces_before_a_stop() {
    let (mut scene, train) = far_train();
    scene.run(1.0);
    // at 50 km/h it brakes for a stop within 620 m by them
    lead(
        &mut scene,
        train[0],
        Plan {
            velocity: 60.0,
            next_distance: 700.0,
            ..Plan::default()
        },
    );
    scene.run(1.0);
    assert!(is_kinematic(&scene, train[0]));
    lead(
        &mut scene,
        train[0],
        Plan {
            velocity: 60.0,
            next_distance: 600.0,
            ..Plan::default()
        },
    );
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
}

#[test]
fn without_a_plan_or_a_driver_it_goes_by_its_forces_again() {
    let (mut scene, train) = far_train();
    scene.run(1.0);
    scene.world.set_crew(
        train[0],
        Some(Crew {
            primary: true,
            ..Crew::default()
        }),
    );
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
    let (mut scene, train) = far_train();
    scene.run(1.0);
    scene.world.set_crew(train[0], None);
    scene.run(1.0);
    assert!(!train.iter().any(|id| is_kinematic(&scene, *id)));
    // it isn't lost on the way
    assert!(
        near_eps(scene.state(train[0]).body.speed, 50.6, 0.7),
        "{}",
        scene.state(train[0]).body.speed
    );
}

#[test]
fn a_waiting_train_is_let_be() {
    let (mut scene, train) = far_train();
    scene.push(&train, 0.0);
    lead(&mut scene, train[0], Plan::default());
    scene.run(50.0);
    assert!(!is_kinematic(&scene, train[0]));
    scene.run(20.0);
    assert!(is_kinematic(&scene, train[0]));
    let from = scene.place(train[0]);
    scene.run(5.0);
    assert_eq!(scene.place(train[0]), from);
    // its driver wants to go
    lead(
        &mut scene,
        train[0],
        Plan {
            velocity: 40.0,
            acceleration: 0.3,
            ..going()
        },
    );
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
}

#[test]
fn commands_reach_such_a_train() {
    let (mut scene, train) = far_train();
    scene.run(1.0);
    let derail = VehicleCommand::Derail {
        reason: rsz_physics::types::DerailReason::TooFast,
    };
    scene.world.command(train[1], derail).expect("it can");
    scene.run(1.0);
    assert!(!is_kinematic(&scene, train[0]));
}
