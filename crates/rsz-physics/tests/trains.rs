// SPDX-License-Identifier: MPL-2.0
//! Vehicles made in code: they roll, brake and stop, go as a train, the same on one thread and on many, and go on from a
//! snapshot as if nothing had happened.

use rsz_core::{End, VehicleId};
use rsz_physics::couplers::coupling::Parting;
use rsz_physics::rig::Rig;
use rsz_physics::settings::CouplerModel;
use rsz_physics::{Detail, Event, FleetSnapshot, FrameTime, Settings, VehicleCommand};
use rsz_vehicle_def::fiz::Couplings;

fn speed(rig: &Rig, id: VehicleId) -> f64 {
    rig.state(id).body.velocity
}

fn bytes(rig: &Rig) -> Vec<u8> {
    postcard::to_stdvec(&rig.fleet.snapshot()).unwrap()
}

#[test]
fn a_wagon_rolls_and_slows_down_by_its_resistance() {
    let mut rig = Rig::new();
    let id = rig.wagon("wagon");
    rig.push(20.0);
    rig.run(1.0);
    let before = speed(&rig, id);
    rig.run(1.0);
    let state = rig.state(id);
    // the resistance holds it back by itself: F = m a
    let deceleration = before - speed(&rig, id);
    let expected = state.body.forces.resisting / state.body.mass.total;
    assert!(deceleration > 0.05 && deceleration < 0.2, "{deceleration}");
    assert!(
        (deceleration / expected - 1.0).abs() < 0.01,
        "{deceleration} against {expected}"
    );
    assert!((rig.position(id) - 40.0).abs() < 0.5);
    assert!((state.body.distance * 1000.0 - rig.position(id)).abs() < 1e-9);
    assert_eq!(state.body.forces.braking, 0.0);
}

#[test]
fn a_slope_moves_a_wagon_and_a_level_holds_it() {
    let mut rig = Rig::new();
    let id = rig.wagon("wagon");
    rig.run(1.0);
    assert_eq!((speed(&rig, id), rig.position(id)), (0.0, 0.0));
    rig.shape.slope = 0.01;
    rig.run(20.0);
    // g * 1 %, less the resistance
    let acceleration = speed(&rig, id) / 20.0;
    assert!(acceleration > 0.06 && acceleration < 0.0981, "{acceleration}");
    // turned round it is the same way down
    let mut turned = Rig::new();
    let definition = rsz_physics::rig::wagon_definition("wagon").unwrap();
    let placement = rsz_physics::Placement {
        ready: true,
        ..Default::default()
    };
    let id = turned.add("wagon", definition, &placement, 0.0, true);
    turned.shape.slope = 0.01;
    turned.run(21.0);
    assert!(speed(&turned, id) < 0.0 && turned.position(id) > 10.0);
}

#[test]
fn the_hand_brake_stops_a_wagon_and_keeps_it() {
    let mut rig = Rig::new();
    // 5 kN on each of the four axles
    let id = rig.add_with("wagon", |fiz| fiz.brakes.max_force = 5.0);
    rig.push(10.0);
    rig.run(1.0);
    let free = speed(&rig, id);
    assert!(free > 9.9);
    let braked = rig
        .fleet
        .command(id, VehicleCommand::IncManualBrakeLevel { speed: 20 });
    assert_eq!(braked, Ok(true));
    rig.run(1.0);
    let body = &rig.state(id).body;
    assert_eq!(body.forces.braking, 20.0e3);
    let deceleration = free - body.velocity;
    let expected = body.forces.resisting / body.mass.total;
    assert!(
        (deceleration / expected - 1.0).abs() < 0.01,
        "{deceleration} against {expected}"
    );
    rig.run(60.0);
    assert_eq!(speed(&rig, id), 0.0);
    // about v2 / 2a, and the first metres free
    let way = rig.position(id) - 10.0;
    assert!((way - 50.0 / expected).abs() < 0.5, "{way}");
    // it stands on a slope too, without creeping
    rig.shape.slope = 0.01;
    let place = rig.position(id);
    rig.run(30.0);
    assert_eq!((speed(&rig, id), rig.position(id)), (0.0, place));
    // let go, it rolls
    assert_eq!(
        rig.fleet
            .command(id, VehicleCommand::DecManualBrakeLevel { speed: 20 }),
        Ok(true)
    );
    rig.run(10.0);
    assert!(speed(&rig, id) > 0.3);
}

fn chain(settings: Settings, wagons: usize, gap: f64) -> (Rig, Vec<VehicleId>) {
    let mut rig = Rig::with(settings, 7);
    let definition = rsz_physics::rig::wagon_definition("wagon").unwrap();
    let placement = rsz_physics::Placement {
        ready: true,
        ..Default::default()
    };
    let ids: Vec<VehicleId> = (0..wagons)
        .map(|at| {
            let id = rig.add(
                &format!("wagon{at}"),
                definition.clone(),
                &placement,
                gap,
                at % 3 == 1,
            );
            if at > 0 {
                rig.join_last(Couplings::COUPLER);
            }
            id
        })
        .collect();
    (rig, ids)
}

