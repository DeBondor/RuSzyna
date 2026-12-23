// SPDX-License-Identifier: MPL-2.0
//! The driver's log: what was driven, and how well.

use rsz_launcher_core::launcher::DriveRow;
use rsz_launcher_core::profile::{Mode, Program, Qualification, ReportForm, Series};
use rsz_record::drive::{Outcome, Stop, TracePoint, station_name};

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
    let (mistakes, further) = (&row.drive.mistakes, &row.drive.further);
    let speeding = if mistakes.speeding.is_finite() {
        mistakes.speeding.round().max(0.0) as u32
    } else {
        0
    };
    [
        ("log.signals_passed", mistakes.signals_passed),
        ("log.speeding", speeding),
        ("log.emergency", mistakes.emergency_brakings),
        ("log.protection", further.protection_brakings),
        ("log.hard_brakings", further.hard_brakings),
        ("log.jolts", further.jolts),
        ("log.hard_couplings", mistakes.hard_couplings),
        ("log.crashed", u32::from(mistakes.crashed)),
    ]
    .into_iter()
    .filter(|(_, times)| *times > 0)
    .collect()
}

/// What a report of a drive can be: the key of its name, and the ending of the file.
pub const FORMS: [(ReportForm, &str, &str); 5] = [
    (ReportForm::Page, "log.form.page", "html"),
    (ReportForm::Summary, "log.form.summary", "csv"),
    (ReportForm::Stops, "log.form.stops", "csv"),
    (ReportForm::Events, "log.form.events", "csv"),
    (ReportForm::Speed, "log.form.speed", "csv"),
];

/// The name offered for the file of a report: the scenery without anything a file can't be called.
pub fn report_file(scenery: &str, form: ReportForm) -> String {
    let stem = scenery.rsplit_once('.').map_or(scenery, |(stem, _)| stem);
    let plain: String = stem
        .chars()
        .map(|letter| if letter.is_alphanumeric() { letter } else { '_' })
        .take(40)
        .collect();
    let ending = FORMS
        .iter()
        .find(|(known, ..)| *known == form)
        .map_or("csv", |(.., ending)| ending);
    format!("ruszyna_{}.{ending}", plain.trim_matches('_'))
}

/// How a stop went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// As the timetable wants it.
    OnTime,
    /// So many minutes late, or early when below 0.
    Late(i64),
    /// Nothing is known but that the train stood there.
    Stopped,
    /// The train left before the departure.
    LeftEarly,
    /// It didn't stop.
    Missed,
}

/// So many whole minutes of a delay in seconds. Less than one is on time.
pub fn late(seconds: f64) -> Made {
    if !seconds.is_finite() {
        Made::Stopped
    } else if seconds.abs() < 60.0 {
        Made::OnTime
    } else {
        Made::Late((seconds / 60.0).trunc() as i64)
    }
}

/// A stop for the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopLine {
    /// The station, as it is shown.
    pub station: String,
    /// When the train was to be there, or to leave the first station.
    pub planned: Option<String>,
    /// When it was.
    pub actual: Option<String>,
    /// How it went.
    pub made: Made,
}

/// A second of the day as a time.
pub fn time_of_day(second: f64) -> Option<String> {
    let minute = second.is_finite().then(|| (second / 60.0).floor() as i64)?;
    let minute = minute.rem_euclid(24 * 60);
    Some(crate::format::clock(minute / 60, minute % 60))
}

/// A stop as a line of the list.
pub fn stop_line(stop: &Stop) -> StopLine {
    let is_arrival = stop.planned_arrival.is_some();
    let (planned, actual) = if is_arrival {
        (stop.planned_arrival, stop.arrived)
    } else {
        (stop.planned_departure, stop.departed)
    };
    StopLine {
        station: station_name(&stop.station),
        planned: planned.and_then(time_of_day),
        actual: actual.and_then(time_of_day),
        made: match stop.outcome {
            Outcome::Missed => Made::Missed,
            Outcome::LeftEarly => Made::LeftEarly,
            Outcome::Stopped => {
                let of_it = if is_arrival {
                    stop.late()
                } else {
                    stop.late_departure()
                };
                of_it.map_or(Made::Stopped, late)
            }
        },
    }
}

/// The speed along the way as lines in a square of 1 by 1, whose origin is at the top on the left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    /// The way \[km\].
    pub way: f64,
    /// The highest speed of the picture \[km/h\], a round one.
    pub top: f32,
    /// The highest speed driven \[km/h\].
    pub fastest: f32,
    /// The speed.
    pub speed: Vec<(f32, f32)>,
    /// The limit, in pieces: it isn't known everywhere.
    pub limits: Vec<Vec<(f32, f32)>>,
}

