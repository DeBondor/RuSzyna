// SPDX-License-Identifier: MPL-2.0
//! A run of tools/cpp-reference done again by our physics, and how far the numbers are apart.
//!
//! The run writes the state of the vehicles as `<scenario>.csv` and every operation it did as `<scenario>.ops.csv`; the
//! operations are done here at the same frames. All values of [`columns`](super::columns) the run wrote are compared.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::Path;

use rsz_core::VehicleId;
use rsz_physics::Vehicle;
use rsz_physics::rig::Rig;

use super::columns::{self, Column, Number};
use super::operations::operate;
use super::scenario::Scenario;

/// Less than this apart is as good as the same, in whatever unit: the ice on a brake melts to 1e-20 of it, and the last bits of
/// that say nothing.
const NOTHING: f64 = 1e-12;

/// A value which isn't the same.
#[derive(Clone, Debug)]
pub struct Apart {
    pub frame: u64,
    /// \[s\]
    pub time: f64,
    pub vehicle: String,
    pub ours: f64,
    pub theirs: f64,
}

impl Apart {
    pub fn by(&self) -> f64 {
        let apart = (self.ours - self.theirs).abs();
        if apart.is_nan() { f64::INFINITY } else { apart }
    }
}

impl fmt::Display for Apart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:.2} s (frame {}) {}: {}, the original {}",
            self.time, self.frame, self.vehicle, self.ours, self.theirs
        )
    }
}

/// How far a column is apart.
#[derive(Clone, Debug, Default)]
pub struct Difference {
    /// How many values were compared.
    pub values: usize,
    /// How many are the very same.
    pub exact: usize,
    /// The first which isn't.
    pub first: Option<Apart>,
    /// The first which is apart by more than the share the replay was given.
    pub first_over: Option<Apart>,
    /// The one furthest apart.
    pub worst: Option<Apart>,
    /// The largest value of the original, without a sign.
    pub largest: f64,
}

impl Difference {
    fn add(&mut self, share: f64, ours: Number, theirs: f64, place: impl FnOnce() -> (u64, f64, String)) {
        self.values += 1;
        self.largest = self.largest.max(theirs.abs());
        if ours.is(theirs) {
            self.exact += 1;
            return;
        }
        if (ours.double() - theirs).abs() < NOTHING {
            return;
        }
        let (frame, time, vehicle) = place();
        let ours = ours.double();
        let apart = Apart {
            frame,
            time,
            vehicle,
            ours,
            theirs,
        };
        // the largest so far is what it is measured by, for the largest of all isn't known yet
        if self.first_over.is_none() && apart.by() > share * self.largest {
            self.first_over = Some(apart.clone());
        }
        if self.first.is_none() {
            self.first = Some(apart.clone());
        }
        if self.worst.as_ref().is_none_or(|worst| apart.by() > worst.by()) {
            self.worst = Some(apart);
        }
    }

    /// The largest difference, against the largest value of the column.
    pub fn share(&self) -> f64 {
        match &self.worst {
            None => 0.0,
            Some(worst) if self.largest > 0.0 => worst.by() / self.largest,
            Some(_) => f64::INFINITY,
        }
    }
}

/// What came out of a replay.
#[derive(Debug, Default)]
pub struct Outcome {
    /// By the columns.
    pub columns: BTreeMap<&'static str, Difference>,
    /// How many operations were done.
    pub operations: usize,
    /// Those of them with another result than in the original.
    pub other_results: Vec<String>,
    /// The columns of the run nobody here has a value for.
    pub not_compared: Vec<String>,
}

impl Outcome {
    /// How many values were compared, and how many of them are the very same.
    pub fn counts(&self) -> (usize, usize) {
        let sum = |count: fn(&Difference) -> usize| self.columns.values().map(count).sum();
        (sum(|one| one.values), sum(|one| one.exact))
    }

    /// The column furthest apart, against its largest value.
    pub fn worst(&self) -> Option<(&'static str, &Difference)> {
        let columns = self.columns.iter().map(|(name, difference)| (*name, difference));
        columns
            .filter(|(_, difference)| difference.worst.is_some())
            .max_by(|(_, one), (_, other)| one.share().total_cmp(&other.share()))
    }

    /// The columns by the time they part, the first ones first: at all, or by more than the share of the replay.
    pub fn partings(&self, over: bool) -> Vec<(&'static str, &Apart)> {
        let mut partings = Vec::new();
        for (name, difference) in &self.columns {
            let first = if over {
                &difference.first_over
            } else {
                &difference.first
            };
            partings.extend(first.as_ref().map(|apart| (*name, apart)));
        }
        partings.sort_by_key(|(_, apart)| apart.frame);
        partings
    }

    /// Why the run isn't within a share of the largest value of each column; nothing if it is.
    pub fn faults(&self, share: f64, but: &[&str]) -> Vec<String> {
        let mut faults = self.other_results.clone();
        if self.counts().0 == 0 {
            faults.push("nothing was compared".to_owned());
        }
        for (name, difference) in &self.columns {
            if difference.share() > share && !but.contains(name) {
                let worst = difference
                    .worst
                    .as_ref()
                    .map_or_else(String::new, ToString::to_string);
                faults.push(format!(
                    "{name}: apart by {:.1e} of its largest value, at {worst}",
                    difference.share()
                ));
            }
        }
        faults
    }
}

