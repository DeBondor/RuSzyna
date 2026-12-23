// SPDX-License-Identifier: MPL-2.0
//! Every vehicle of a real installation in a train of its own, with all its switches worked at random: nothing panics, every
//! number stays one, and pressures and speeds stay such as trains have.

use std::collections::BTreeMap;

use crate::support::columns::{self, Column, Number};
use crate::support::random::scenario;
use crate::support::scenario::Scenario;
use crate::support::{folder, vehicles};
use rayon::prelude::*;
use rsz_physics::Vehicle;
use rsz_physics::rig::Rig;

/// How long each train goes \[s\].
const SECONDS: f64 = 10.0;
/// How many frames go between two looks at all the numbers.
const LOOK: u64 = 10;

/// The bounds of a value, by the names of the original. The pressures are over that of the air around \[bar\].
const BOUNDS: &[(&str, f64, f64)] = &[
    // trains of up to 100 km/h run into each other here, and a trolley between two of them flies
    ("Vel", 0.0, 400.0),
    ("brakePipe.pressure", -0.1, 11.0),
    ("mainPipe.pressure", -0.1, 13.0),
    ("air.mainReservoirPressure", -0.1, 13.0),
    ("brakes.cylinderPressure", -0.1, 11.0),
    ("brakes.controlReservoirPressure", -0.1, 11.0),
    ("brakes.spring.pressure", -0.1, 13.0),
    ("pantographAir.pressure", -0.1, 13.0),
];

/// What is wrong with a vehicle, by the names of the values.
fn faults(vehicle: &Vehicle, columns: &[Column]) -> Vec<String> {
    let mut faults = Vec::new();
    for (name, value) in columns {
        let number = value(vehicle);
        if !matches!(number, Number::Unknown) && !number.double().is_finite() {
            faults.push(format!("{name} is no number"));
        }
        for (bounded, low, high) in BOUNDS {
            if bounded == name && !(*low..=*high).contains(&number.double()) {
                faults.push(format!("{name} past its bounds"));
            }
        }
    }
    faults
}

/// Runs a scenario; an error tells when a number went astray, and which.
fn run(text: &str, installation: &std::path::Path, columns: &[Column]) -> Result<Rig, String> {
    let look = |frame: u64, rig: &mut Rig| {
        rig.fleet.set_parallel(false);
        if !frame.is_multiple_of(LOOK) {
            return Ok(());
        }
        for vehicle in rig.fleet.vehicles() {
            let faults = faults(vehicle, columns);
            if !faults.is_empty() {
                let name = vehicle.definition().type_name.clone();
                return Err(format!(
                    "{}, of a vehicle {name} at frame {frame}",
                    faults[..faults.len().min(4)].join(", ")
                ));
            }
        }
        Ok(())
    };
    Scenario::parse(text)?.run(installation, look)
}

fn every_vehicle(seeds: u64) {
    let Some(installation) = folder("RSZ_MASZYNA_DIR") else {
        eprintln!("SKIPPED: RSZ_MASZYNA_DIR isn't set");
        return;
    };
    let kinds = vehicles(&installation);
    assert!(kinds.len() > 100, "only {} vehicles", kinds.len());
    let columns = columns::all();
    let runs: Vec<(u64, usize)> = (1..=seeds)
        .flat_map(|seed| (0..kinds.len()).map(move |first| (seed, first)))
        .collect();
    let results: Vec<_> = runs
        .par_iter()
        .map(|(seed, first)| {
            let text = scenario(&kinds, *first, *seed, SECONDS, true);
            let result = run(&text, &installation, &columns);
            result
                .map(|rig| rig.fleet.vehicles().count())
                .map_err(|error| format!("{error}: seed {seed}, vehicle {first} ({})", kinds[*first].0))
        })
        .collect();
    let mut wrong: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut stepped = 0;
    for result in &results {
        match result {
            Ok(count) => stepped += count,
            Err(error) => {
                let kind = error
                    .split(", of a vehicle")
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                wrong.entry(kind).or_insert_with(|| (0, error.clone())).0 += 1;
            }
        }
    }
    println!(
        "{} trains with {stepped} vehicles of {} kinds for {SECONDS} s",
        runs.len(),
        kinds.len()
    );
    for (count, first) in wrong.values() {
        println!("  {count} times: {first}");
    }
    let all = results.iter().filter_map(|result| result.as_ref().err());
    all.take(40).for_each(|error| println!("    {error}"));
    assert!(wrong.is_empty(), "{} kinds of faults", wrong.len());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_vehicle_with_its_switches_worked_at_random() {
    // more of them for a longer look: RSZ_RANDOM_SEEDS=100
    let seeds = std::env::var("RSZ_RANDOM_SEEDS")
        .ok()
        .and_then(|count| count.parse().ok());
    every_vehicle(seeds.unwrap_or(2));
}
