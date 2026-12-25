// SPDX-License-Identifier: MPL-2.0
//! The panel of a vehicle in a simulation alone: what it shows, what its buttons do, the log of one vehicle, and other rules while
//! the trains run.

mod common;

use common::{DRIVE, content, run, vehicle};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_physics::VehicleState;
use rsz_sim::{Action, Difficulty, Refusal, Rules, Simulation, Tending};

const ENGINE: &str = "TEK4-007";

fn begin(rules: Rules) -> (Simulation, VehicleId) {
    let mut simulation = Simulation::new(&content(DRIVE), rules);
    simulation.enter_alone("Player", DVec3::new(-5.2, 1.5, 30.0), 0.0);
    run(&mut simulation, 1.0);
    let engine = vehicle(&simulation, ENGINE);
    (simulation, engine)
}

fn body(simulation: &Simulation, id: VehicleId) -> &VehicleState {
    let body = simulation.vehicles().fleet().vehicle(id);
    &body.expect("it is there").state
}

fn place(simulation: &Simulation, id: VehicleId) -> DVec3 {
    let vehicle = simulation.vehicles().vehicle(id);
    vehicle.expect("it is there").state.frame.position
}

fn tend(simulation: &mut Simulation, vehicle: VehicleId, what: Tending) -> Result<(), Refusal> {
    simulation.act_from_afar(rsz_core::PlayerId(0), &Action::Tend { vehicle, what })
}

#[test]
fn the_panel_shows_what_the_physics_has() {
    let (mut simulation, engine) = begin(Rules::default());
    simulation.push_train(engine, 10.0);
    run(&mut simulation, 1.0);
    let seen = simulation.inspect(engine).expect("it is there");
    let state = body(&simulation, engine);
    assert!((seen.motion.speed - state.body.speed).abs() < 1e-9 && seen.motion.speed > 25.0);
    assert_eq!(seen.air.brake_pipe, state.air.brake_pipe.pressure);
    assert_eq!(
        seen.air.main_reservoir,
        Some(state.air.supply.main_reservoir_pressure)
    );
    assert_eq!(seen.motion.position, place(&simulation, engine).to_array());
    assert!(seen.engine.is_some() && seen.motion.mass > 1000.0 && seen.motion.adhesion > 0.05);
    assert!(simulation.inspect(VehicleId(9999)).is_none());
}

#[test]
fn the_buttons_break_fill_and_mend() {
    let (mut simulation, engine) = begin(Rules::default());
    assert_eq!(tend(&mut simulation, engine, Tending::FillReservoir), Ok(()));
    run(&mut simulation, 0.1);
    let pressure = body(&simulation, engine).air.supply.main_reservoir_pressure;
    assert!((pressure - 8.0).abs() < 0.2, "{pressure}");
    simulation.push_train(engine, 12.0);
    assert_eq!(
        tend(&mut simulation, engine, Tending::Shift(500.0)),
        Err(Refusal::Moving)
    );
    assert_eq!(tend(&mut simulation, engine, Tending::BreakPipe), Ok(()));
    run(&mut simulation, 5.0);
    let state = body(&simulation, engine);
    assert!(state.air.brakes.alarm_chain);
    assert!(
        state.air.brake_pipe.pressure < 1.0,
        "{}",
        state.air.brake_pipe.pressure
    );
    let moving = state.body.velocity.abs();
    assert_eq!(
        simulation.act_from_afar(rsz_core::PlayerId(0), &Action::Repair(engine)),
        Ok(())
    );
    simulation.step();
    let state = body(&simulation, engine);
    assert!(!state.air.brakes.alarm_chain);
    assert!(state.body.velocity.abs() < 0.1, "stopped from {moving}");
    for on in [true, false] {
        assert_eq!(tend(&mut simulation, engine, Tending::Releasers(on)), Ok(()));
        assert_eq!(simulation.inspect(engine).map(|seen| seen.releaser), Some(on));
    }
    // it has no generator set with a tank
    assert_eq!(
        tend(&mut simulation, engine, Tending::Refuel),
        Err(Refusal::NothingToDo)
    );
}

#[test]
fn a_train_goes_back_to_where_it_began() {
    let (mut simulation, engine) = begin(Rules::default());
    let track = simulation.first_track(engine).expect("the scenery puts it there");
    let begun = place(&simulation, engine);
    simulation.push_train(engine, 15.0);
    run(&mut simulation, 8.0);
    assert!(place(&simulation, engine).distance(begun) > 40.0);
    assert_eq!(tend(&mut simulation, engine, Tending::ToStart), Ok(()));
    run(&mut simulation, 0.1);
    let on = simulation.vehicles().vehicle(engine).and_then(|own| own.track());
    assert_eq!(on, Some(track));
    let back = place(&simulation, engine);
    let start = simulation
        .network()
        .track(track)
        .expect("there")
        .path(0)
        .point_at(0.0);
    assert!(back.distance(start) < 60.0, "{back} by a track from {start}");
}

