// SPDX-License-Identifier: MPL-2.0
//! A run of tools/cpp-reference done again by our physics, and how far the numbers are apart.
//!
//! The run writes the state of the vehicles as `<scenario>.csv` and every operation it did as `<scenario>.ops.csv`; the
//! operations are done here at the same frames. What is compared is up to the test: columns by the names of the C++.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use rsz_core::VehicleId;
use rsz_physics::Vehicle;
use rsz_physics::rig::Rig;

use super::operations::operate;
use super::scenario::Scenario;

/// A value of the vehicle by its name in the original. The numbers of the original are read from the shortest text which gives
/// the same bits back.
pub type Column = (&'static str, fn(&Vehicle) -> f64);

/// How far a column is apart.
#[derive(Clone, Debug, Default)]
pub struct Difference {
    /// How many values were compared.
    pub values: usize,
    /// How many have the same bits.
    pub exact: usize,
    /// The largest difference, and where it was.
    pub worst: f64,
    /// The time \[s\] and the vehicle of it.
    pub at: (f64, String),
    /// The largest value of the original, without a sign.
    pub largest: f64,
}

/// What came out of a replay.
#[derive(Debug, Default)]
pub struct Outcome {
    /// By the columns.
    pub columns: BTreeMap<&'static str, Difference>,
    /// The operations, and those of them with another result than in the original.
    pub operations: (usize, Vec<String>),
    /// The parts which were asked for and aren't written yet.
    pub unported: BTreeSet<&'static str>,
}

impl Outcome {
    /// The table of the differences.
    pub fn print(&self, scenario: &str) {
        println!(
            "{scenario}: {} operations, {} with another result",
            self.operations.0,
            self.operations.1.len()
        );
        for other in self.operations.1.iter().take(10) {
            println!("  {other}");
        }
        println!(
            "  {:<34}{:>8}{:>8}{:>12}{:>12}  at",
            "column", "values", "exact", "worst", "of up to"
        );
        for (name, difference) in &self.columns {
            let Difference {
                values,
                exact,
                worst,
                at,
                largest,
            } = difference;
            println!(
                "  {name:<34}{values:>8}{exact:>8}{worst:>12.3e}{largest:>12.3e}  {:.2} s {}",
                at.0, at.1
            );
        }
        if !self.unported.is_empty() {
            println!(
                "  not written yet: {}",
                self.unported.iter().copied().collect::<Vec<_>>().join(", ")
            );
        }
    }

    /// Fails if a column is further apart than allowed, by a share of its largest value.
    pub fn assert_within(&self, share: f64) {
        for (name, difference) in &self.columns {
            assert!(difference.values > 0, "nothing of {name} was compared");
            let allowed = share * difference.largest;
            assert!(
                difference.worst <= allowed,
                "{name}: {difference:?}, allowed {allowed:e}"
            );
        }
    }
}

/// An operation of the run.
struct Done {
    frame: u64,
    target: String,
    operation: String,
    arguments: String,
    result: String,
}

fn read_operations(path: &Path) -> Vec<Done> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let done = |line: &str| {
        let mut cells = line.split(',');
        let mut next = || cells.next().unwrap_or_default().to_owned();
        let frame = next().parse().unwrap_or_default();
        let _time = next();
        Done {
            frame,
            target: next(),
            operation: next(),
            arguments: next(),
            result: next(),
        }
    };
    text.lines().skip(1).map(done).collect()
}

/// The rows of the run: by the frame and the vehicle, the values of the columns.
struct Rows {
    header: HashMap<String, usize>,
    lines: Vec<Vec<String>>,
}

impl Rows {
    fn read(path: &Path) -> Self {
        let text =
            std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut lines = text
            .lines()
            .map(|line| line.split(',').map(str::to_owned).collect::<Vec<_>>());
        let header = lines.next().unwrap_or_default();
        Self {
            header: header
                .into_iter()
                .enumerate()
                .map(|(at, name)| (name, at))
                .collect(),
            lines: lines.collect(),
        }
    }

