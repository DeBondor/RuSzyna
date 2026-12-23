// SPDX-License-Identifier: MPL-2.0
//! The driving log of a player: punctuality, comfort, energy, speed, signals, vigilance and couplings, with a score.
//!
//! All of it comes from the records of a black box, so a drive which is going on, one read from a file and one recorded by the
//! original are judged by the same rules. Only what the player drives counts, never the computer.

mod entry;
mod log;
mod score;
#[cfg(test)]
mod tests;
mod trace;
mod watch;

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub use entry::{DriveEntry, EntryMistakes, EntryStop, EntryVehicle};
pub use log::{DriveLog, Happening, LoggedEvent, Outcome, Stop, station_name};
pub use score::{Lost, RULES, Rule, Score};
pub use trace::{Trace, TracePoint};
pub use watch::DriveWatch;

use crate::blackbox::{Fault, Item, RecordReader};

/// The driving log of a recording. The file is read piece by piece, so its size doesn't matter.
pub fn read_drive(path: &Path) -> Result<DriveLog, Fault> {
    let mut watch = DriveWatch::new();
    if let Some(mut reader) = RecordReader::new(BufReader::new(File::open(path)?))? {
        while let Some(item) = reader.next_item()? {
            if let Item::Record(record) = item {
                watch.take(&record);
            }
        }
    }
    Ok(watch.log())
}

/// A drive to make up in the tests of the report.
#[cfg(test)]
pub(crate) fn course() -> tests::Course {
    tests::Course::new()
}
