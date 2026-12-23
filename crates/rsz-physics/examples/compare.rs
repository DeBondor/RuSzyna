// SPDX-License-Identifier: MPL-2.0
//! Does the scenarios of tools/cpp-reference again with the same vehicles and the same order of calls, and tells where our
//! physics parts with the original: the first step and value, then the largest difference of each value.
//!
//! ```text
//! cargo run -p rsz-physics --example compare --release -- [option]... <scenario.txt>...
//!   --results <folder>   what the original made of them (tests/reference/run.sh), else RSZ_REF_PHYSICS
//!   --share <number>     differences below this share of the largest value of a column don't count, else 1e-9
//!   --all                every column, not only those which are apart by more than that
//!   --exact              the partings in the last bits too
//!   --not-compared       the columns of the original nobody here has a value for
//!   --write-random <folder> <seed> <seconds>
//!                        writes a scenario made by dice for every vehicle of the installation there, and does nothing else
//!   --alone              without the original, by the text of the scenarios alone: to look at the values of --dump
//!   --sources            for the vehicles below `docs` of RSZ_CPP_DIR only
//!   --more               with the operations tools/cpp-reference hasn't got too
//!   --dump <column>...   these values of ours in every frame, as a table; the last option before `--` and the scenarios
//! ```
//!
//! The installation is that of RSZ_MASZYNA_DIR, the definitions named `cpp:` those of RSZ_CPP_DIR.

#[path = "../tests/support/mod.rs"]
mod support;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rayon::prelude::*;
use rsz_physics::rig::Rig;
use support::columns::{self, Column};
use support::replay::{Options, Outcome, replay};
use support::scenario::Scenario;
use support::{folder, random, summary, vehicles, vehicles_of_the_sources};

/// How many partings are told.
const TOLD: usize = 12;

#[derive(Default)]
struct Arguments {
    results: Option<PathBuf>,
    share: f64,
    all: bool,
    exact: bool,
    not_compared: bool,
    dump: Vec<String>,
    random: Option<(PathBuf, u64, f64)>,
    more: bool,
    alone: bool,
    sources: bool,
    scenarios: Vec<PathBuf>,
}

fn arguments() -> Result<Arguments, String> {
    let mut read = Arguments {
        results: folder("RSZ_REF_PHYSICS"),
        share: 1e-9,
        ..Arguments::default()
    };
    let mut words = std::env::args().skip(1).peekable();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--results" => read.results = Some(words.next().ok_or("--results needs a folder")?.into()),
            "--share" => {
                let share = words.next().ok_or("--share needs a number")?;
                read.share = share.parse().map_err(|_| format!("not a number: {share}"))?;
            }
            "--all" => read.all = true,
            "--exact" => read.exact = true,
            "--not-compared" => read.not_compared = true,
            "--write-random" => {
                let mut next = || {
                    words
                        .next()
                        .ok_or("--write-random needs a folder, a seed and seconds")
                };
                let (folder, seed, seconds) = (next()?.into(), next()?, next()?);
                let seed = seed.parse().map_err(|_| format!("not a seed: {seed}"))?;
                let seconds = seconds.parse().map_err(|_| format!("not a time: {seconds}"))?;
                read.random = Some((folder, seed, seconds));
            }
            "--more" => read.more = true,
            "--alone" => read.alone = true,
            "--sources" => read.sources = true,
            "--dump" => {
                while let Some(column) = words.next_if(|word| !word.starts_with("--")) {
                    read.dump.push(column);
                }
            }
            "--" => {}
            path => read.scenarios.push(path.into()),
        }
    }
    if read.scenarios.is_empty() && read.random.is_none() {
        return Err("no scenario given".to_owned());
    }
    Ok(read)
}

/// The columns named, in the order they are named in.
fn wanted(given: &Arguments) -> Vec<Column> {
    let all = columns::all();
    let column = |wanted: &String| all.iter().find(|(name, _)| name == wanted).copied();
    given.dump.iter().filter_map(column).collect()
}

/// Prints the values of every vehicle.
fn dump(frame: u64, rig: &Rig, wanted: &[Column]) {
    for vehicle in rig.fleet.vehicles() {
        let values: Vec<String> = wanted
            .iter()
            .map(|(_, value)| value(vehicle).double().to_string())
            .collect();
        println!("{frame},{},{}", vehicle.name(), values.join(","));
    }
}

fn run_alone(scenario: &Path, given: &Arguments, installation: &Path) -> Result<(), String> {
    let wanted = wanted(given);
    let look = |frame: u64, rig: &mut Rig| {
        dump(frame, rig, &wanted);
        Ok(())
    };
    Scenario::read(scenario)?.run(installation, look).map(|_| ())
}

