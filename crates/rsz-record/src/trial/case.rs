// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py, tests/scenarios/README.md
//! A case: the file which describes a test, and what it says of a run.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::checks::{Check, Evidence, Finding, Pattern};
use super::judge::TestResult;

/// Why a case can't be used.
#[derive(Debug, thiserror::Error)]
pub enum CaseFault {
    /// It isn't a case.
    #[error("the case can't be read: {0}")]
    Json(#[from] serde_json::Error),
    /// A pattern is wrong.
    #[error("the pattern of a check is wrong: {0}")]
    Pattern(Box<regex::Error>),
    /// Something doesn't fit the scenery it is made from, or the case itself.
    #[error("{0}")]
    Unfit(String),
}

impl From<regex::Error> for CaseFault {
    fn from(error: regex::Error) -> Self {
        Self::Pattern(Box::new(error))
    }
}

/// How a run is to end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expected {
    /// See [`TestResult::Pass`].
    Pass,
    /// See [`TestResult::Fail`].
    Fail,
    /// See [`TestResult::SignalPassedAtDanger`].
    SignalPassedAtDanger,
    /// The time of the simulation was up.
    Timeout,
    /// See [`TestResult::Standstill`].
    Standstill,
    /// See [`TestResult::Error`].
    Error,
    /// See [`TestResult::Derailment`].
    Derailment,
    /// The real time was up. The number of the end is that of a timeout, only the last line tells them apart.
    WallTimeout,
}

/// A value put into a fragment: a list becomes one line for each.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub(super) enum Value {
    Text(String),
    Number(serde_json::Number),
    Lines(Vec<String>),
}

impl Value {
    pub(super) fn text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(number) => number.to_string(),
            Self::Lines(lines) => lines.join("\n"),
        }
    }
}

/// Lines added to a track.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub(super) enum Lines {
    One(String),
    Many(Vec<String>),
}

impl Lines {
    pub(super) fn all(&self) -> &[String] {
        match self {
            Self::One(line) => std::slice::from_ref(line),
            Self::Many(lines) => lines,
        }
    }
}

/// A vehicle of the case's own, made from one of the game.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehicleVariant {
    /// The fragment names its type `{{variant_NAME}}`.
    pub name: String,
    /// The vehicle, as `folder/type`, in `dynamic/`.
    pub from: String,
    /// Another file to copy than its `.fiz`.
    pub fiz_from: Option<String>,
    /// Another file to copy than its `.mmd`.
    pub mmd_from: Option<String>,
    /// What is replaced in the `.fiz`.
    #[serde(default)]
    pub replace: Vec<[String; 2]>,
    /// What is replaced in the `.mmd`.
    #[serde(default)]
    pub mmd_replace: Vec<[String; 2]>,
}

/// A file of the case's own, made from one of the game.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileVariant {
    /// The fragment names it `{{file_NAME}}`.
    pub name: String,
    /// The file, from the folder of the game.
    pub from: String,
    /// What is replaced in it.
    #[serde(default)]
    pub replace: Vec<[String; 2]>,
}

/// A text of the scenery which somebody changed after the snapshot was taken: it is there once.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    /// What was there.
    pub replace: String,
    /// What is there now.
    pub with: String,
}

/// A run from a snapshot which has to go on like the one it was taken in. Read, but not judged: that needs the snapshots.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotPlan {
    /// When it is taken \[s\].
    pub at: f64,
    /// When the two are compared.
    pub until: f64,
    /// How many values may change between loading and saving again.
    #[serde(default)]
    pub round_trip_differences: u32,
    /// How far apart the two may be.
    #[serde(default)]
    pub tolerances: BTreeMap<String, f64>,
    /// What is changed in the scenery before the snapshot is loaded.
    #[serde(default)]
    pub changes: Vec<Change>,
    /// Lines of the settings for the run which is saved.
    #[serde(default)]
    pub ini: Vec<String>,
    /// Lines of the settings for the run from the snapshot.
    #[serde(default)]
    pub load_ini: Vec<String>,
    /// The snapshot isn't to be loaded, and the log says so.
    pub refused: Option<Pattern>,
}

impl SnapshotPlan {
    /// The scenery as it is when the snapshot is loaded.
    pub fn changed(&self, mut scenery: String, vehicle: &str) -> Result<String, CaseFault> {
        for change in &self.changes {
            let [old, new] = [&change.replace, &change.with].map(|text| text.replace("{{vehicle}}", vehicle));
            let count = scenery.matches(&old).count();
            if count != 1 {
                let fault = format!("the scenery has \"{old}\" {count} times, not once (changes)");
                return Err(CaseFault::Unfit(fault));
            }
            scenery = scenery.replace(&old, &new);
        }
        Ok(scenery)
    }
}

