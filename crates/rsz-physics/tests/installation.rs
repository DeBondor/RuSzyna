// SPDX-License-Identifier: MPL-2.0
//! Every vehicle definition of a real installation: it becomes a vehicle and is stepped, once all of them on one line and then
//! each in trains of its own with a driver who works everything.

mod support;

#[path = "installation/random.rs"]
mod random;

use std::collections::BTreeMap;

use rayon::prelude::*;
use rsz_physics::rig::Rig;
use rsz_physics::settings::CouplerModel;
use rsz_physics::{FrameTime, Placement, Settings};
use support::{all_definitions, definition, folder};

/// A file which is no vehicle but a part of one, included by others: the original loads it as a vehicle without a mass, whose
/// speed isn't a number after a step.
fn no_vehicle(error: &str) -> bool {
    error.contains("Param: M is 0")
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_definition_can_be_stepped() {
    let Some(installation) = folder("RSZ_MASZYNA_DIR") else {
        eprintln!("SKIPPED: RSZ_MASZYNA_DIR isn't set");
        return;
    };
    let paths = all_definitions(&installation);
    let loaded: Vec<_> = paths
        .par_iter()
        .map(|path| (path, definition(&installation, path)))
        .collect();
    let mut rig = Rig::with(
        Settings {
            couplers: CouplerModel::All,
            ..Settings::default()
        },
        1,
    );
    let (mut errors, mut warnings, mut kinds) = (Vec::new(), Vec::new(), BTreeMap::new());
    for (at, (path, definition)) in loaded.into_iter().enumerate() {
        let definition = match definition {
            Ok(definition) => definition,
            Err(error) => {
                errors.push(error);
                continue;
            }
        };
        warnings.extend(
            definition
                .warnings
                .iter()
                .map(|warning| format!("{path}: {warning}")),
        );
        *kinds.entry(format!("{:?}", definition.engine())).or_insert(0) += 1;
        // half of them roll, the others stand braked; five in a row are near enough to meet
        let place = Placement {
            velocity: if at % 2 == 0 { 8.0 } else { 0.0 },
            ready: at % 2 == 0,
            ..Placement::default()
        };
        rig.add(
            path,
            definition,
            &place,
            if at % 5 == 0 { 300.0 } else { 0.5 },
            at % 3 == 0,
        );
    }
    println!(
        "{} definitions, {} not loaded, {} warnings: {kinds:?}",
        paths.len(),
        errors.len(),
        warnings.len()
    );
    errors
        .iter()
        .chain(&warnings)
        .take(30)
        .for_each(|text| println!("  {text}"));
    let begin = std::time::Instant::now();
    const FRAMES: u32 = 200;
    // on threads of their own, not to wait for those of the other test
    let pool = rayon::ThreadPoolBuilder::new().build().expect("some threads");
    pool.install(|| {
        for _ in 0..FRAMES {
            rig.step(FrameTime::of_steps(2));
        }
    });
    let took = begin.elapsed().as_secs_f64();
    let count = rig.fleet.ids().len();
    println!(
        "  {FRAMES} frames of 2 steps of {count} vehicles in {took:.2} s on {} threads",
        rayon::current_num_threads()
    );
    for vehicle in rig.fleet.vehicles() {
        let body = &vehicle.state.body;
        let numbers = [
            body.velocity,
            body.acceleration,
            body.distance,
            body.forces.total,
            body.wheels.revolutions,
        ];
        assert!(
            numbers.iter().all(|number| number.is_finite()),
            "{}: {numbers:?}",
            vehicle.name()
        );
        assert!(
            body.velocity.abs() < 30.0,
            "{}: {} m/s",
            vehicle.name(),
            body.velocity
        );
    }
    // a snapshot of all of them, there and back
    let snapshot = rig.fleet.snapshot();
    let bytes = postcard::to_stdvec(&snapshot).unwrap();
    println!(
        "  a snapshot of {} bytes, {} for a vehicle",
        bytes.len(),
        bytes.len() / count.max(1)
    );
    assert!(postcard::from_bytes::<rsz_physics::FleetSnapshot>(&bytes).unwrap() == snapshot);
    assert!(errors.iter().all(|error| no_vehicle(error)) && warnings.is_empty());
}
