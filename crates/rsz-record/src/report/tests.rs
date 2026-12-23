// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::drive::{Happening, LoggedEvent, Outcome, Stop};

/// A made-up drive with something of everything.
pub(crate) fn drive() -> DriveLog {
    let mut course = crate::drive::course();
    course.sample.speed_kmh = 0.0;
    course.accelerate(0.6, 32.0).drive(120.0);
    course.sample.computer.track_limit_kmh = Some(60.0);
    course
        .drive(40.0)
        .accelerate(-0.7, 20.0)
        .drive(80.0)
        .accelerate(-0.5, 24.0)
        .drive(30.0);
    course.sample.computer.track_limit_kmh = Some(100.0);
    course
        .accelerate(0.4, 55.0)
        .drive(200.0)
        .accelerate(-1.6, 16.0)
        .drive(20.0);
    let mut log = course.log();
    log.scenery = "line <b>.scn".to_owned();
    log.trains = vec!["38100".to_owned()];
    log.complete = true;
    log.stops = vec![
        Stop {
            train: "38100".to_owned(),
            station: "=Nowa Wieś".to_owned(),
            outcome: Outcome::Stopped,
            planned_arrival: Some(36_000.0),
            planned_departure: Some(36_060.0),
            arrived: Some(36_090.0),
            departed: Some(36_130.0),
            short_of_stop: Some(-1.5),
        },
        Stop {
            train: "38100".to_owned(),
            station: "Dolna".to_owned(),
            outcome: Outcome::Missed,
            planned_arrival: Some(36_600.0),
            planned_departure: None,
            arrived: None,
            departed: None,
            short_of_stop: None,
        },
    ];
    log.events.push(LoggedEvent {
        time: 1.0,
        second_of_day: 36_600.0,
        km: 3.25,
        what: Happening::MissedStop {
            station: "Dolna".to_owned(),
        },
    });
    log
}

fn report(log: &DriveLog, language: Language) -> Report<'_> {
    let date = LocalTime {
        year: 2026,
        month: 12,
        day: 23,
        hour: 4,
        minute: 5,
        second: 6,
    };
    Report {
        log,
        date: Some(date),
        language,
        signature_lines: true,
    }
}

#[test]
fn the_page() {
    let log = drive();
    for language in [Language::Polish, Language::English] {
        let page = report(&log, language).html();
        assert!(page.contains(&format!("<html lang=\"{}\">", language.code())));
        assert!(page.contains("line &lt;b&gt;.scn") && !page.contains("<b>.scn"));
        assert!(
            page.contains("10:01:30")
                && page.contains("<path class=\"speed\"")
                && page.contains("2026-12-23")
        );
        // nothing from outside, no script, and every place filled
        for bad in ["http", "<script", "src=", "url(", "{", "NaN", "inf\""] {
            let body = page.split("</style>").nth(1).unwrap();
            assert!(!body.contains(bad), "{bad} in the page");
        }
        for tag in [
            "table", "div", "figure", "svg", "ul", "dl", "tr", "td", "li", "h2", "text", "rect", "p",
        ] {
            let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
            let opened = page.matches(&open).count() + page.matches(&format!("<{tag} ")).count();
            assert_eq!(opened, page.matches(&close).count(), "{tag}");
        }
    }
    let polish = report(&log, Language::Polish).html();
    assert!(
        polish.contains("Pominięty postój: Dolna") && polish.contains("1,5</td>"),
        "a comma in Polish"
    );
}

#[test]
fn the_time_of_the_day_is_left_out_and_so_is_a_day_nobody_gave() {
    let log = drive();
    let page = report(&log, Language::English).html();
    assert!(
        !page.contains("04:05"),
        "when somebody played is nobody's business"
    );
    let without = Report {
        date: None,
        signature_lines: false,
        ..report(&log, Language::English)
    }
    .html();
    assert!(!without.contains("2026") && !without.contains("Trainee"));
}

#[test]
fn a_drive_which_went_nowhere_has_a_page_too() {
    let log = DriveLog::default();
    let page = report(&log, Language::English).html();
    assert!(
        page.contains("the drive was too short")
            && page.contains("No mistakes")
            && page.contains("cut short")
    );
    assert!(!page.contains("<svg"));
    for table in Table::ALL {
        assert!(
            report(&log, Language::English)
                .csv(table)
                .starts_with("\u{feff}\"")
        );
    }
}

/// The cells of a table.
fn cells(csv: &str) -> Vec<Vec<String>> {
    let rows = csv.trim_start_matches('\u{feff}').trim_end().split("\r\n");
    rows.map(|row| {
        row.strip_prefix('"')
            .unwrap()
            .strip_suffix('"')
            .unwrap()
            .split("\";\"")
            .map(str::to_owned)
            .collect()
    })
    .collect()
}

#[test]
fn the_tables() {
    let log = drive();
    for table in Table::ALL {
        for language in [Language::Polish, Language::English] {
            let rows = cells(&report(&log, language).csv(table));
            assert!(
                rows.len() > 1 && rows.iter().all(|row| row.len() == rows[0].len()),
                "{table:?}"
            );
        }
    }
    let stops = cells(&report(&log, Language::Polish).csv(Table::Stops));
    let expected = [
        "38100",
        "'=Nowa Wieś",
        "10:00:00",
        "10:01:30",
        "10:01:00",
        "10:02:10",
        "1,5",
        "-1,5",
        "",
    ];
    assert_eq!(stops[1], expected);
    assert_eq!(stops[2][8], "pominięty");
    let summary = cells(&report(&log, Language::English).csv(Table::Summary));
    assert_eq!(summary[1][..2], ["Score", "Score"]);
    assert_eq!(summary[1][2], format!("{:.0}", Score::of(&log).unwrap().points));
}

/// Writes the page of a made-up drive, to look at it: `RSZ_REPORT_DIR` tells where to.
#[test]
#[ignore = "writes files into RSZ_REPORT_DIR"]
fn a_page_to_look_at() {
    let Some(folder) = std::env::var_os("RSZ_REPORT_DIR") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let log = drive();
    for language in [Language::Polish, Language::English] {
        std::fs::write(
            folder.join(format!("report-{}.html", language.code())),
            report(&log, language).html(),
        )
        .unwrap();
        std::fs::write(
            folder.join(format!("stops-{}.csv", language.code())),
            report(&log, language).csv(Table::Stops),
        )
        .unwrap();
    }
}
