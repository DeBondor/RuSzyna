// SPDX-License-Identifier: MPL-2.0
//! What the drives come to: kilometres, punctuality, marks, and which vehicles the player knows.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Drive, FurtherMistakes, Mistakes};

/// A train not later than this, in seconds, is on time: as the railways of Poland count it, below six minutes.
const ON_TIME: i32 = 359;

/// How well the player knows a series.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Not yet.
    #[default]
    None,
    /// Has driven it a little.
    Trainee,
    /// May be trusted with it.
    Driver,
    /// Could teach others.
    Instructor,
}

/// What a level asks for: kilometres, drives with a known length, and the average mark.
const NEEDED: [(Level, f64, u32, f64); 3] = [
    (Level::Trainee, 10.0, 1, 0.0),
    (Level::Driver, 150.0, 5, 70.0),
    (Level::Instructor, 1500.0, 30, 85.0),
];

/// The drives with one series.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    /// What it is called, as `EP07`.
    pub name: String,
    /// How many drives.
    pub drives: u32,
    /// How far, km.
    pub kilometres: f64,
    /// How long, s.
    pub seconds: u64,
    /// The average mark of the drives, 0 to 100.
    pub score: f64,
    /// How well the player knows it.
    pub qualification: Level,
    /// The next level, if there is one.
    pub next: Option<Level>,
    /// The kilometres left to it.
    pub kilometres_left: f64,
    /// The drives left to it.
    pub drives_left: u32,
    /// The average mark it needs.
    pub score_needed: f64,
}

/// All drives together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Statistics {
    /// How many.
    pub drives: u32,
    /// How far, km.
    pub kilometres: f64,
    /// How long, s.
    pub seconds: u64,
    /// The stops of all timetables.
    pub stops: u32,
    /// Those the train was on time at.
    pub on_time: u32,
    /// The average mark, 0 to 100, of the drives which have one.
    pub score: Option<f64>,
    /// Each series, the best known first.
    pub series: Vec<Series>,
}

impl Mistakes {
    /// The points they cost. The numbers are our own, and those of `rsz_record::drive::Score`.
    fn cost(&self) -> f64 {
        f64::from(self.signals_passed) * 40.0
            + (self.speeding / 10.0).min(40.0)
            + f64::from(self.emergency_brakings) * 5.0
            + f64::from(self.hard_couplings) * 5.0
    }
}

impl FurtherMistakes {
    fn cost(&self) -> f64 {
        let comfort = f64::from(self.jolts) + f64::from(self.hard_brakings);
        f64::from(self.protection_brakings) * 5.0 + comfort.min(10.0)
    }
}

impl Drive {
    /// How many stops the train was on time at.
    pub fn on_time(&self) -> usize {
        self.stops.iter().filter(|stop| stop.late <= ON_TIME).count()
    }

    /// The mark, 0 to 100. Nothing for a drive the game didn't watch: one of the original, or one which went nowhere.
    pub fn score(&self) -> Option<f64> {
        self.kilometres.filter(|length| *length > 0.1)?;
        if self.mistakes.crashed {
            return Some(0.0);
        }
        let late = self.stops.len() - self.on_time();
        // the timetable makes up to a fifth of the mark: often it is somebody else's fault
        let lost = if self.stops.is_empty() {
            0.0
        } else {
            20.0 * late as f64 / self.stops.len() as f64
        };
        let lost = lost + self.mistakes.cost() + self.further.cost();
        Some((100.0 - lost).max(0.0))
    }
}

/// Adds the drives up.
pub fn statistics(drives: &[Drive]) -> Statistics {
    let mut all = Statistics::default();
    // the sums of the marks and how many there are
    let mut marks = (0.0, 0_u32);
    let mut by_series: BTreeMap<String, (Series, u32)> = BTreeMap::new();
    for drive in drives {
        let kilometres = drive.kilometres.unwrap_or(0.0);
        all.drives += 1;
        all.kilometres += kilometres;
        all.seconds = all.seconds.saturating_add(drive.seconds);
        all.stops += drive.stops.len() as u32;
        all.on_time += drive.on_time() as u32;
        let score = drive.score();
        if let Some(score) = score {
            marks = (marks.0 + score, marks.1 + 1);
        }
        let Some(vehicle) = drive
            .vehicle
            .as_ref()
            .filter(|vehicle| !vehicle.series.trim().is_empty())
        else {
            continue;
        };
        let name = vehicle.series.trim().to_uppercase();
        let (series, marked) = by_series.entry(name.clone()).or_default();
        series.name = name;
        series.drives += 1;
        series.kilometres += kilometres;
        series.seconds = series.seconds.saturating_add(drive.seconds);
        if let Some(score) = score {
            series.score += score;
            *marked += 1;
        }
    }
    all.score = (marks.1 > 0).then(|| marks.0 / f64::from(marks.1));
    all.series = by_series
        .into_values()
        .map(|(mut series, marked)| {
            series.score /= f64::from(marked.max(1));
            qualify(&mut series, marked);
            series
        })
        .collect();
    all.series.sort_by(|one, other| {
        (other.qualification.cmp(&one.qualification)).then(other.kilometres.total_cmp(&one.kilometres))
    });
    all
}

fn qualify(series: &mut Series, marked: u32) {
    for (level, kilometres, drives, score) in NEEDED {
        if series.kilometres >= kilometres && marked >= drives && series.score >= score {
            series.qualification = level;
        } else {
            series.next = Some(level);
            series.kilometres_left = (kilometres - series.kilometres).max(0.0);
            series.drives_left = drives.saturating_sub(marked);
            series.score_needed = score;
            return;
        }
    }
}
