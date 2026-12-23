// SPDX-License-Identifier: MPL-2.0
//! The driver's log: what was driven, and how well.

use rsz_launcher_core::launcher::DriveRow;
use rsz_launcher_core::profile::{Mode, Program, Qualification, Series};

/// The key of the name of a qualification.
pub fn qualification(level: Qualification) -> &'static str {
    match level {
        Qualification::None => "log.none",
        Qualification::Trainee => "log.trainee",
        Qualification::Driver => "log.driver",
        Qualification::Instructor => "log.instructor",
    }
}

/// The key of the way somebody drove, if it is worth a word.
pub fn mode(row: &DriveRow) -> Option<&'static str> {
    match (row.drive.program, row.drive.mode) {
        (Program::Classic, _) => Some("log.classic"),
        (_, Mode::Host) => Some("log.host"),
        (_, Mode::Guest) => Some("log.guest"),
        (_, Mode::Alone) => None,
    }
}

/// How far a series of vehicles is on the way to the next qualification, 0 to 1. Kilometres and drives both count, and the one
/// which is further behind decides.
pub fn way(series: &Series) -> Option<f32> {
    series.next?;
    let part = |done: f64, left: f64| {
        let whole = done + left.max(0.0);
        if whole > 0.0 { done / whole } else { 1.0 }
    };
    let kilometres = part(series.kilometres, series.kilometres_left);
    let drives = part(f64::from(series.drives), f64::from(series.drives_left));
    Some(kilometres.min(drives).clamp(0.0, 1.0) as f32)
}

/// Whether the score holds the next qualification back, though the rest would do.
pub fn needs_a_better_score(series: &Series) -> bool {
    series.next.is_some() && series.score < series.score_needed
}

/// The mistakes of a drive: the key of each, and how often it happened.
pub fn mistakes(row: &DriveRow) -> Vec<(&'static str, u32)> {
    let mistakes = &row.drive.mistakes;
    let speeding = if mistakes.speeding.is_finite() {
        mistakes.speeding.round().max(0.0) as u32
    } else {
        0
    };
    [
        ("log.signals_passed", mistakes.signals_passed),
        ("log.speeding", speeding),
        ("log.emergency", mistakes.emergency_brakings),
        ("log.hard_couplings", mistakes.hard_couplings),
        ("log.crashed", u32::from(mistakes.crashed)),
    ]
    .into_iter()
    .filter(|(_, times)| *times > 0)
    .collect()
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::profile::{Drive, Mistakes};

    use super::*;

    #[test]
    fn the_way_to_the_next_qualification() {
        let mut series = Series {
            drives: 5,
            drives_left: 5,
            kilometres: 90.0,
            kilometres_left: 10.0,
            score: 70.0,
            score_needed: 80.0,
            next: Some(Qualification::Driver),
            ..Series::default()
        };
        assert_eq!(way(&series), Some(0.5));
        assert!(needs_a_better_score(&series));
        series.next = None;
        assert_eq!(way(&series), None);
        assert!(!needs_a_better_score(&series));
        series.next = Some(Qualification::Driver);
        series.kilometres = f64::NAN;
        assert!(way(&series).is_some_and(|way| (0.0..=1.0).contains(&way)));
    }

    #[test]
    fn mistakes_are_counted() {
        let mut row = DriveRow::default();
        assert!(mistakes(&row).is_empty());
        assert_eq!(mode(&row), None);
        row.drive = Drive {
            mode: Mode::Guest,
            mistakes: Mistakes {
                signals_passed: 2,
                speeding: 12.4,
                crashed: true,
                ..Mistakes::default()
            },
            ..Drive::default()
        };
        assert_eq!(
            mistakes(&row),
            [
                ("log.signals_passed", 2),
                ("log.speeding", 12),
                ("log.crashed", 1)
            ]
        );
        assert_eq!(mode(&row), Some("log.guest"));
        row.drive.program = Program::Classic;
        assert_eq!(mode(&row), Some("log.classic"));
    }
}
