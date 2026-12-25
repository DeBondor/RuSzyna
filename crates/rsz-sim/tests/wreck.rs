// SPDX-License-Identifier: MPL-2.0
//! Cars which are wrecks lie in the way of those who come behind them.

mod common;

use common::{WALK, content, run, vehicle};
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_physics::collisions::is_road_wreck;
use rsz_sim::{Action, Rules, Simulation};

/// A car on the road over the level crossing, with a driver, at a speed \[km/h\].
fn car(name: &str, track: &str, offset: f64, speed: f64) -> Action {
    Action::Spawn(format!(
        "trainset none te_droga_przejazd_{track} {offset} {speed}
        node -1 0 {name} dynamic testowo none auto 0 headdriver 0 0 enddynamic
        endtrainset"
    ))
}

/// Testowo with cars.
fn begun(cars: &[Action]) -> Simulation {
    let mut simulation = Simulation::new(&content(WALK), Rules::default());
    simulation.enter_alone("Somebody", DVec3::new(-4.1, 1.2, 53.0), 0.0);
    for car in cars {
        simulation.act(PlayerId(0), car).expect("there is room");
    }
    simulation
}

/// Along the road from the west to the crossing \[m\].
fn along(simulation: &Simulation, id: VehicleId) -> f64 {
    let vehicle = simulation.vehicles().vehicle(id).expect("there");
    let crossing = DVec3::new(-242.1, 4.52, 1100.8);
    (vehicle.state.frame.position - crossing).dot(DVec3::new(-0.7755, 0.0, -0.6314))
}

#[test]
fn who_comes_behind_waits_at_the_wrecks_on_the_road() {
    let coming = car("NEXT", "04", 5.0, 40.0);
    let mut open = begun(std::slice::from_ref(&coming));
    let next = vehicle(&open, "NEXT");
    let start = along(&open, next);
    run(&mut open, 30.0);
    let gone = along(&open, next);
    assert!(gone > start + 80.0, "from {start} to {gone}");

    let mut blocked = begun(&[car("FIRST", "07", 15.0, 0.0), car("SECOND", "07", 5.0, 0.0)]);
    let [first, second] = ["FIRST", "SECOND"].map(|name| vehicle(&blocked, name));
    blocked.push_train(second, 20.0);
    run(&mut blocked, 3.0);
    for id in [first, second] {
        let state = &blocked.vehicles().fleet().vehicle(id).expect("there").state;
        assert!(
            is_road_wreck(state) && state.off_track.active,
            "{}",
            along(&blocked, id)
        );
    }
    blocked.act(PlayerId(0), &coming).expect("there is room");
    let next = vehicle(&blocked, "NEXT");
    run(&mut blocked, 60.0);
    let (next_at, wreck) = (along(&blocked, next), along(&blocked, second));
    assert!(next_at > start + 5.0, "it came nearer: from {start} to {next_at}");
    assert!(
        (4.0..20.0).contains(&(wreck - next_at)),
        "{next_at} behind {wreck}"
    );
    let body = blocked.vehicles().fleet().vehicle(next).expect("there");
    assert!(body.state.body.speed < 0.1 && !is_road_wreck(&body.state));
}