#[test]
fn the_physics_of_one_vehicle_is_written_with_a_driver_or_without() {
    let (mut simulation, engine) = begin(Rules::default());
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("panel-log");
    let _ = std::fs::remove_dir_all(&folder);
    let without = simulation
        .vehicles()
        .ids()
        .into_iter()
        .find(|id| simulation.driver(*id).is_none())
        .expect("a wagon");
    for id in [engine, without] {
        let path = simulation.log_vehicle(id, &folder).expect("it can be written");
        assert_eq!(simulation.vehicle_log(id), Some(&*path));
        run(&mut simulation, 2.0);
        let ended = simulation.end_vehicle_log(id).expect("it was on");
        assert_eq!((ended.path.clone(), ended.fault), (path, None));
        let text = std::fs::read_to_string(&ended.path).expect("a text");
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some(rsz_ai::physics_log::HEADER));
        let rows: Vec<_> = lines.map(rsz_record::tape::TapeRow::parse).collect();
        // one at once, and then twenty a second
        assert!((40..=42).contains(&rows.len()), "{} lines", rows.len());
        assert!(rows.iter().all(Option::is_some));
    }
    assert!(simulation.end_vehicle_log(engine).is_none());
    assert!(simulation.log_vehicle(VehicleId(9999), &folder).is_err());
}

#[test]
fn other_rules_hold_at_once_and_nothing_jumps() {
    let (mut simulation, engine) = begin(Rules::of(Difficulty::Usual));
    let train: Vec<VehicleId> = simulation
        .vehicles()
        .ids()
        .into_iter()
        .filter(|id| simulation.vehicles().same_train(engine, *id))
        .collect();
    simulation.push_train(engine, 10.0);
    run(&mut simulation, 2.0);
    let ids = simulation.vehicles().ids();
    let mut before: Vec<(DVec3, f64)> = Vec::new();
    for difficulty in [
        Difficulty::Easy,
        Difficulty::Real,
        Difficulty::Usual,
        Difficulty::Real,
    ] {
        simulation.set_rules(Rules::of(difficulty));
        let wanted = Rules::of(difficulty);
        let physics = simulation.vehicles().fleet().settings();
        assert_eq!(physics.crash_damage, wanted.physics.crash_damage);
        assert_eq!(physics.couplers, wanted.physics.couplers);
        assert_eq!(physics.weather.enabled, wanted.physics.weather.enabled);
        assert!(!physics.load_weights.is_empty() || simulation.rules().physics.load_weights.is_empty());
        assert_eq!(
            simulation.vehicles().settings().live_wires,
            wanted.vehicles.live_wires
        );
        assert_eq!(simulation.rules().animals, wanted.animals);
        for _ in 0..50 {
            before.clear();
            before.extend(
                train
                    .iter()
                    .map(|id| (place(&simulation, *id), body(&simulation, *id).body.velocity)),
            );
            simulation.step();
            for (id, (place_before, speed_before)) in train.iter().zip(&before) {
                let went = place(&simulation, *id).distance(*place_before);
                let speed = body(&simulation, *id).body.velocity;
                assert!(went < 0.25, "{difficulty:?}: {went} m in a frame");
                assert!((speed - speed_before).abs() < 0.1, "{difficulty:?}: {speed}");
            }
        }
    }
    assert_eq!(simulation.vehicles().ids(), ids);
}

#[test]
fn the_same_rules_once_more_change_nothing() {
    let (mut one, engine) = begin(Rules::default());
    let (mut other, _) = begin(Rules::default());
    for simulation in [&mut one, &mut other] {
        simulation.push_train(engine, 8.0);
        run(simulation, 1.0);
    }
    one.set_rules(Rules::default());
    run(&mut one, 3.0);
    run(&mut other, 3.0);
    let bytes = |simulation: &Simulation| {
        let state = simulation.save().expect("it can be saved");
        state.to_bytes().expect("and written")
    };
    assert!(bytes(&one) == bytes(&other));
}

#[test]
fn a_friction_an_event_gave_stays_until_another_is_chosen() {
    let (mut simulation, _) = begin(Rules::default());
    let mut rules = simulation.rules().clone();
    rules.animals = false;
    simulation.set_rules(rules.clone());
    assert_eq!(simulation.vehicles().settings().friction, 1.0);
    rules.vehicles.friction = 0.5;
    simulation.set_rules(rules.clone());
    assert_eq!(simulation.vehicles().settings().friction, 0.5);
    rules.vehicles.friction = f32::NAN;
    simulation.set_rules(rules);
    assert_eq!(simulation.vehicles().settings().friction, 0.5);
}