#[test]
fn a_chain_coasts_together() {
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        let (mut rig, ids) = chain(
            Settings {
                couplers,
                ..Settings::default()
            },
            10,
            0.02,
        );
        rig.push(15.0);
        rig.run(60.0);
        let mean = ids.iter().map(|id| speed(&rig, *id).abs()).sum::<f64>() / 10.0;
        assert!(mean > 12.0 && mean < 14.9, "{mean}");
        for pair in ids.windows(2) {
            let (first, second) = (speed(&rig, pair[0]).abs(), speed(&rig, pair[1]).abs());
            assert!(
                (first - second).abs() < 0.05,
                "{couplers:?}: {first} and {second}"
            );
            let apart = rig.position(pair[0]) - rig.position(pair[1]);
            assert!((apart - 14.0).abs() < 0.1, "{couplers:?}: {apart}");
        }
        // the wagon ahead of all has the air to push aside, the couplers carry a part of that
        let forces = ids
            .iter()
            .map(|id| rig.state(*id).couplers[End::Front].force.abs())
            .fold(0.0, f64::max);
        assert!(forces < 50.0e3, "{forces}");
    }
}

#[test]
fn the_forces_of_a_pair_are_the_same_with_the_other_sign() {
    let (mut rig, ids) = chain(Settings::default(), 2, 0.01);
    rig.vehicle_mut(ids[0]).state.body.velocity = 0.2;
    let mut seen = 0.0_f64;
    for _ in 0..300 {
        rig.step(FrameTime::of_steps(1));
        let rear = rig.state(ids[0]).couplers[End::Rear].force;
        // the second one is turned round: its rear end is the joined one, and it has its own turn after
        let other = rig.state(ids[1]).couplers[End::Rear].force;
        seen = seen.max(rear.abs());
        assert_eq!(rear, other);
    }
    assert!(seen > 1000.0, "{seen}");
}

#[test]
fn a_chain_parted_in_the_middle_goes_as_two() {
    let (mut rig, ids) = chain(Settings::default(), 4, 0.0);
    rig.push(5.0);
    rig.run(1.0);
    let parting = |rig: &mut Rig| {
        rig.fleet
            .with_turn(ids[1], |turn| {
                rsz_physics::couplers::coupling::parting(turn, End::Front)
            })
            .unwrap()
    };
    assert_ne!(parting(&mut rig), Parting::Apart);
    // the second wagon is turned round: its front end looks back
    let done = rig
        .fleet
        .command(ids[1], VehicleCommand::Dettach { end: End::Front });
    assert_eq!(done, Ok(true));
    assert_eq!(parting(&mut rig), Parting::Apart);
    assert!(!rig.fleet.are_coupled(ids[1], ids[2]));
    let events = rig.fleet.take_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event.event, Event::CouplerSound { .. })),
        "{events:?}"
    );
    let done = rig
        .fleet
        .command(ids[0], VehicleCommand::IncManualBrakeLevel { speed: 20 });
    assert_eq!(done, Ok(true));
    // pulled apart by hand: the first two go on faster
    for id in &ids[..2] {
        rig.vehicle_mut(*id).state.body.velocity *= 2.0;
    }
    rig.run(5.0);
    assert!(rig.position(ids[1]) - rig.position(ids[2]) > 20.0);
    assert!(rig.fleet.are_coupled(ids[0], ids[1]) && rig.fleet.are_coupled(ids[2], ids[3]));
}

/// Eight trains with some of their wagons braked, on a slope: enough for every thread, with every kind of state in motion.
fn yard(couplers: CouplerModel) -> Rig {
    let mut rig = Rig::with(
        Settings {
            couplers,
            ..Settings::default()
        },
        99,
    );
    let definition = rsz_physics::rig::wagon_definition("wagon").unwrap();
    let placement = rsz_physics::Placement {
        ready: true,
        ..Default::default()
    };
    let mut line = Vec::new();
    for train in 0..8 {
        for wagon in 0..6 {
            let gap = if wagon == 0 {
                400.0
            } else {
                0.01 * f64::from(wagon)
            };
            let name = format!("train{train}wagon{wagon}");
            let id = rig.add(&name, definition.clone(), &placement, gap, wagon == 2);
            if wagon > 0 {
                rig.join_last(Couplings::COUPLER.with(Couplings::BRAKE_HOSE));
            }
            line.push(id);
            if wagon == train % 6 {
                rig.vehicle_mut(id).state.air.brakes.levers.hand_brake = 5 + train;
            }
        }
    }
    rig.shape.slope = 0.006;
    rig.push(12.0);
    rig
}

