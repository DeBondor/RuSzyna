// SPDX-License-Identifier: MPL-2.0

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
    dir.append("drives.jsonl")
        .and_then(|mut file| Ok(std::io::Write::write_all(&mut file, b"{\"id\":").unwrap()))
        .unwrap();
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

#[test]
fn files_for_others() {
    let mut one = drive("EP07", 12.34);
    one.scenery = "=1+1 <b>\"x\"".to_owned();
    one.mistakes.signals_passed = 2;
    let drives = [one];
    let csv = export(&drives, Some("Ann"), ExportFormat::Csv, Language::Polish);
    assert!(csv.contains("\"'=1+1 <b>\"\"x\"\"\""), "{csv}");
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