/// A case, as its file has it. The keys are explained in README.md of the crate.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    /// What it tests.
    #[serde(default)]
    pub description: String,
    /// More on it.
    #[serde(default)]
    pub note: String,
    /// The scenery it is made from, in `scenery/`.
    pub base_scenery: String,
    /// The trains of that scenery are left out.
    #[serde(default = "yes")]
    pub strip_trainsets: bool,
    /// The train under test is that of this vehicle of the scenery.
    pub vehicle: Option<String>,
    /// What is replaced in the text of the scenery.
    #[serde(default)]
    pub replace: Vec<[String; 2]>,
    /// The logs of the drivers and the black box are written.
    #[serde(default = "yes")]
    pub physicslog: bool,
    /// It takes many minutes.
    #[serde(default)]
    pub slow: bool,
    /// Why it can't do without the models and the terrain.
    pub needs_models: Option<String>,
    /// Why it fails: a known fault.
    pub xfail: Option<String>,
    /// When it begins, `HH:MM`.
    pub time: Option<String>,
    /// The friction of every track.
    pub track_friction: Option<f64>,
    /// Lines added to tracks, by their names.
    #[serde(default)]
    pub(super) track_events: BTreeMap<String, Lines>,
    /// Lines of the `config` block.
    #[serde(default)]
    pub test_config: Vec<String>,
    /// Lines of the settings.
    #[serde(default)]
    pub ini: Vec<String>,
    /// A piece of scenery added to it, beside the case.
    pub fragment: Option<String>,
    /// What is put into the fragment.
    #[serde(default)]
    pub(super) vars: BTreeMap<String, Value>,
    /// A timetable beside the case.
    pub timetable: Option<String>,
    /// A script in Lua beside the case; the fragment names it `{{script}}`.
    pub script: Option<String>,
    /// Vehicles of its own.
    #[serde(default)]
    pub vehicle_variants: Vec<VehicleVariant>,
    /// Files of its own.
    #[serde(default)]
    pub file_variants: Vec<FileVariant>,
    /// How the run is to end; see [`expected`](Self::expected).
    pub(super) expect: Option<Expected>,
    /// How long the simulation runs \[s\].
    pub duration: Option<f64>,
    /// How long it may take in real time \[s\].
    #[serde(default = "ten_minutes")]
    pub timeout: f64,
    /// Any error in the log is a failure.
    #[serde(default)]
    pub fail_on_errors: bool,
    /// What is checked afterwards.
    #[serde(default)]
    pub checks: Vec<Check>,
    /// It tests a snapshot instead.
    pub snapshot: Option<SnapshotPlan>,
}

fn yes() -> bool {
    true
}

fn ten_minutes() -> f64 {
    600.0
}

/// How a run ended, seen from outside.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunEnd<'a> {
    /// The number the process ended with, none if it had to be stopped.
    pub exit_code: Option<i32>,
    /// The last line, see [`Judge::line`](super::Judge::line).
    pub line: &'a str,
    /// How many lines the log of errors has.
    pub errors: usize,
}

/// What became of a case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// It passed.
    Pass,
    /// It failed.
    Fail,
    /// It failed as it was to: the fault is known.
    ExpectedFailure,
    /// It passed though its fault is known: the mark has to go.
    UnexpectedPass,
}

impl Status {
    /// The whole run of tests is well with it.
    pub fn is_good(self) -> bool {
        matches!(self, Self::Pass | Self::ExpectedFailure)
    }
}

/// What a case says of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct CaseReport {
    /// The whole of it.
    pub status: Status,
    /// How the run ended, then each check.
    pub findings: Vec<Finding>,
}

impl Case {
    /// Reads a case.
    pub fn parse(json: &str) -> Result<Self, CaseFault> {
        let case: Self = serde_json::from_str(json)?;
        if let Some(check) = case
            .checks
            .iter()
            .find(|check| !case.physicslog && !check.needs_only_log())
        {
            let fault = format!(
                "the check {} needs the physics log, which the case turns off",
                check.name()
            );
            return Err(CaseFault::Unfit(fault));
        }
        Ok(case)
    }

    /// How the run is to end: by the time if the case has a duration, else with a pass, unless it says otherwise.
    pub fn expected(&self) -> Expected {
        let by_default = if self.duration.is_some() || self.snapshot.is_some() {
            Expected::Timeout
        } else {
            Expected::Pass
        };
        self.expect.unwrap_or(by_default)
    }

    /// The name of the vehicle under test in the case with this name.
    pub fn vehicle_name(&self, case: &str) -> String {
        self.vehicle.clone().unwrap_or_else(|| format!("autotest_{case}"))
    }

    /// Judges a run by how it ended and what it left behind. `case` is the name of the case, that of its file.
    pub fn judge(&self, case: &str, end: &RunEnd<'_>, evidence: &Evidence<'_>) -> CaseReport {
        let vehicle = self.vehicle_name(case);
        let got = end
            .exit_code
            .and_then(TestResult::from_exit_code)
            .map(|result| match result {
                TestResult::Pass => Expected::Pass,
                TestResult::Fail => Expected::Fail,
                TestResult::SignalPassedAtDanger => Expected::SignalPassedAtDanger,
                TestResult::Timeout if end.line.contains("of real time") => Expected::WallTimeout,
                TestResult::Timeout => Expected::Timeout,
                TestResult::Standstill => Expected::Standstill,
                TestResult::Error => Expected::Error,
                TestResult::Derailment => Expected::Derailment,
            });
        let code = end
            .exit_code
            .map_or_else(|| "none, still running".to_owned(), |code| code.to_string());
        let named = got.map(|got| format!(" ({got:?})")).unwrap_or_default();
        let mut findings = vec![Finding {
            check: "end",
            passed: got == Some(self.expected()),
            detail: format!(
                "exit code {code}{named}, expected {:?}. {}",
                self.expected(),
                end.line
            ),
        }];
        if self.fail_on_errors {
            findings.push(Finding {
                check: "errors",
                passed: end.errors == 0,
                detail: format!("{} line(s) in the log of errors", end.errors),
            });
        }
        findings.extend(self.checks.iter().map(|check| check.judge(evidence, &vehicle)));
        let passed = findings.iter().all(|finding| finding.passed);
        CaseReport {
            status: match (passed, &self.xfail) {
                (true, None) => Status::Pass,
                (false, None) => Status::Fail,
                (true, Some(_)) => Status::UnexpectedPass,
                (false, Some(_)) => Status::ExpectedFailure,
            },
            findings,
        }
    }
}
