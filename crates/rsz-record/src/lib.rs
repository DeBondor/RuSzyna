// SPDX-License-Identifier: MPL-2.0
//! The black box, the driving log with its score, the report of a session, and the rules of test runs.
//!
//! - [`blackbox`]: a session in a file, in the format of the original, written in the background and read back;
//! - [`tape`]: the logs `physicslog/<vehicle>.dat`, which the speed recorders of today's tools read;
//! - [`drive`]: what the player did well and badly, found from the records of a black box, live or afterwards, and the score;
//! - [`report`]: that as a page and as a table, without personal data;
//! - [`trial`]: the rules of test runs: when a run ends and how, and the checks of the case files.
//!
//! Nothing here knows the running simulation: it takes plain values. README.md has examples.

pub mod blackbox;
pub mod drive;
pub mod report;
pub mod session;
pub mod tape;
pub mod text;
pub mod trial;

pub use session::DriveSession;
