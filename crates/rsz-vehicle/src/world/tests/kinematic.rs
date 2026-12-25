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
fn such_a_train_clears_the_snow_of_every_track_it_goes_over() {
    let mut layout = Layout::default();
    // short ones, which a vehicle goes over in less than one of these steps
    for part in 0..500 {
        let start = 6.0 * f64::from(part);
        layout.plain(&format!("line{part}"), at(0.0, start), at(0.0, start + 6.0));
    }
    let settings = Settings {
        kinematic_radius: 1000.0,
        ..Settings::default()
    };
    let mut scene = Scene::with(&layout, rsz_physics::Settings::default(), settings);
    scene.observers = vec![at(0.0, 50_000.0)];
    scene.weather.snowfall = rsz_track::Snowfall {
        brought: 0.2,
        depth: 0.4,
        drift: 0.0,
    };
    let id = scene.put("wagon", "line50", 3.0);
    let plan = Plan {
        velocity: 160.0,
        ..going()
    };
    lead(&mut scene, id, plan);
    scene.world.take_train(id, End::Front);
    scene.push(&[id], 40.0);
    scene.run(20.0);
    assert!(is_kinematic(&scene, id));
    let depth = |part: u32| {
        let track = scene.network.find(&format!("line{part}")).expect("there");
        scene.network.snow_at(track, 3.0, 0.0, &scene.weather.snowfall)
    };
    let gone = ((scene.place(id).z / 6.0) as u32) - 3;
    assert!(gone > 150, "{gone}");
    assert!((51..gone).all(|part| depth(part) == 0.0));
    assert_eq!((depth(45), depth(gone + 10)), (0.2, 0.2));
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

#[test]
fn whichever_of_the_players_is_near_it_counts() {
    let (mut scene, train) = far_train();
    // the same in a session: one machine moves the train, and knows where all of them are
    let settings = Settings {
        networked: true,
        ..*scene.world.settings()
    };
    scene.world.set_settings(settings);
    let near = scene.place(train[0]) + at(0.0, 600.0);
    let far = [at(0.0, 50_000.0), at(3000.0, 60_000.0), at(0.0, 70_000.0)];
    scene.observers = far.to_vec();
    scene.run(1.0);
    assert!(is_kinematic(&scene, train[0]));
    for place in 0..far.len() {
        scene.observers = far.to_vec();
        scene.observers[place] = near;
        scene.run(0.4);
        assert!(!is_kinematic(&scene, train[0]), "the player {place} sees it");
        // everybody away again, well out of the radius
        scene.observers = far.to_vec();
        scene.run(1.0);
        assert!(is_kinematic(&scene, train[0]));
    }
    // nobody at all, as on a server before the first one comes
    scene.observers.clear();
    scene.run(0.4);
    assert!(is_kinematic(&scene, train[0]));
}

#[test]
fn a_train_shown_from_another_machine_isn_t_decided_for() {
    let (mut scene, train) = far_train();
    for id in &train {
        scene.world.set_replica(*id, true);
    }
    scene.run(1.0);
    assert!(!train.iter().any(|id| is_kinematic(&scene, *id)));
}

#[test]
fn it_goes_over_to_its_forces_and_back_without_a_jump() {
    let (mut scene, train) = far_train();
    scene.run(1.0);
    let frame = 0.02;
    let mut last: Vec<f64> = train.iter().map(|id| scene.place(*id).z).collect();
    let mut speed = scene.state(train[0]).body.velocity;
    let mut waited = 0.0;
    let mut changes = 0;
    for number in 0..600 {
        // somebody comes, stays for four seconds and goes, three times
        let is_near = number % 200 < 100;
        let place = scene.place(train[0]);
        scene.observers = vec![place + at(0.0, if is_near { 300.0 } else { 9000.0 })];
        let was = is_kinematic(&scene, train[0]);
        scene.frame();
        let is = is_kinematic(&scene, train[0]);
        changes += usize::from(was != is);
        let now: Vec<f64> = train.iter().map(|id| scene.place(*id).z).collect();
        waited += frame;
        let gone = now[0] - last[0];
        if gone > 0.0 {
            // without its forces it goes the way of ten frames in one of them, but no farther than its speed says
            let expected = speed * waited;
            assert!(
                (gone - expected).abs() < 0.03 * expected.max(0.3),
                "{number}: {gone} for {expected}"
            );
            waited = 0.0;
        }
        let gaps = |places: &[f64]| places.windows(2).map(|two| two[0] - two[1]).collect::<Vec<_>>();
        for (before, after) in gaps(&last).into_iter().zip(gaps(&now)) {
            assert!(
                (before - after).abs() < 0.02,
                "{number}: the couplers jump from {before} to {after}"
            );
        }
        let after = scene.state(train[0]).body.velocity;
        assert!((after - speed).abs() < 0.3, "{number}: {speed} to {after}");
        (last, speed) = (now, after);
    }
    assert!(changes >= 5, "{changes}");
}

#[test]
fn wagons_parked_far_away_cost_nothing_until_somebody_comes() {
    let (mut scene, _) = far_train();
    let parked = scene.train("parked", "line9", 500.0, 3);
    let is_parked = |scene: &Scene, id: VehicleId| {
        let vehicle = scene.world.vehicle(id).expect("there");
        vehicle.state.kinematics.parked
    };
    let state = |scene: &Scene| {
        parked
            .iter()
            .map(|id| scene.state(*id).clone())
            .collect::<Vec<_>>()
    };
    // once their brakes have settled
    scene.run(20.0);
    assert!(parked.iter().all(|id| is_parked(&scene, *id)));
    let before = state(&scene);
    scene.run(5.0);
    assert!(before == state(&scene), "nothing happens to them");
    // a command for one of them wakes them all at once
    let turn = VehicleCommand::IncManualBrakeLevel { speed: 1 };
    let _ = scene.world.command(parked[1], turn);
    assert!(!parked.iter().any(|id| is_parked(&scene, *id)));
    scene.run(20.0);
    assert!(parked.iter().all(|id| is_parked(&scene, *id)));
    // and a player who comes near
    scene.observers.push(scene.place(parked[0]) + at(0.0, 800.0));
    scene.run(0.4);
    assert!(!parked.iter().any(|id| is_parked(&scene, *id)));
}

#[test]
fn parked_wagons_are_hit_as_ever() {
    let hit = |radius: f64| {
        let (mut scene, train) = far_train();
        scene.world.set_settings(Settings {
            kinematic_radius: radius,
            ..*scene.world.settings()
        });
        let parked = scene.train("parked", "line3", 700.0, 2);
        // the train stops caring for what is ahead
        for id in &train {
            scene.world.set_crew(*id, None);
        }
        let first = scene.place(parked[1]).z;
        scene.run(5.0);
        for id in &train {
            scene
                .world
                .fleet
                .vehicle_mut(*id)
                .expect("there")
                .state
                .body
                .velocity = 9.0;
        }
        scene.run(150.0);
        (
            scene.place(parked[1]).z - first,
            scene.state(parked[1]).body.velocity,
        )
    };
    let (pushed, _) = hit(1000.0);
    let (whole, _) = hit(0.0);
    assert!(whole > 0.5, "the train gets there: {whole}");
    assert!((pushed - whole).abs() < 0.2 * whole.abs(), "{pushed} for {whole}");
}
