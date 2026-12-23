// SPDX-License-Identifier: MPL-2.0

use rsz_record::drive::{DriveEntry, DriveLog, Outcome, Score};

use super::*;
use crate::text::Language;

fn dir() -> (tempfile::TempDir, UserDir) {
    let folder = tempfile::tempdir().unwrap();
    let dir = UserDir::open(&folder.path().join("profile"), &[]).unwrap();
    (folder, dir)
}

fn drive(series: &str, kilometres: f64) -> Drive {
    Drive {
        began: 1_797_948_300,
        seconds: 5400,
        scenery: "td.scn".to_owned(),
        train: "38100".to_owned(),
        vehicle: Some(Vehicle {
            series: series.to_owned(),
            ..Vehicle::default()
        }),
        kilometres: Some(kilometres),
        ..Drive::default()
    }
}

#[test]
fn a_name_and_a_picture() {
    let (folder, dir) = dir();
    assert_eq!(load(&dir).unwrap(), (Player::default(), None));
    set_name(&dir, "  Zażółć\n\tGęślą  ").unwrap();
    assert_eq!(load(&dir).unwrap().0.name, "Zażółć Gęślą");
    set_name(&dir, &"x".repeat(100)).unwrap();
    assert_eq!(load(&dir).unwrap().0.name.len(), 32);

    // a TGA of 2 by 2 pixels
    let mut picture = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, 24, 0];
    picture.extend([200; 12]);
    let file = folder.path().join("me.tga");
    std::fs::write(&file, picture).unwrap();
    set_avatar(&dir, Some(&file)).unwrap();
    let avatar = load(&dir).unwrap().0.avatar.unwrap();
    assert!(std::fs::read(avatar).unwrap().starts_with(b"\x89PNG"));
    std::fs::write(&file, "no picture").unwrap();
    assert!(set_avatar(&dir, Some(&file)).is_err());
    set_avatar(&dir, None).unwrap();
    assert_eq!(load(&dir).unwrap().0.avatar, None);

    dir.write(FILE, b"{").unwrap();
    assert_eq!(load(&dir).unwrap().1.unwrap().message.key, "error.broken_file");
    assert_eq!(load(&dir).unwrap().1, None);
}

#[test]
fn the_log_survives_a_cut_line() {
    let (_folder, dir) = dir();
    let drives = Drives::open(dir.clone());
    assert!(drives.list().unwrap().is_empty());
    let first = drives.add(&drive("EP07", 10.0)).unwrap();
    std::io::Write::write_all(&mut dir.append("drives.jsonl").unwrap(), b"{\"id\":").unwrap();
    let second = drives.add(&drive("ET22", f64::NAN)).unwrap();
    let list = drives.list().unwrap();
    assert_eq!(
        list.iter().map(|drive| &drive.id).collect::<Vec<_>>(),
        [&first, &second]
    );
    assert_eq!((list[0].kilometres, list[1].kilometres), (Some(10.0), None));
    drives.remove(Some(&first)).unwrap();
    assert_eq!(drives.list().unwrap().len(), 1);
    assert_eq!(
        drives.remove(Some(&first)).unwrap_err().message.key,
        "profile.no_drive"
    );
    drives.remove(None).unwrap();
    drives.remove(None).unwrap();
    assert!(drives.list().unwrap().is_empty());
}

