// SPDX-License-Identifier: MPL-2.0
//! The rules of test runs: a scenery runs without anybody watching, and says at the end how it went.
//!
//! - [`TestSettings`] are the `test.*` keys of the `config` block of a scenery and of the settings, [`TestOptions`] those of the
//!   command line;
//! - [`Judge`] is told what each frame brings and ends the run with a [`Verdict`];
//! - a [`Case`] is a file of a test: it makes the scenery from another one ([`Case::scenery`]), and judges what the run left behind
//!   ([`Case::judge`]): the log of the train, the log of the program and the black box.
//!
//! The keys, the exit codes and the case files are those of the original, so that its tests are ours.

mod case;
mod checks;
mod judge;
mod scenario;
mod settings;
#[cfg(test)]
mod tests;

pub use case::{
    Case, CaseFault, CaseReport, Expected, FileVariant, RunEnd, SnapshotPlan, Status, VehicleVariant,
};
pub use checks::{Check, Direction, Evidence, Finding, WantedDriver};
pub use judge::{Frame, Judge, RESULT_CELL, TestResult, Verdict};
pub use scenario::{CaseFiles, CaseScenery, GameFiles};
pub use settings::{SettingFault, Source, TestOptions, TestSettings, parse_seconds, wall_clock_limit};
