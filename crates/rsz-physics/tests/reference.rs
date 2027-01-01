// SPDX-License-Identifier: MPL-2.0
//! Whole trains against the original, value by value: the scenarios of `tests/reference` and of tools/cpp-reference, which
//! `tests/reference/run.sh` runs through that program first, and every vehicle of an installation as it is put down.
//!
//! ```text
//! sh crates/rsz-physics/tests/reference/run.sh
//! RSZ_REF_PHYSICS=D:/ruszyna-target/rsz-physics/reference cargo test -p rsz-physics --test reference -- --ignored
//! ```
//!
//! Without the installation or the results there is nothing to compare with. Such a comparison counts as ignored, never as
//! passed, and the last line says how many there were. That is why this file has a harness of its own: a test of the usual one
//! either passes or fails.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use libtest_mimic::{Arguments, Completion, Failed, Trial};
use rayon::prelude::*;
use rsz_core::VehicleId;
use rsz_physics::{Placement, Settings, Vehicle};
use support::columns;
use support::drawn::individual;
use support::replay::{Options, replay};
use support::{all_definitions, definition, folder, summary, written};

/// How far a value may be apart, by a share of the largest one of its column. With the math functions of the C library the
/// original is built with there is no difference in any bit (see "Comparing with the original" in the README.md); with ours
/// the last bits of a power or an exponential are others now and then, and nothing makes much of them.
const LAST_BITS: f64 = 1e-10;
/// The same where the couplers of a train do: how fast its buffers close as it stops comes of the difference of forces which
/// are nearly the same. The furthest apart is 4.3e-7, in `st43_circuit`.
const GROWN_BY_THE_COUPLERS: f64 = 2e-6;

/// The scenarios which have more than the last bits apart.
const LOOSER: &[&str] = &[
    "air_steps",
    "air_valves",
    "diesel_circuits",
    "emergency_brake",
    "eu07_wheelslip",
    "st43_circuit",
    "traction_circuits",
];

/// What the dice decide, which are others there: whether an old hit breaks a coupler and whether a slip hurts the wheels.
const BY_CHANCE: &[(&str, &[&str])] = &[
    ("others_hits_old", BROKEN),
    ("others_hits_monitor", BROKEN),
    ("others_road_old", BROKEN),
    ("eu07_wheelslip", &["DamageFlag"]),
];
const BROKEN: &[&str] = &["Couplers.0.broken", "Couplers.1.broken", "DamageFlag"];

/// Where the installation and the results of the original are, or why there is nothing to compare with.
fn places() -> Result<(PathBuf, PathBuf), String> {
    let place = |variable: &str| {
        folder(variable).ok_or_else(|| format!("{variable} isn't set, or is no folder: nothing was compared"))
    };
    Ok((place("RSZ_MASZYNA_DIR")?, place("RSZ_REF_PHYSICS")?))
}

/// The scenarios, by their names and files.
fn scenarios() -> BTreeMap<String, PathBuf> {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folders = [
        own.join("tests/reference"),
        own.join("../../tools/cpp-reference/scenarios"),
    ];
    let mut found = BTreeMap::new();
    for path in folders
        .iter()
        .filter_map(|folder| folder.read_dir().ok())
        .flatten()
    {
        let path = path.expect("a folder which can be read").path();
        let name = path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        // the steam locomotive runs without a vehicle there: rsz-steam compares it
        if path.extension().is_some_and(|ending| ending == "txt")
            && !["columns", "steam_pt31"].contains(&name)
        {
            found.insert(name.to_owned(), path.clone());
        }
    }
    found
}