#[test]
fn the_fleet_steps_the_same_on_one_and_on_several_threads() {
    for couplers in [CouplerModel::Linear, CouplerModel::All] {
        let results: Vec<Vec<u8>> = [(false, 1), (true, 1), (true, 2), (true, 7)]
            .into_iter()
            .map(|(parallel, threads)| {
                let pool = rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .unwrap();
                pool.install(|| {
                    let mut rig = yard(couplers);
                    rig.fleet.set_parallel(parallel);
                    for _ in 0..300 {
                        rig.step(FrameTime::of_steps(3));
                    }
                    bytes(&rig)
                })
            })
            .collect();
        assert!(results.iter().all(|result| *result == results[0]), "{couplers:?}");
    }
}

#[test]
fn a_snapshot_goes_on_to_the_bit() {
    let mut rig = yard(CouplerModel::All);
    for _ in 0..100 {
        rig.step(FrameTime::of_steps(2));
    }
    let at = rig.clone();
    let snapshot = bytes(&rig);
    for _ in 0..100 {
        rig.step(FrameTime::of_steps(2));
    }
    let end = bytes(&rig);
    assert_ne!(snapshot, end);

    // back in time, in the same fleet
    let decoded: FleetSnapshot = postcard::from_bytes(&snapshot).unwrap();
    assert_eq!(decoded, at.fleet.snapshot());
    let mut again = at.clone();
    again.fleet = rig.fleet.clone();
    again.fleet.restore(&decoded).unwrap();
    assert_eq!(bytes(&again), snapshot);
    // and in one which was put down anew, as a player who joins has it
    let mut joined = at;
    joined.fleet = yard(CouplerModel::All).fleet;
    joined.fleet.restore(&decoded).unwrap();
    for _ in 0..100 {
        again.step(FrameTime::of_steps(2));
        joined.step(FrameTime::of_steps(2));
    }
    assert!(bytes(&again) == end && bytes(&joined) == end);
}

#[test]
fn another_seed_gives_other_couplers_but_the_same_train() {
    let run = |seed| {
        let mut rig = Rig::with(Settings::default(), seed);
        let id = rig.wagon("wagon");
        rig.push(10.0);
        rig.run(1.0);
        (rig.state(id).individual.clone(), speed(&rig, id))
    };
    let (first, second) = (run(1), run(2));
    assert_eq!(first, run(1));
    assert_ne!(first.0, second.0);
    assert_eq!(first.1, second.1);
}

#[test]
fn a_coarse_vehicle_goes_as_far_in_one_step() {
    let mut rig = Rig::new();
    let definition = rsz_physics::rig::wagon_definition("wagon").unwrap();
    let placement = rsz_physics::Placement {
        ready: true,
        ..Default::default()
    };
    let fine = rig.add("fine", definition.clone(), &placement, 0.0, false);
    let coarse = rig.add("coarse", definition.clone(), &placement, 1000.0, false);
    let still = rig.add("still", definition, &placement, 1000.0, false);
    rig.fleet.set_detail(coarse, Detail::Coarse);
    rig.fleet.set_detail(still, Detail::Kinematic);
    rig.push(10.0);
    let start = [fine, coarse, still].map(|id| rig.position(id));
    for _ in 0..100 {
        rig.step(FrameTime::of_steps(4));
    }
    let [fine, coarse, still] = [fine, coarse, still].map(|id| rig.position(id));
    let ways = [fine - start[0], coarse - start[1], still - start[2]];
    assert!((ways[0] - ways[1]).abs() < 0.05, "{ways:?}");
    assert_eq!(ways[2], 0.0);
}

#[test]
fn a_train_far_from_everybody_goes_by_its_speed() {
    let (mut rig, ids) = chain(Settings::default(), 3, 0.0);
    for id in &ids {
        rig.fleet.set_detail(*id, Detail::Kinematic);
    }
    assert!(rig.fleet.set_consist_motion(ids[0], 8.0, 0.5));
    // the second one is turned round
    assert_eq!(
        ids.iter().map(|id| speed(&rig, *id)).collect::<Vec<_>>(),
        [8.0, -8.0, 8.0]
    );
    assert_eq!(rig.state(ids[1]).body.acceleration, -0.5);
    let ways: Vec<f64> = ids
        .iter()
        .map(|id| rig.fleet.move_kinematically(*id, 0.5).unwrap())
        .collect();
    assert_eq!(ways, [4.0, -4.0, 4.0]);
    assert_eq!(rig.state(ids[2]).body.distance, 0.004);
}

#[test]
fn what_is_not_written_yet_says_so() {
    let mut rig = Rig::new();
    let id = rig.wagon("wagon");
    rig.push(1.0);
    rig.run(0.02);
    let asked = rig.fleet.take_unported();
    let all: std::collections::BTreeSet<&str> = rsz_physics::unported().into_iter().collect();
    assert!(asked.is_subset(&all));
    assert!(rig.fleet.vehicle(id).is_some());
}