/// Makes the picture. Nothing when there is too little to see.
pub fn chart(points: &[TracePoint]) -> Option<Chart> {
    let points: Vec<_> = points
        .iter()
        .filter(|point| point.km.is_finite() && point.speed_kmh.is_finite())
        .collect();
    let (first, last) = (points.first()?.km, points.last()?.km);
    let way = last - first;
    if points.len() < 3 || way <= 0.0 {
        return None;
    }
    let speeds = points.iter().map(|point| point.speed_kmh);
    let fastest = speeds.fold(0.0, f32::max);
    let limit = |point: &TracePoint| point.limit_kmh.filter(|limit| limit.is_finite());
    let limits = points.iter().filter_map(|point| limit(point));
    // a limit far above the speed would press the picture down
    let highest = limits.fold(fastest, f32::max).min(fastest * 1.6).max(20.0);
    let top = (highest / 20.0).ceil() * 20.0;
    let x = |km: f64| (((km - first) / way) as f32).clamp(0.0, 1.0);
    let y = |speed: f32| 1.0 - (speed / top).clamp(0.0, 1.0);
    let mut limits: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut open = false;
    for point in &points {
        let Some(limit) = limit(point) else {
            open = false;
            continue;
        };
        let here = (x(point.km), y(limit));
        match limits.last_mut().filter(|_| open) {
            Some(piece) => {
                // a limit changes at once
                if let Some((_, before)) = piece.last().copied().filter(|(_, before)| *before != here.1) {
                    piece.push((here.0, before));
                }
                piece.push(here);
            }
            None => limits.push(vec![here]),
        }
        open = true;
    }
    Some(Chart {
        way,
        top,
        fastest,
        speed: points
            .iter()
            .map(|point| (x(point.km), y(point.speed_kmh)))
            .collect(),
        limits,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_launcher_core::profile::{Drive, FurtherMistakes, Mistakes};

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
            further: FurtherMistakes {
                jolts: 3,
                ..FurtherMistakes::default()
            },
            ..Drive::default()
        };
        assert_eq!(
            mistakes(&row),
            [
                ("log.signals_passed", 2),
                ("log.speeding", 12),
                ("log.jolts", 3),
                ("log.crashed", 1)
            ]
        );
        assert_eq!(mode(&row), Some("log.guest"));
        row.drive.program = Program::Classic;
        assert_eq!(mode(&row), Some("log.classic"));
    }

    fn point(km: f64, speed_kmh: f32, limit_kmh: Option<f32>) -> TracePoint {
        TracePoint {
            km,
            speed_kmh,
            limit_kmh,
        }
    }

    #[test]
    fn the_picture_of_the_speed() {
        assert_eq!(chart(&[]), None);
        assert_eq!(chart(&[point(0.0, 5.0, None); 9]), None, "it didn't move");
        let drawn = chart(&[
            point(2.0, 0.0, Some(40.0)),
            point(3.0, 50.0, Some(40.0)),
            point(4.0, 70.0, Some(80.0)),
            point(5.0, 30.0, None),
            point(6.0, 0.0, Some(80.0)),
        ])
        .unwrap();
        assert_eq!((drawn.way, drawn.top, drawn.fastest), (4.0, 80.0, 70.0));
        assert_eq!(drawn.speed.first(), Some(&(0.0, 1.0)));
        assert_eq!(drawn.speed.last(), Some(&(1.0, 1.0)));
        assert_eq!(
            drawn.limits,
            [
                vec![(0.0, 0.5), (0.25, 0.5), (0.5, 0.5), (0.5, 0.0)],
                vec![(1.0, 0.0)]
            ]
        );
    }

    #[test]
    fn stops_in_words() {
        let stop = Stop {
            train: "Os1".to_owned(),
            station: "Wierzbowo_Małe#2".to_owned(),
            outcome: Outcome::Stopped,
            planned_arrival: Some(86_340.0),
            planned_departure: None,
            arrived: Some(130.0),
            departed: None,
            short_of_stop: None,
        };
        let line = stop_line(&stop);
        assert_eq!(line.station, "Wierzbowo Małe");
        assert_eq!(
            (line.planned.as_deref(), line.actual.as_deref()),
            (Some("23:59"), Some("00:02"))
        );
        assert_eq!(line.made, Made::Late(3), "across midnight");
        let first = Stop {
            planned_arrival: None,
            planned_departure: Some(600.0),
            departed: Some(610.0),
            ..stop.clone()
        };
        assert_eq!(stop_line(&first).made, Made::OnTime);
        let missed = Stop {
            outcome: Outcome::Missed,
            arrived: None,
            ..stop
        };
        assert_eq!(
            (stop_line(&missed).made, stop_line(&missed).actual),
            (Made::Missed, None)
        );
        assert_eq!(late(-150.0), Made::Late(-2));
        assert_eq!(late(f64::NAN), Made::Stopped);
        assert_eq!(time_of_day(f64::INFINITY), None);
    }

    #[test]
    fn a_report_has_a_plain_name() {
        assert_eq!(
            report_file("td_2/..\\a b.scn", ReportForm::Page),
            "ruszyna_td_2____a_b.html"
        );
        assert_eq!(report_file("", ReportForm::Stops), "ruszyna_.csv");
    }

    proptest! {
        #[test]
        fn the_picture_stays_in_its_frame(
            all in proptest::collection::vec((any::<f64>(), any::<f32>(), any::<Option<f32>>()), 0..40)
        ) {
            let points: Vec<_> = all.into_iter().map(|(km, speed, limit)| point(km, speed, limit)).collect();
            if let Some(drawn) = chart(&points) {
                for (x, y) in drawn.speed.iter().chain(drawn.limits.iter().flatten()) {
                    prop_assert!((0.0..=1.0).contains(x) && (0.0..=1.0).contains(y), "{x} {y}");
                }
            }
        }
    }
}