/// An operation of the run.
struct Done<'a> {
    frame: u64,
    target: &'a str,
    operation: &'a str,
    arguments: &'a str,
    result: &'a str,
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn operations(text: &str) -> Vec<Done<'_>> {
    let mut done = Vec::new();
    for line in text.lines().skip(1) {
        let mut cells = line.split(',');
        let mut next = || cells.next().unwrap_or_default();
        let frame = next().parse().unwrap_or_default();
        let _time = next();
        done.push(Done {
            frame,
            target: next(),
            operation: next(),
            arguments: next(),
            result: next(),
        });
    }
    done
}

/// A row of the run.
struct Row<'a> {
    frame: u64,
    time: f64,
    vehicle: &'a str,
    position: &'a str,
    /// The cells after those four.
    values: std::str::Split<'a, char>,
}

impl<'a> Row<'a> {
    fn of(line: &'a str) -> Option<Self> {
        let mut values = line.split(',');
        Some(Self {
            frame: values.next()?.parse().ok()?,
            time: values.next()?.parse().ok()?,
            vehicle: values.next()?,
            position: values.next()?,
            values,
        })
    }
}

/// What a replay is told besides its scenario.
pub struct Options<'a> {
    /// The installation the vehicles are read from.
    pub installation: &'a Path,
    /// Differences up to this share of the largest value of a column aren't [`Difference::first_over`].
    pub share: f64,
    /// Looks at the vehicles before every frame, after the operations.
    pub watch: Option<&'a dyn Fn(u64, &Rig)>,
}

/// Does a scenario again. `scenario` is its text, `results` the path of what the original made of it, without `.csv`.
pub fn replay(scenario: &Path, results: &Path, options: &Options<'_>) -> Result<Outcome, String> {
    let mut scenario = Scenario::read(scenario)?;
    let rows = read(&results.with_extension("csv"))?;
    let done = read(&results.with_extension("ops.csv"))?;
    let done = operations(&done);
    let mut lines = rows.lines();
    let header: Vec<&str> = lines.next().unwrap_or_default().split(',').skip(4).collect();
    let known: HashMap<&str, Column> = columns::all()
        .into_iter()
        .map(|column| (column.0, column))
        .collect();
    let compared: Vec<Option<Column>> = header.iter().map(|name| known.get(name).copied()).collect();
    let mut outcome = Outcome {
        not_compared: header
            .iter()
            .filter(|name| !known.contains_key(*name))
            .map(|name| (*name).to_owned())
            .collect(),
        ..Outcome::default()
    };

    let count = scenario.orders.len();
    let starts: Vec<Vec<&str>> = lines
        .clone()
        .take(count)
        .map(|line| line.split(',').skip(4).collect())
        .collect();
    let first = |vehicle: usize, name: &str| -> Option<f64> {
        let column = header.iter().position(|column| *column == name)?;
        starts.get(vehicle)?.get(column)?.parse().ok()
    };
    let (mut rig, names) = scenario.rig(options.installation, Some(&first))?;
    let of = |wanted: &str| names.iter().find(|(name, _)| name == wanted).map(|(_, id)| *id);

    let frames = (scenario.duration / scenario.frame.total()).round() as u64;
    let mut rows = lines.filter_map(Row::of).peekable();
    let mut waiting = done.iter().skip(scenario.done_before()).peekable();
    for frame in 0..=frames {
        while let Some(row) = rows.next_if(|row| row.frame == frame) {
            if let Some(id) = of(row.vehicle) {
                compare(&mut outcome, &rig, id, row, &compared, options.share);
            }
        }
        while let Some(done) = waiting.next_if(|done| done.frame == frame) {
            let words: Vec<&str> = done.arguments.split_whitespace().collect();
            if done.operation == "set" {
                scenario.change(&mut rig, done.target, &words)?;
                continue;
            }
            let Some(id) = of(done.target) else { continue };
            let Some(result) = operate(&mut rig, id, done.operation, &words) else {
                continue;
            };
            outcome.operations += 1;
            // some of the originals give nothing back
            if !done.result.is_empty() && result != Ok(done.result == "1") {
                outcome.other_results.push(format!(
                    "frame {frame}: {} {} {}: {}, ours {result:?}",
                    done.target, done.operation, done.arguments, done.result
                ));
            }
        }
        if let Some(watch) = options.watch {
            watch(frame, &rig);
        }
        if frame < frames {
            rig.step_in_turn(scenario.frame);
        }
    }
    let unported = rig.fleet.take_unported();
    if !unported.is_empty() {
        outcome
            .other_results
            .push(format!("asked for and not written: {unported:?}"));
    }
    Ok(outcome)
}

fn compare(
    outcome: &mut Outcome,
    rig: &Rig,
    id: VehicleId,
    row: Row<'_>,
    columns: &[Option<Column>],
    share: f64,
) {
    let Some(vehicle): Option<&Vehicle> = rig.fleet.vehicle(id) else {
        return;
    };
    let mut add = |name: &'static str, ours: Number, cell: &str| {
        // an empty one: the vehicle of the original has no such part
        let Ok(theirs) = cell.parse::<f64>() else { return };
        if matches!(ours, Number::Unknown) {
            return;
        }
        let difference = outcome.columns.entry(name).or_default();
        difference.add(share, ours, theirs, || {
            (row.frame, row.time, row.vehicle.to_owned())
        });
    };
    add("position", Number::Double(rig.position(id)), row.position);
    for (cell, column) in row.values.zip(columns) {
        if let Some((name, value)) = column {
            add(name, value(vehicle), cell);
        }
    }
}