fn compare(name: &str, scenario: &Path) -> Result<Completion, Failed> {
    let (installation, results) = match places() {
        Ok(places) => places,
        Err(missing) => return Ok(Completion::ignored_with(missing)),
    };
    let share = if LOOSER.contains(&name) {
        GROWN_BY_THE_COUPLERS
    } else {
        LAST_BITS
    };
    let options = Options {
        installation: &installation,
        share,
        watch: None,
    };
    let outcome = replay(scenario, &results.join(name), &options)
        .map_err(|error| format!("{error}\nrun sh crates/rsz-physics/tests/reference/run.sh {name} first"))?;
    println!("{}", summary(name, &outcome));
    let chance = BY_CHANCE.iter().find(|(scenario, _)| *scenario == name);
    let faults = outcome.faults(share, chance.map_or(&[], |(_, columns)| columns));
    if faults.is_empty() {
        Ok(Completion::Completed)
    } else {
        Err(faults.join("\n").into())
    }
}

/// The definitions which are no vehicles but parts of them, included by others: the original loads one as a vehicle without a
/// mass, whose speed isn't a number after a step.
fn no_vehicle(error: &str) -> bool {
    error.contains("Param: M is 0")
}

/// Every definition becomes the same vehicle, put down as the individual the original drew.
fn put_down() -> Result<Completion, Failed> {
    let (installation, results) = match places() {
        Ok(places) => places,
        Err(missing) => return Ok(Completion::ignored_with(missing)),
    };
    let columns = columns::all();
    let settings = Settings::default();
    let paths = all_definitions(&installation);
    let compared: Vec<Result<(usize, Vec<String>), String>> = paths
        .par_iter()
        .map(|path| {
            let definition = definition(&installation, path)?;
            let theirs = written(&results.join("params").join(format!("{path}.txt")))?;
            let place = Placement {
                ready: true,
                ..Placement::default()
            };
            let individual = individual(&definition, &|name| theirs.get(name).copied())
                .map_err(|error| format!("{path}: {error}"))?;
            let name = definition.type_name.clone();
            let mut vehicle = Vehicle::new(VehicleId(0), name, definition, &place, &settings, 1);
            vehicle.renew(individual, &place, &settings);
            let mut count = 0;
            let mut apart = Vec::new();
            for (name, value) in &columns {
                let Some(theirs) = theirs.get(*name) else { continue };
                count += 1;
                let ours = value(&vehicle);
                if !ours.is(*theirs) && (ours.double() - theirs).abs() > 1e-15 * theirs.abs() {
                    apart.push(format!("{name}: {path} has {}, not {theirs}", ours.double()));
                }
            }
            Ok((count, apart))
        })
        .collect();
    let mut faults: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let (mut vehicles, mut parts, mut values) = (0, 0, 0);
    for result in compared {
        match result {
            Ok((count, apart)) => {
                vehicles += 1;
                values += count;
                for fault in apart {
                    let name = fault.split(':').next().unwrap_or_default().to_owned();
                    faults.entry(name).or_insert((0, fault)).0 += 1;
                }
            }
            Err(error) if no_vehicle(&error) => parts += 1,
            Err(error) => {
                faults.entry("not loaded".to_owned()).or_insert((0, error)).0 += 1;
            }
        }
    }
    println!("params: {vehicles} vehicles, {parts} parts of others, {values} values");
    if vehicles == 0 {
        return Err("no vehicles".into());
    }
    if faults.is_empty() {
        return Ok(Completion::Completed);
    }
    let faults: Vec<String> = faults
        .values()
        .map(|(count, first)| format!("{count} times, first {first}"))
        .collect();
    Err(faults.join("\n").into())
}

fn main() -> ExitCode {
    let arguments = Arguments::from_args();
    let mut trials: Vec<Trial> = scenarios()
        .into_iter()
        .map(|(name, path)| Trial::ignorable_test(name.clone(), move || compare(&name, &path)))
        .collect();
    trials.push(Trial::ignorable_test("params", put_down));
    let trials = trials
        .into_iter()
        .map(|trial| trial.with_ignored_flag(true))
        .collect();
    let conclusion = libtest_mimic::run(&arguments, trials);
    if conclusion.num_ignored > 0 && !arguments.list {
        let why = places()
            .err()
            .unwrap_or_else(|| "they weren't asked for (-- --ignored)".to_owned());
        eprintln!(
            "\nSKIPPED: {} comparisons with the original were NOT done: {why}\n",
            conclusion.num_ignored
        );
    }
    conclusion.exit_code()
}
