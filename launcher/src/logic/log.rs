// SPDX-License-Identifier: MPL-2.0
//! The driver's log: what was driven, and how well.

mod speed;

use rsz_launcher_core::date::Date;
use rsz_launcher_core::launcher::{DriveRow, DutyKind};
use rsz_launcher_core::profile::{Mode, Program, Qualification, ReportForm, Series};
use rsz_launcher_core::recordings::RecordingFile;
use rsz_launcher_core::text::Language;
use rsz_record::drive::{Outcome, Stop, station_name};

use crate::logic::board::{Board, Entry};
use crate::logic::drive::scenery_title;
use crate::logic::prose::station;

pub use speed::{Chart, Reading, chart, is_grave, labels, places};

/// A row of the board: the drives one has done, by months.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A month over its drives: the year, and the month from 1.
    Month(i32, u8),
    /// A drive, by its place in the profile.
    Drive(usize),
    /// A recording of which the log knows nothing, by its place among the recordings.
    Recording(usize),
}

/// The day and the minute of the day of a moment written as `2026-12-23 07:15`.
fn moment(written: &str) -> Option<(Date, u32)> {
    let (day, time) = written.split_once(' ')?;
    let mut numbers = day.split('-');
    let day = Date {
        year: numbers.next()?.parse().ok()?,
        month: numbers.next()?.parse().ok()?,
        day: numbers.next()?.parse().ok()?,
    };
    if numbers.next().is_some() || !(1..=12).contains(&day.month) || !(1..=31).contains(&day.day) {
        return None;
    }
    let (hour, minute) = time.split_once(':')?;
    let minute: String = minute.chars().take_while(char::is_ascii_digit).collect();
    let (hour, minute) = (hour.parse::<u32>().ok()?, minute.parse::<u32>().ok()?);
    Some((day, hour.min(23) * 60 + minute.min(59)))
}

/// The day of a recording, if its name tells it.
pub fn day_of(recording: &RecordingFile) -> Option<Date> {
    moment(&recording.began).map(|(day, _)| day)
}

/// The rows of the board, the newest first. Recordings which belong to a drive are told of with it, and have no row.
pub fn rows(drives: &[DriveRow], recordings: &[RecordingFile]) -> Vec<Row> {
    let of_drives = drives.iter().enumerate().map(|(place, row)| {
        let began = row.drive.began;
        let minute = (began / 60 % (24 * 60)) as u32;
        (Some((Date::of(began), minute)), Row::Drive(place))
    });
    let alone = |one: &RecordingFile| {
        let known = |row: &DriveRow| row.drive.recording.as_deref() == Some(&*one.name);
        one.drive.is_none() && !drives.iter().any(known)
    };
    let of_recordings = recordings
        .iter()
        .enumerate()
        .filter(|(_, one)| alone(one))
        .map(|(place, one)| (moment(&one.began), Row::Recording(place)));
    let mut all: Vec<_> = of_drives.chain(of_recordings).collect();
    // what has no day comes last
    all.sort_by_key(|(at, _)| {
        std::cmp::Reverse(at.map(|(day, minute)| (day.year, day.month, day.day, minute)))
    });
    let mut rows = Vec::with_capacity(all.len() + 12);
    let mut month = None;
    for (at, row) in all {
        if let Some((day, _)) = at
            && month != Some((day.year, day.month))
        {
            month = Some((day.year, day.month));
            rows.push(Row::Month(day.year, day.month));
        }
        rows.push(row);
    }
    rows
}

/// A month as a heading: `Grudzień 2026`.
pub fn month(year: i32, month: u8, language: Language) -> String {
    const MONTHS: [(&str, &str); 12] = [
        ("January", "Styczeń"),
        ("February", "Luty"),
        ("March", "Marzec"),
        ("April", "Kwiecień"),
        ("May", "Maj"),
        ("June", "Czerwiec"),
        ("July", "Lipiec"),
        ("August", "Sierpień"),
        ("September", "Wrzesień"),
        ("October", "Październik"),
        ("November", "Listopad"),
        ("December", "Grudzień"),
    ];
    match MONTHS.get(usize::from(month).wrapping_sub(1)) {
        Some((en, pl)) => {
            let name = if language == Language::Polish { pl } else { en };
            format!("{name} {year}")
        }
        None => year.to_string(),
    }
}

