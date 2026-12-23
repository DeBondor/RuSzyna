// SPDX-License-Identifier: MPL-2.0
//! A drive as the launcher keeps it.

use serde::Serialize;

use super::DriveLog;
use super::log::Outcome;

/// How late a stop which wasn't made, or was left too early, is said to be \[s\]: the log of the launcher knows only how late a
/// train came, and a day is late by any count.
const NOT_MADE: i32 = 86_400;

/// What `profile::Drives` of `rsz-launcher-core` stores of a drive: its fields, by the same names, so that the JSON of this is a
/// `profile::Drive`. The rest of a `Drive` (its id, the program, with whom) has the values it has without them.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DriveEntry {
    /// When it began, seconds since 1970.
    pub began: u64,
    /// How long it took \[s\].
    pub seconds: u64,
    /// The file of the scenery.
    pub scenery: String,
    /// The trains.
    pub train: String,
    /// The vehicle.
    pub vehicle: Option<EntryVehicle>,
    /// How far the player drove.
    pub kilometres: Option<f64>,
    /// The stops which count.
    pub stops: Vec<EntryStop>,
    /// What went wrong.
    pub mistakes: EntryMistakes,
}

/// The vehicle, as the launcher knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct EntryVehicle {
    /// Its folder in `dynamic/`.
    pub folder: String,
    /// Its definition.
    pub model: String,
    /// Its skin.
    pub skin: Option<String>,
    /// What qualifications are counted by, as the library of the launcher gives it.
    pub series: String,
}

/// A stop.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct EntryStop {
    /// The station.
    pub station: String,
    /// How late the train came \[s\]. A day for a stop which was missed or left too early.
    pub late: i32,
}

/// The mistakes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct EntryMistakes {
    /// Signals passed at stop.
    pub signals_passed: u32,
    /// Too fast \[s\].
    pub speeding: f64,
    /// Emergency brakings, those of the train protection too.
    pub emergency_brakings: u32,
    /// Couplings with a knock.
    pub hard_couplings: u32,
    /// The train left the rails.
    pub crashed: bool,
}

impl DriveEntry {
    /// The entry of a drive. A recording doesn't know the time of 1970 it began at, nor the folder and the series of the vehicle.
    pub fn new(log: &DriveLog, began: u64, vehicle: Option<EntryVehicle>) -> Self {
        let stops = log
            .stops
            .iter()
            .filter(|stop| stop.counts())
            .map(|stop| EntryStop {
                station: stop.station.clone(),
                late: match (stop.outcome, stop.late()) {
                    // rounded up, so that a train which isn't on time here isn't there either
                    (Outcome::Stopped, Some(late)) => late.ceil() as i32,
                    _ => NOT_MADE,
                },
            });
        Self {
            began,
            seconds: log.duration.round() as u64,
            scenery: log.scenery.clone(),
            train: log.trains.join(", "),
            vehicle,
            kilometres: Some(log.kilometres),
            stops: stops.collect(),
            mistakes: EntryMistakes {
                signals_passed: log.signals_passed,
                speeding: log.speeding_seconds,
                emergency_brakings: log.emergency_brakings.saturating_add(log.protection_brakings),
                hard_couplings: log.hard_couplings,
                crashed: log.derailed,
            },
        }
    }
}