    fn value(&self, line: &[String], name: &str) -> Option<f64> {
        line.get(*self.header.get(name)?)?.parse().ok()
    }
}

/// Does a scenario again. `scenarios` has its text, `results` what the original made of it. `prepare` sets a vehicle up once
/// it is put down, by the values the original has at the start: what the dice gave, mostly.
pub fn replay(
    name: &str,
    scenarios: &Path,
    results: &Path,
    installation: &Path,
    columns: &[Column],
    prepare: impl Fn(&mut Vehicle, &dyn Fn(&str) -> Option<f64>),
) -> Outcome {
    let mut scenario = Scenario::read(&scenarios.join(format!("{name}.txt")));
    let rows = Rows::read(&results.join(format!("{name}.csv")));
    let done = read_operations(&results.join(format!("{name}.ops.csv")));
    let unknown: Vec<_> = columns
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !rows.header.contains_key(*name))
        .collect();
    assert!(
        unknown.is_empty(),
        "{name}.csv has no {unknown:?}: name them in the columns.txt of the run"
    );
    let (mut rig, names) = scenario.rig(installation);
    let mut outcome = Outcome::default();
    let mut lines = rows.lines.iter().peekable();
    let of = |wanted: &str| names.iter().find(|(name, _)| name == wanted).map(|(_, id)| *id);

    for line in rows.lines.iter().take(names.len()) {
        if let Some(id) = line.get(2).and_then(|name| of(name)) {
            prepare(rig.vehicle_mut(id), &|column| rows.value(line, column));
        }
    }
    let frames = (scenario.duration / scenario.frame.total()).round() as u64;
    let mut waiting = done.iter().skip(scenario.done_before()).peekable();
    for frame in 0..=frames {
        while let Some(line) = lines.next_if(|line| line[0].parse() == Ok(frame)) {
            if let Some(id) = of(&line[2]) {
                compare(&mut outcome, &rig, id, &rows, line, columns);
            }
        }
        while let Some(done) = waiting.next_if(|done| done.frame == frame) {
            let words: Vec<&str> = done.arguments.split_whitespace().collect();
            if done.operation == "set" {
                let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
                scenario.change(&mut rig, &done.target, &words);
                continue;
            }
            let Some(id) = of(&done.target) else { continue };
            let Some(result) = operate(&mut rig, id, &done.operation, &words) else {
                continue;
            };
            outcome.operations.0 += 1;
            // some of the originals give nothing back
            let alike = done.result.is_empty() || result == Ok(done.result == "1");
            if !alike {
                outcome.operations.1.push(format!(
                    "frame {frame}: {} {} {}: {}, ours {result:?}",
                    done.target, done.operation, done.arguments, done.result
                ));
            }
        }
        if frame < frames {
            rig.step(scenario.frame);
        }
    }
    outcome.unported = rig.fleet.take_unported();
    outcome
}

fn compare(
    outcome: &mut Outcome,
    rig: &Rig,
    id: VehicleId,
    rows: &Rows,
    line: &[String],
    columns: &[Column],
) {
    let Some(vehicle) = rig.fleet.vehicle(id) else {
        return;
    };
    let time = line[1].parse().unwrap_or_default();
    let mut add = |name: &'static str, ours: f64| {
        let Some(theirs) = rows.value(line, name) else {
            return;
        };
        let difference = outcome.columns.entry(name).or_default();
        difference.values += 1;
        difference.largest = difference.largest.max(theirs.abs());
        // a zero with a sign is a zero
        if ours == theirs {
            difference.exact += 1;
            return;
        }
        let apart = (ours - theirs).abs();
        if apart > difference.worst || apart.is_nan() {
            difference.worst = if apart.is_nan() { f64::INFINITY } else { apart };
            difference.at = (time, line[2].clone());
        }
    };
    add("position", rig.position(id));
    for (name, value) in columns {
        add(name, value(vehicle));
    }
}