/// The duty of the board which was driven: the same scenery and the same train, or the only one led by the vehicle.
pub fn duty_of<'b>(row: &DriveRow, board: &'b Board) -> Option<(usize, &'b Entry)> {
    let drive = &row.drive;
    let mut there = board
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.duty.scenery.eq_ignore_ascii_case(&drive.scenery));
    let train = drive.train.trim();
    if !train.is_empty() {
        let same = |name: &str| name.eq_ignore_ascii_case(train);
        return there.find(|(_, entry)| {
            entry.duty.timetable.as_deref().is_some_and(same)
                || entry.duty.number.as_deref().is_some_and(same)
                || entry.number.as_deref().is_some_and(same)
        });
    }
    let vehicle = drive.vehicle.as_ref()?;
    let mut led = there.filter(|(_, entry)| {
        let car = entry.duty.cars.get(entry.duty.led);
        car.is_some_and(|car| {
            car.model.eq_ignore_ascii_case(&vehicle.model) && car.folder.eq_ignore_ascii_case(&vehicle.folder)
        })
    });
    let first = led.next();
    first.filter(|_| led.next().is_none())
}

/// The train of a drive as it is read: some sceneries call it by the file of its timetable, of which the name is enough.
pub fn train_name(written: &str) -> &str {
    let parts = written.trim().rsplit(['/', '\\']);
    parts
        .map(str::trim)
        .find(|part| !part.is_empty())
        .unwrap_or_default()
}

/// The name of a scenery as it is read: the title its author gave it, else its file without the ending and with spaces.
pub fn scenery_name(file: &str, board: Option<&Board>, language: Language) -> String {
    let of_board = board.and_then(|board| {
        let same = |known: &str| known.eq_ignore_ascii_case(file);
        let title = |title| scenery_title("", title, language);
        let duty = board.entries.iter().find(|entry| same(&entry.duty.scenery));
        let row = || board.sceneries.iter().find(|row| same(&row.file));
        duty.map(|entry| title(&entry.duty.title))
            .or_else(|| row().map(|row| title(&row.title)))
            .filter(|title| !title.is_empty())
    });
    of_board.unwrap_or_else(|| {
        let stem = match file.rsplit_once('.') {
            Some((stem, ending)) if ending.len() <= 4 && !ending.contains(' ') => stem,
            _ => file,
        };
        let words: Vec<&str> = stem.split(['_', ' ']).filter(|word| !word.is_empty()).collect();
        let name = words.join(" ");
        let mut letters = name.chars();
        match letters.next() {
            Some(first) => first.to_uppercase().chain(letters).collect(),
            None => file.to_owned(),
        }
    })
}

/// From where to where: the first and the last of some stations. Nothing when the train came to only one.
pub fn between<'s>(mut stations: impl DoubleEndedIterator<Item = &'s str>) -> Option<String> {
    let name = |name: &str| station(&station_name(name));
    let first = name(stations.next()?);
    let last = name(stations.next_back()?);
    let whole = !first.is_empty() && !last.is_empty() && first != last;
    whole.then(|| format!("{first} – {last}"))
}

/// What a drive is called: as its duty is on the board, else from where to where, else by its scenery.
pub fn title(row: &DriveRow, board: Option<&Board>, language: Language) -> String {
    let duty = board.and_then(|board| duty_of(row, board));
    if let Some((_, entry)) = duty {
        return entry.title.clone();
    }
    between(row.drive.stops.iter().map(|stop| &*stop.station))
        .unwrap_or_else(|| scenery_name(&row.drive.scenery, board, language))
}

/// What a train most likely was, by its series and its stops: an electric one begins with an E in Poland.
pub fn looks_like(series: &str, has_stops: bool) -> (DutyKind, bool) {
    let kind = if has_stops {
        DutyKind::Passenger
    } else {
        DutyKind::Freight
    };
    (kind, series.trim_start().starts_with(['E', 'e']))
}

/// A line one has driven on.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The file of its scenery.
    pub scenery: String,
    /// How many drives.
    pub drives: usize,
    /// How far \[km\].
    pub kilometres: f64,
}

