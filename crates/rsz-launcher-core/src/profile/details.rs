// SPDX-License-Identifier: MPL-2.0
//! One drive with all that `rsz-record` knows of it: where the points went, what happened and when, and a report of it.

use rsz_record::blackbox::LocalTime;
use rsz_record::drive::{DriveEntry, DriveLog, EntryVehicle, RULES, Score};
use rsz_record::report::{Report, Table};
use rsz_record::text::{Language as RecordLanguage, text as record_text};
use serde::{Deserialize, Serialize};

use super::{Drive, FurtherMistakes, Mistakes, Stop, Vehicle};
use crate::text::{Language, Message};

/// A text of `rsz-record`, whose keys begin with `record.` here.
fn told(key: &str, say: impl Fn(RecordLanguage) -> String) -> Message {
    Message {
        key: format!("record.{key}"),
        pl: say(RecordLanguage::Polish),
        en: say(RecordLanguage::English),
    }
}

fn text(key: &str) -> Message {
    told(key, |language| record_text(language, key, &[]))
}

/// What the mark of a drive is made by, one rule after another.
pub fn rules() -> Vec<Message> {
    RULES.iter().map(|key| text(key)).collect()
}

impl From<EntryVehicle> for Vehicle {
    fn from(vehicle: EntryVehicle) -> Self {
        Self {
            folder: vehicle.folder,
            model: vehicle.model,
            skin: vehicle.skin,
            series: vehicle.series,
        }
    }
}

impl From<Vehicle> for EntryVehicle {
    fn from(vehicle: Vehicle) -> Self {
        Self {
            folder: vehicle.folder,
            model: vehicle.model,
            skin: vehicle.skin,
            series: vehicle.series,
        }
    }
}

impl From<DriveEntry> for Drive {
    fn from(entry: DriveEntry) -> Self {
        let mistakes = entry.mistakes;
        Self {
            began: entry.began,
            seconds: entry.seconds,
            scenery: entry.scenery,
            train: entry.train,
            vehicle: entry.vehicle.map(Vehicle::from),
            kilometres: entry.kilometres,
            stops: entry
                .stops
                .into_iter()
                .map(|stop| Stop {
                    station: stop.station,
                    late: stop.late,
                })
                .collect(),
            mistakes: Mistakes {
                signals_passed: mistakes.signals_passed,
                speeding: mistakes.speeding,
                emergency_brakings: mistakes.emergency_brakings,
                hard_couplings: mistakes.hard_couplings,
                crashed: mistakes.crashed,
            },
            ..Self::default()
        }
    }
}

impl Drive {
    /// The entry of a drive the black box has watched: its mark is that of [`Score::of`]. `began` is in seconds since 1970, and
    /// the series of the vehicle comes from [`Library::series`](crate::library::Library::series).
    pub fn of_log(log: &DriveLog, began: u64, vehicle: Option<Vehicle>) -> Self {
        let mut drive = Self::from(DriveEntry::new(log, began, vehicle.map(EntryVehicle::from)));
        // the entry has both kinds of brakings as one
        drive.mistakes.emergency_brakings = log.emergency_brakings;
        drive.further = FurtherMistakes {
            protection_brakings: log.protection_brakings,
            jolts: log.jolts,
            hard_brakings: log.hard_brakings,
        };
        drive
    }
}

/// Points a drive has lost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LostPoints {
    /// By which rule.
    pub rule: Message,
    /// How many.
    pub points: f64,
}

/// Something which happened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveEvent {
    /// The second of the day in the simulation.
    pub second_of_day: f64,
    /// The way since the beginning, km.
    pub km: f64,
    /// What.
    pub text: Message,
}

/// All that is known of a drive, for a screen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveDetails {
    /// The mark, 0 to 100. Nothing for a drive which was too short.
    pub score: Option<f64>,
    /// Where the points went.
    pub lost: Vec<LostPoints>,
    /// What happened, in its order.
    pub events: Vec<DriveEvent>,
    /// The numbers: the way, the energy, the stops with their times, the speed along the way.
    pub log: Box<DriveLog>,
}

impl DriveDetails {
    /// Looks at a log.
    pub fn new(log: DriveLog) -> Self {
        let score = Score::of(&log);
        let lost = score.iter().flat_map(|score| &score.lost).map(|lost| LostPoints {
            rule: text(lost.rule.key()),
            points: lost.points,
        });
        let events = log.events.iter().map(|event| DriveEvent {
            second_of_day: event.second_of_day,
            km: event.km,
            text: told("event", |language| event.what.text(language)),
        });
        Self {
            lost: lost.collect(),
            events: events.collect(),
            score: score.as_ref().map(|score| score.points),
            log: Box::new(log),
        }
    }
}

/// What the report of a drive is to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportForm {
    /// A page with everything, to read and to print.
    #[default]
    Page,
    /// The mark and the numbers as a table for a spreadsheet, as the others below.
    Summary,
    /// The stops.
    Stops,
    /// What happened.
    Events,
    /// The speed along the way.
    Speed,
}

/// Makes the report of a drive. Nobody's name is in it: with `signature_lines` the page has empty lines to fill in by hand.
/// `day` is that of the drive, in the time of the player.
pub fn drive_report(
    log: &DriveLog,
    form: ReportForm,
    language: Language,
    day: Option<LocalTime>,
    signature_lines: bool,
) -> String {
    let report = Report {
        log,
        date: day,
        language: match language {
            Language::Polish => RecordLanguage::Polish,
            Language::English => RecordLanguage::English,
        },
        signature_lines,
    };
    match form {
        ReportForm::Page => report.html(),
        ReportForm::Summary => report.csv(Table::Summary),
        ReportForm::Stops => report.csv(Table::Stops),
        ReportForm::Events => report.csv(Table::Events),
        ReportForm::Speed => report.csv(Table::Speed),
    }
}