#[test]
fn marks_and_qualifications() {
    let mut late = drive("ep07", 60.0);
    late.stops = vec![
        Stop {
            station: "A".to_owned(),
            late: 359,
        },
        Stop {
            station: "B".to_owned(),
            late: 360,
        },
    ];
    assert_eq!((late.on_time(), late.score()), (1, Some(90.0)));
    let mut bad = drive("EP07 ", 60.0);
    bad.mistakes = Mistakes {
        signals_passed: 1,
        speeding: 100.0,
        emergency_brakings: 2,
        ..Mistakes::default()
    };
    assert_eq!(bad.score(), Some(40.0));
    bad.mistakes.crashed = true;
    assert_eq!(bad.score(), Some(0.0));
    let classic = Drive {
        kilometres: None,
        program: Program::Classic,
        vehicle: None,
        ..drive("", 0.0)
    };
    assert_eq!(classic.score(), None);

    let mut drives = vec![late, classic, drive("ET22", 5.0)];
    let sums = statistics(&drives);
    assert_eq!(
        (sums.drives, sums.kilometres, sums.stops, sums.on_time),
        (3, 65.0, 2, 1)
    );
    assert_eq!(sums.score, Some(95.0));
    let [ep07, et22] = &sums.series[..] else {
        panic!("{:?}", sums.series);
    };
    assert_eq!(
        (ep07.name.as_str(), ep07.qualification, ep07.next),
        ("EP07", Qualification::Trainee, Some(Qualification::Driver))
    );
    assert_eq!((ep07.kilometres_left, ep07.drives_left), (90.0, 4));
    assert_eq!(
        (et22.qualification, et22.kilometres_left),
        (Qualification::None, 5.0)
    );

    drives.extend((0..40).map(|_| drive("EP07", 40.0)));
    let sums = statistics(&drives);
    assert_eq!(
        (sums.series[0].qualification, sums.series[0].next),
        (Qualification::Instructor, None)
    );
    // many kilometres don't make up for bad driving
    drives.extend((0..40).map(|_| bad.clone()));
    assert_eq!(
        statistics(&drives).series[0].qualification,
        Qualification::Trainee
    );
    assert_eq!(statistics(&[]), Statistics::default());
}

/// A log of `rsz-record` with these numbers.
fn watched(change: impl FnOnce(&mut DriveLog)) -> DriveLog {
    let mut log = DriveLog {
        scenery: "td.scn".to_owned(),
        trains: vec!["38100".to_owned(), "38101".to_owned()],
        kilometres: 12.0,
        duration: 900.4,
        moving_seconds: 700.0,
        complete: true,
        ..DriveLog::default()
    };
    change(&mut log);
    log
}

#[test]
fn a_watched_drive_has_the_mark_of_its_log() {
    let stop = |outcome, arrived: Option<f64>| rsz_record::drive::Stop {
        train: "38100".to_owned(),
        station: "A".to_owned(),
        outcome,
        planned_arrival: Some(1000.0),
        planned_departure: None,
        arrived,
        departed: None,
        short_of_stop: None,
    };
    let changes: [&dyn Fn(&mut DriveLog); 7] = [
        &|_| (),
        &|log| (log.jolts, log.hard_brakings) = (3, 4),
        &|log| (log.jolts, log.hard_brakings, log.protection_brakings) = (30, 40, 2),
        &|log| {
            log.emergency_brakings = 1;
            log.speeding_seconds = 77.0;
            log.stops = vec![
                stop(Outcome::Stopped, Some(1010.0)),
                stop(Outcome::Stopped, Some(1359.5)),
                stop(Outcome::Missed, None),
            ];
        },
        &|log| log.signals_passed = 3,
        &|log| log.derailed = true,
        &|log| log.kilometres = 0.05,
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let log = watched(change);
        let drive = Drive::of_log(&log, 1_797_948_300, None);
        let own = Score::of(&log).map(|score| score.points);
        let near = match (drive.score(), own) {
            (Some(one), Some(other)) => (one - other).abs() < 1e-9,
            (one, other) => one == other,
        };
        assert!(near, "{number}: {:?} and not {own:?}", drive.score());
        // the entry of rsz-record as it is comes to the same but for the comfort
        let entry: Drive =
            serde_json::from_value(serde_json::to_value(DriveEntry::new(&log, 5, None)).unwrap()).unwrap();
        assert_eq!((entry.began, &entry.train), (5, &"38100, 38101".to_owned()));
        assert_eq!(entry, Drive::from(DriveEntry::new(&log, 5, None)));
    }
}