fn run(scenario: &Path, given: &Arguments, installation: &Path, results: &Path) -> Result<Outcome, String> {
    let name = scenario.file_stem().ok_or("a scenario without a name")?;
    let wanted = wanted(given);
    let watch = |frame: u64, rig: &Rig| dump(frame, rig, &wanted);
    let options = Options {
        installation,
        share: given.share,
        watch: (!wanted.is_empty()).then_some(&watch),
    };
    replay(scenario, &results.join(name), &options)
}

fn tell(scenario: &Path, given: &Arguments, outcome: &Outcome) {
    println!("{}", summary(&scenario.display().to_string(), outcome));
    for other in outcome.other_results.iter().take(TOLD) {
        println!("  another result: {other}");
    }
    let tell_partings = |title: &str, over| {
        let partings = outcome.partings(over);
        if !partings.is_empty() {
            println!("  {title}");
        }
        for (name, apart) in partings.iter().take(TOLD) {
            println!("    {name}: {apart}");
        }
    };
    if given.exact {
        tell_partings("first apart at all:", false);
    }
    tell_partings(
        &format!("first apart by more than {:e} of the largest:", given.share),
        true,
    );
    let mut columns: Vec<_> = outcome
        .columns
        .iter()
        .filter(|(_, difference)| given.all || difference.share() > given.share)
        .collect();
    columns.sort_by(|(_, one), (_, other)| other.share().total_cmp(&one.share()));
    if !columns.is_empty() {
        println!(
            "  {:<44}{:>8}{:>8}{:>10}{:>11}{:>11}  where",
            "value", "compared", "the same", "share", "apart by", "of up to"
        );
    }
    for (name, difference) in columns {
        let worst = difference.worst.as_ref();
        println!(
            "  {name:<44}{:>8}{:>8}{:>10.1e}{:>11.2e}{:>11.2e}  {}",
            difference.values,
            difference.exact,
            difference.share(),
            worst.map_or(0.0, support::replay::Apart::by),
            difference.largest,
            worst.map_or_else(String::new, |apart| format!(
                "{:.2} s {}",
                apart.time, apart.vehicle
            )),
        );
    }
    if given.not_compared {
        println!("  not compared: {}", outcome.not_compared.join(" "));
    }
}

/// Writes a scenario for every vehicle there is, named by its place in the list.
fn write_random(
    installation: &Path,
    folder: &Path,
    seed: u64,
    seconds: f64,
    given: &Arguments,
) -> std::io::Result<()> {
    let more = given.more;
    let mut kinds = vehicles(installation);
    let begin = if given.sources { kinds.len() } else { 0 };
    kinds.extend(vehicles_of_the_sources(installation));
    std::fs::create_dir_all(folder)?;
    for first in begin..kinds.len() {
        let text = random::scenario(&kinds, first, seed, seconds, more);
        std::fs::write(folder.join(format!("random_{first:04}.txt")), text)?;
    }
    println!("{} scenarios in {}", kinds.len() - begin, folder.display());
    Ok(())
}

fn main() -> ExitCode {
    let given = match arguments() {
        Ok(given) => given,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    if let (Some(installation), Some((folder, seed, seconds))) = (folder("RSZ_MASZYNA_DIR"), &given.random) {
        return match write_random(&installation, folder, *seed, *seconds, &given) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    if let (Some(installation), true) = (folder("RSZ_MASZYNA_DIR"), given.alone) {
        for scenario in &given.scenarios {
            if let Err(error) = run_alone(scenario, &given, &installation) {
                eprintln!("{}: {error}", scenario.display());
                return ExitCode::FAILURE;
            }
        }
        return ExitCode::SUCCESS;
    }
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), given.results.clone()) else {
        eprintln!("nothing to compare with: set RSZ_MASZYNA_DIR, and RSZ_REF_PHYSICS or --results");
        return ExitCode::FAILURE;
    };
    let runs: Vec<_> = given
        .scenarios
        .par_iter()
        .map(|scenario| run(scenario, &given, &installation, &results))
        .collect();
    let mut well = true;
    for (scenario, outcome) in given.scenarios.iter().zip(&runs) {
        match outcome {
            Ok(outcome) => {
                well &= outcome.faults(given.share, &[]).is_empty();
                tell(scenario, &given, outcome);
            }
            Err(error) => {
                well = false;
                println!("{}: {error}", scenario.display());
            }
        }
    }
    if well {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
