// SPDX-License-Identifier: MPL-2.0
//! The report of a drive, for a school or for oneself: a page to read and to print, and tables for a spreadsheet.
//!
//! There is no name, date of birth or company in it, and no place to give one: who wants them writes them by hand on the lines
//! at the end of the page ([`Report::signature_lines`]).

mod chart;
mod csv;
mod html;
#[cfg(test)]
mod tests;

pub use csv::Table;

use crate::blackbox::LocalTime;
use crate::drive::{DriveLog, Score};
use crate::text::{Language, text};

/// What a report is made of.
#[derive(Clone, Copy, Debug)]
pub struct Report<'a> {
    /// The drive.
    pub log: &'a DriveLog,
    /// The day of the drive, if it is to be in the report.
    pub date: Option<LocalTime>,
    /// The language.
    pub language: Language,
    /// Empty lines for the trainee, the instructor and remarks, to fill in by hand.
    pub signature_lines: bool,
}

/// A row of the summary: what, how much, and in which unit.
struct Fact {
    key: &'static str,
    value: String,
    unit: &'static str,
}

impl Report<'_> {
    fn say(&self, key: &str) -> String {
        text(self.language, key, &[])
    }

    fn number(&self, value: f64, digits: usize) -> String {
        self.language.number(value, digits)
    }

    fn score(&self) -> Option<Score> {
        Score::of(self.log)
    }

    /// What the drive came to, the same for the page and the table.
    fn facts(&self) -> Vec<Fact> {
        let log = self.log;
        let mut facts = Vec::new();
        let mut add = |key, value: String, unit| {
            if !value.is_empty() {
                facts.push(Fact { key, value, unit });
            }
        };
        add("report.scenery", log.scenery.clone(), "");
        let date = self
            .date
            .map(|date| format!("{:04}-{:02}-{:02}", date.year, date.month, date.day));
        add("report.date", date.unwrap_or_default(), "");
        add("report.train", log.trains.join(", "), "");
        let vehicle = match (log.vehicle.as_str(), log.vehicle_kind.as_str()) {
            (name, "") => name.to_owned(),
            ("", kind) => kind.to_owned(),
            (name, kind) => format!("{name} ({kind})"),
        };
        add("report.vehicle", vehicle, "");
        let end = log.began + log.duration;
        add(
            "report.simulated_time",
            format!("{} – {}", clock(log.began), clock(end)),
            "",
        );
        add("report.distance", self.number(log.kilometres, 1), "km");
        add("report.driving_time", span(log.moving_seconds), "");
        if log.computer_kilometres >= 0.05 {
            add(
                "report.computer_distance",
                self.number(log.computer_kilometres, 1),
                "km",
            );
        }
        add(
            "report.top_speed",
            self.number(f64::from(log.top_speed_kmh), 0),
            "km/h",
        );
        if let Some(energy) = log.energy_kwh {
            add("report.energy", self.number(energy, 0), "kWh");
            if log.kilometres >= 1.0 {
                add(
                    "report.energy_per_km",
                    self.number(energy / log.kilometres, 1),
                    "kWh/km",
                );
            }
        }
        if log.braking_kwh >= 0.5 {
            add("report.electric_braking", self.number(log.braking_kwh, 0), "kWh");
        }
        let (stops, on_time) = log.punctuality();
        if stops > 0 {
            add("report.on_time", format!("{on_time}/{stops}"), "");
        }
        if log.horns_asked > 0 {
            let sounded = log.horns_asked.saturating_sub(log.horns_missed);
            add("report.horns", format!("{sounded}/{}", log.horns_asked), "");
        }
        add("report.acknowledged", log.protection_reminders.to_string(), "");
        facts
    }
}

/// A time of the day.
fn clock(second: f64) -> String {
    let second = second.rem_euclid(86_400.0) as u32;
    format!("{:02}:{:02}:{:02}", second / 3600, second / 60 % 60, second % 60)
}

/// A length of time, hours and minutes.
fn span(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}
