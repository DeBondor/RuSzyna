// SPDX-License-Identifier: MPL-2.0
//! The parts outside which a vehicle has for its wheels, doors, pantographs, wipers, mirrors, steps and buffers: does each stand
//! otherwise once what it stands for is at the other end of its way?
//!
//! For all vehicles of an installation: `cargo test -p rsz-app --lib moving_tests -- --ignored --nocapture`, as in `seen_tests`.

use rsz_model::Motion;
use rsz_vehicle::animation::pantograph::Drive;

use super::seen_tests::{Installation, Tally, Trial};
use crate::content::files::{mount, own_world};

/// The names of the parts of a vehicle which stand the same with everything it has at its other end, and how many it has.
fn stiff(trial: &Trial) -> (Vec<String>, usize) {
    let vehicles = trial.world.simulation.vehicles();
    let parts = &vehicles.vehicle(trial.id).expect("the vehicle").stock.parts;
    let body = vehicles.fleet().vehicle(trial.id).expect("the vehicle");
    let definition = body.definition();
    let mut state = body.state.clone();
    let mut moves = parts.at_rest();
    state.cab.occupied = 1;
    state.traction.crank_angle = 0.0;
    for side in &mut state.doors.sides.0 {
        (side.position, side.step_position) = (0.0, 0.0);
    }
    for arm in &mut state.cab.wipers.arms {
        arm.position = 0.0;
    }
    let rest: Vec<Motion> = parts
        .motions(definition, &state, &moves)
        .map(|(_, motion)| motion)
        .collect();

    let mut ends = Vec::new();
    // each end by itself: the mirrors of both are never out together
    for occupied in [1, -1] {
        state.cab.occupied = occupied;
        state.traction.crank_angle = 1.0;
        for side in &mut state.doors.sides.0 {
            (side.position, side.step_position) = (definition.fiz.doors.range, 1.0);
        }
        for arm in &mut state.cab.wipers.arms {
            arm.position = 1.0;
        }
        for coupler in &mut state.couplers.0 {
            (coupler.deflection, coupler.adapter) = (-0.05, None);
        }
        for mirror in &mut moves.mirrors.0 {
            mirror.position = 1.0;
        }
        let wheels = &mut moves.wheels;
        (wheels.leading, wheels.driving, wheels.trailing) = (30.0, 30.0, 30.0);
        moves.bogies.0 = [2.0; 2];
        let up = Drive {
            active: true,
            pressure: Some(5.0),
        };
        for (arms, measures) in moves.pantographs.iter_mut().zip(&parts.pantographs) {
            arms.wire = arms.height + 1.0;
            for _ in 0..500 {
                arms.step(measures, up, 0.02);
            }
        }
        ends.push(
            parts
                .motions(definition, &state, &moves)
                .map(|(_, motion)| motion)
                .collect::<Vec<_>>(),
        );
    }
    let mut still = Vec::new();
    for (at, part) in parts.all().iter().enumerate() {
        let is_clip = parts.pantographs.iter().any(|measures| measures.clip.is_some());
        if ends.iter().all(|end| end[at] == rest[at]) && !is_clip {
            still.push(part.name.clone());
        }
    }
    (still, parts.all().len())
}

#[test]
fn every_part_of_our_own_vehicles_moves() {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    for vehicle in ["TEK4-007", "TWP2-011", "TWE1-0231"] {
        let trial = Trial::begin(&files, "testowo_jazda.scn", vehicle, 1).expect("a world");
        let (still, all) = stiff(&trial);
        assert!(still.is_empty() && all >= 2, "{vehicle}: {still:?} of {all}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_part_of_any_vehicle_moves() {
    let Some(all) = Installation::find() else { return };
    let (still, lost) = (Tally::default(), Tally::default());
    all.each(1, |label, trial| {
        let Ok(trial) = trial else { return };
        let vehicles = trial.world.simulation.vehicles();
        for name in &vehicles
            .vehicle(trial.id)
            .expect("the vehicle")
            .stock
            .parts
            .missing
        {
            lost.add(name.clone(), label);
        }
        for name in stiff(&trial).0 {
            still.add(name, label);
        }
    });
    lost.print("named in the definition, not in the model");
    still.print("parts which stand still");
}