/// The lines one knows, the one driven most often first.
pub fn lines(drives: &[DriveRow]) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for drive in drives.iter().map(|row| &row.drive) {
        if drive.scenery.trim().is_empty() {
            continue;
        }
        let way = drive.kilometres.filter(|way| way.is_finite()).unwrap_or_default();
        match lines
            .iter_mut()
            .find(|line| line.scenery.eq_ignore_ascii_case(&drive.scenery))
        {
            Some(line) => {
                line.drives += 1;
                line.kilometres += way;
            }
            None => lines.push(Line {
                scenery: drive.scenery.clone(),
                drives: 1,
                kilometres: way,
            }),
        }
    }
    lines.sort_by(|one, other| {
        let by_way = other.kilometres.total_cmp(&one.kilometres);
        other.drives.cmp(&one.drives).then(by_way)
    });
    lines
}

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

    fn driven(began: u64, scenery: &str) -> DriveRow {
        DriveRow {
            drive: Drive {
                began,
                scenery: scenery.to_owned(),
                kilometres: Some(10.0),
                ..Drive::default()
            },
            ..DriveRow::default()
        }
    }

    #[test]
    fn drives_stand_under_their_months() {
        // 27 and 2 December, and 30 November 2026
        let drives = [
            driven(1_798_365_600, "a.scn"),
            driven(1_796_205_600, "b.scn"),
            driven(1_796_032_800, "a.scn"),
        ];
        let file = |name: &str, began: &str| RecordingFile {
            name: name.to_owned(),
            began: began.to_owned(),
            ..RecordingFile::default()
        };
        let mut recordings = vec![
            file("one", "2026-12-20 07:15"),
            file("two", "nobody knows"),
            file("three", "2026-12-27 07:15"),
        ];
        recordings[2].drive = Some("the first".to_owned());
        assert_eq!(
            rows(&drives, &recordings),
            [
                Row::Month(2026, 12),
                Row::Drive(0),
                Row::Recording(0),
                Row::Drive(1),
                Row::Month(2026, 11),
                Row::Drive(2),
                Row::Recording(1),
            ]
        );
        assert!(rows(&[], &[]).is_empty());
        assert_eq!(month(2026, 12, Language::Polish), "Grudzień 2026");
        assert_eq!(month(2026, 1, Language::English), "January 2026");
        assert_eq!(month(2026, 13, Language::English), "2026");
    }

    #[test]
    fn lines_are_counted_by_their_scenery() {
        let drives = [
            driven(0, "a.scn"),
            driven(1, "b.scn"),
            driven(2, "A.scn"),
            driven(3, ""),
        ];
        let known = lines(&drives);
        assert_eq!(known.len(), 2);
        assert_eq!((known[0].drives, known[0].kilometres), (2, 20.0));
        assert_eq!(known[1].scenery, "b.scn");
    }

    #[test]
    fn a_drive_has_a_name() {
        let pl = Language::Polish;
        assert_eq!(
            scenery_name("linia_107__poludnie.scn", None, pl),
            "Linia 107 poludnie"
        );
        assert_eq!(scenery_name("Wierzbowo – Jar", None, pl), "Wierzbowo – Jar");
        assert_eq!(scenery_name("", None, pl), "");
        let ends = |names: &[&str]| between(names.iter().copied());
        assert_eq!(
            ends(&["WOLICA#2", "x", "Mała_Wieś"]).as_deref(),
            Some("Wolica – Mała Wieś")
        );
        assert_eq!(ends(&["Wolica", "WOLICA"]), None);
        assert_eq!(ends(&["Wolica"]), None);
        assert_eq!(title(&driven(0, "td_2.scn"), None, pl), "Td 2");
    }

    #[test]
    fn a_train_is_called_by_its_number_and_not_by_a_path() {
        assert_eq!(train_name("Os2101"), "Os2101");
        assert_eq!(train_name("baltyk/baltyk_km/mpj15120"), "mpj15120");
        assert_eq!(train_name("lk197\\rozklady\\ms55121 "), "ms55121");
        assert_eq!(train_name("a/"), "a");
        assert_eq!(train_name(" "), "");
    }

    #[test]
    fn a_drive_finds_its_duty() {
        use rsz_launcher_core::launcher::Duty;

        let duty = |number: &str, model: &str| Duty {
            scenery: "line.scn".to_owned(),
            number: Some(number.to_owned()),
            cars: vec![rsz_launcher_core::train::Car {
                model: model.to_owned(),
                ..Default::default()
            }],
            ..Duty::default()
        };
        let duties = vec![duty("11", "ep07"), duty("12", "ep07"), duty("13", "en57")];
        let board = Board::new(duties, Vec::new(), Language::Polish);
        let mut row = driven(0, "LINE.scn");
        assert!(
            duty_of(&row, &board).is_none(),
            "nothing is known but the scenery"
        );
        row.drive.train = "12".to_owned();
        let found = duty_of(&row, &board).map(|(_, entry)| entry.duty.number.clone());
        assert_eq!(found, Some(Some("12".to_owned())));
        row.drive.train.clear();
        let vehicle = |model: &str| {
            Some(rsz_launcher_core::profile::Vehicle {
                model: model.to_owned(),
                ..Default::default()
            })
        };
        row.drive.vehicle = vehicle("EN57");
        assert!(duty_of(&row, &board).is_some());
        row.drive.vehicle = vehicle("ep07");
        assert!(duty_of(&row, &board).is_none(), "there are two of them");
    }

    proptest! {
        #[test]
        fn anything_can_be_a_moment_and_a_name(text in ".{0,40}") {
            let _any = moment(&text);
            let _any = scenery_name(&text, None, Language::Polish);
            let _any = between([&*text, "x"].into_iter());
        }
    }
}