#[test]
fn a_drive_keeps_its_log_and_older_files_are_read() {
    let (_folder, dir) = dir();
    // as version 0.1 has written them
    let old = "{\"id\":\"0123456789ab\",\"began\":1797948300,\"seconds\":5400,\"program\":\"ruszyna\",\"mode\":\"alone\",\
        \"scenery\":\"td.scn\",\"train\":\"38100\",\"vehicle\":null,\"kilometres\":12.0,\"stops\":[],\
        \"mistakes\":{\"signals_passed\":1,\"speeding\":0.0,\"emergency_brakings\":0,\"hard_couplings\":0,\"crashed\":false}}";
    dir.write("drives.jsonl", format!("{old}\n").as_bytes()).unwrap();
    let drives = Drives::open(dir.clone());
    let list = drives.list().unwrap();
    assert_eq!(
        (list[0].score(), list[0].further),
        (Some(60.0), FurtherMistakes::default())
    );
    // and what is unknown to it isn't written where there is nothing to say
    assert_eq!(serde_json::to_string(&list[0]).unwrap(), old);

    let log = watched(|log| log.jolts = 2);
    let id = drives.add_watched(&Drive::of_log(&log, 7, None), &log).unwrap();
    assert_eq!(drives.log(&id).unwrap(), Some(log));
    assert_eq!(drives.list().unwrap()[1].score(), Some(98.0));
    for none in ["0123456789ab", "", "../player", "a/b"] {
        assert_eq!(drives.log(none).unwrap(), None);
    }
    drives.remove(Some(&id)).unwrap();
    assert_eq!(drives.log(&id).unwrap(), None);
    assert_eq!(drives.list().unwrap(), list);
}

#[test]
fn details_and_reports_of_a_drive() {
    let log = watched(|log| {
        log.signals_passed = 1;
        log.events = vec![rsz_record::drive::LoggedEvent {
            time: 5.0,
            second_of_day: 3600.0,
            km: 1.5,
            what: rsz_record::drive::Happening::SignalPassed {
                signal: "<A1>".to_owned(),
            },
        }];
    });
    let details = DriveDetails::new(log.clone());
    assert_eq!((details.score, details.lost.len()), (Some(60.0), 1));
    assert!(details.lost[0].rule.pl != details.lost[0].rule.en && details.lost[0].points == 40.0);
    assert!(details.events[0].text.pl.contains("<A1>"));
    assert_eq!(rules().len(), rsz_record::drive::RULES.len());
    assert!(
        rules()
            .iter()
            .all(|rule| !rule.pl.starts_with("rule.") && rule.pl != rule.en)
    );

    let page = drive_report(&log, ReportForm::Page, Language::Polish, None, true);
    assert!(page.contains("&lt;A1&gt;") && !page.contains("<A1>") && page.contains("td.scn"));
    let mut tables = Vec::new();
    for form in [
        ReportForm::Summary,
        ReportForm::Stops,
        ReportForm::Events,
        ReportForm::Speed,
    ] {
        let table = drive_report(&log, form, Language::English, None, false);
        assert!(table.starts_with('\u{feff}') && !tables.contains(&table));
        tables.push(table);
    }
}

#[test]
fn files_for_others() {
    let mut one = drive("EP07", 12.34);
    one.scenery = "=1+1 <b>\"x\"".to_owned();
    one.mistakes.signals_passed = 2;
    one.further.jolts = 3;
    let drives = [one];
    let csv = export(&drives, Some("Ann"), ExportFormat::Csv, Language::Polish);
    assert!(csv.contains("\"'=1+1 <b>\"\"x\"\"\""), "{csv}");
    assert!(csv.contains("szarpnięcia: 3"));
    assert!(csv.contains("\"12,3\"") && csv.contains("2026-12-22 14:05") && !csv.contains("Ann"));
    let html = export(&drives, None, ExportFormat::Html, Language::English);
    assert!(
        html.contains("&lt;b&gt;")
            && !html.contains("<b>")
            && html.contains("12.3")
            && html.contains("lang=\"en\"")
    );
    assert!(export(&drives, Some("A&B"), ExportFormat::Html, Language::Polish).contains("<p>A&amp;B</p>"));
}
