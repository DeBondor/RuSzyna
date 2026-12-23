// SPDX-License-Identifier: MPL-2.0

use super::recorder::{LOCO, around, seen, start, started};
use super::*;

fn write_session(folder: &std::path::Path, limits: Limits, seconds: u32) -> (PathBuf, DriveSeen) {
    let vehicles = [seen(LOCO, "loco")];
    let now = around(&vehicles, &[], &[]);
    let mut session = BlackBox::create(folder, limits, &start(), started(), &Map::default(), &now).unwrap();
    for _ in 0..seconds * 50 {
        let due = session.advance(0.02);
        if due.cab {
            session.recorder().cab(
                LOCO,
                CabSample {
                    speed_kmh: 36.0,
                    driver: Driver::Human,
                    ..CabSample::default()
                },
            );
        }
        if due.look {
            session.recorder().look(&now);
        }
    }
    let path = session.path().to_owned();
    let full = session.is_full();
    let (recorder, state) = session.finish();
    (
        path,
        DriveSeen {
            full,
            state,
            kilometres: recorder.watch().log().kilometres,
        },
    )
}

struct DriveSeen {
    full: bool,
    state: State,
    kilometres: f64,
}

#[test]
fn a_session_is_in_its_file() {
    let folder = tempfile::tempdir().unwrap();
    let recordings = folder.path().join("recordings");
    let (path, seen) = write_session(&recordings, Limits::default(), 100);
    assert_eq!(path.file_name().unwrap(), "td_2026-12-23_04-05-06.blackbox");
    assert_eq!((seen.full, seen.state), (false, State::Closed));
    assert!((seen.kilometres - 1.0).abs() < 0.01, "{}", seen.kilometres);
    let recording = Recording::read(&path).unwrap();
    assert!(recording.complete && recording.malformed == 0 && recording.unknown == 0);
    assert!(
        (998..=1002).contains(&recording.cab.len()),
        "{}",
        recording.cab.len()
    );
    assert!((recording.duration - 100.0).abs() < 0.1);
    // the same second: another name
    let (other, _) = write_session(&recordings, Limits::default(), 1);
    assert_eq!(other.file_name().unwrap(), "td-2_2026-12-23_04-05-06.blackbox");
}

#[test]
fn a_full_recording_ends_in_order_and_the_drive_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let (path, seen) = write_session(folder.path(), Limits { bytes: 50_000 }, 100);
    assert_eq!((seen.full, seen.state), (true, State::Closed));
    assert!(
        (seen.kilometres - 1.0).abs() < 0.01,
        "the driving log needs no file"
    );
    let size = std::fs::metadata(&path).unwrap().len();
    assert!((40_000..=50_013).contains(&size), "{size}");
    assert!(Recording::read(&path).unwrap().complete);
}

#[test]
fn a_crash_loses_no_more_than_what_came_last() {
    let folder = tempfile::tempdir().unwrap();
    let vehicles = [seen(LOCO, "loco")];
    let now = around(&vehicles, &[], &[]);
    let mut session = BlackBox::create(
        folder.path(),
        Limits::default(),
        &start(),
        started(),
        &Map::default(),
        &now,
    )
    .unwrap();
    for second in 0..30 {
        for _ in 0..50 {
            if session.advance(0.02).look {
                session.recorder().look(&now);
            }
        }
        // the next frame hands the second over
        if second == 29 {
            session.advance(0.02);
        }
    }
    let path = session.path().to_owned();
    // as a crash leaves it: nobody closes the file
    std::mem::forget(session);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let recording = Recording::read(&path).unwrap();
        if recording.duration >= 28.5 {
            assert!(!recording.complete);
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "only {} s are in the file",
            recording.duration
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn the_background_file_keeps_the_order() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("x");
    assert!(BackgroundFile::create(&folder.path().join("no/such/folder")).is_err());
    let mut file = BackgroundFile::create(&path).unwrap();
    assert!(BackgroundFile::create(&path).is_err(), "never over another file");
    let mut expected = Vec::new();
    let mut part = Vec::new();
    for number in 0..200_u32 {
        part.extend(number.to_le_bytes().repeat(number as usize % 7));
        expected.extend_from_slice(&part);
        file.hand_over(&mut part);
        assert!(part.is_empty());
    }
    assert_eq!(file.state(), State::Writing);
    assert_eq!(file.close(), State::Closed);
    assert_eq!(std::fs::read(&path).unwrap(), expected);
    // what comes afterwards is dropped
    part.push(1);
    file.hand_over(&mut part);
    assert_eq!(
        (file.close(), std::fs::read(&path).unwrap()),
        (State::Closed, expected)
    );
}

#[test]
fn names_of_recordings() {
    assert_eq!(scenery_stem("scenery/$td_rozkład.v2.scn"), "td_rozk_ad_v2");
    assert_eq!(scenery_stem("$.scn"), "scenery");
    assert_eq!(scenery_stem(""), "scenery");
    assert_eq!(file_name("$td.scn", started()), "td_2026-12-23_04-05-06.blackbox");
}

#[test]
fn old_recordings_go_and_other_files_stay() {
    let folder = tempfile::tempdir().unwrap();
    let make = |name: &str| std::fs::write(folder.path().join(name), [0; 100]).unwrap();
    for day in 1..=6 {
        make(&format!("x{}_2026-01-0{day}_00-00-00.blackbox", 9 - day));
    }
    make("notes.txt");
    make("mine.blackbox");
    make("a_2020-01-01_00-00-0x.blackbox");
    let left = || {
        let mut names: Vec<_> = std::fs::read_dir(folder.path())
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        prune(
            folder.path(),
            Keep {
                files: 4,
                bytes: 1000
            }
        )
        .unwrap()
        .len(),
        2
    );
    assert_eq!(
        prune(folder.path(), Keep { files: 9, bytes: 250 }).unwrap().len(),
        2
    );
    let others = ["a_2020-01-01_00-00-0x.blackbox", "mine.blackbox", "notes.txt"];
    let kept = [
        "x3_2026-01-06_00-00-00.blackbox",
        "x4_2026-01-05_00-00-00.blackbox",
    ];
    assert_eq!(left(), [&others[..], &kept[..]].concat());
    assert_eq!(
        prune(folder.path(), Keep { files: 0, bytes: 0 }).unwrap().len(),
        1,
        "the newest one stays"
    );
}

proptest! {
    #[test]
    fn garbage_does_no_harm(garbage in proptest::collection::vec(any::<u8>(), 0..2000), code in 0_u8..0x40) {
        for bytes in [garbage.clone(), raw(code, &garbage), [file(&[]), garbage].concat()] {
            let mut watch = crate::drive::DriveWatch::new();
            if let Ok(Some(mut reader)) = RecordReader::new(Cursor::new(bytes)) {
                while let Ok(Some(item)) = reader.next_item() {
                    if let Item::Record(record) = item {
                        watch.take(&record);
                    }
                }
            }
            watch.log();
        }
    }

    #[test]
    fn damaged_recordings_do_no_harm(places in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..20)) {
        let mut bytes = file(&every_kind());
        for (place, byte) in places {
            let place = place.index(bytes.len());
            bytes[place] = byte;
        }
        let mut recording = Recording::default();
        let mut watch = crate::drive::DriveWatch::new();
        if let Ok(Some(mut reader)) = RecordReader::new(Cursor::new(bytes)) {
            while let Ok(Some(item)) = reader.next_item() {
                if let Item::Record(record) = item {
                    watch.take(&record);
                    recording.take(record);
                }
            }
        }
        recording.vehicles_at(13.5);
        watch.log();
    }
}

/// Every recording of the original under the folder in `RSZ_BLACKBOX_DIR`: read, and written again to the same bytes.
#[test]
#[ignore = "needs recordings of the original in RSZ_BLACKBOX_DIR"]
fn recordings_of_the_original_come_out_the_same() {
    let Some(folder) = std::env::var_os("RSZ_BLACKBOX_DIR") else {
        return;
    };
    let mut open = vec![PathBuf::from(folder)];
    let (mut files, mut records, mut size) = (0, 0, 0);
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else if path.extension().is_some_and(|extension| extension == "blackbox") {
                let bytes = std::fs::read(&path).unwrap();
                let mut again = file(&[]);
                let mut reader = RecordReader::new(Cursor::new(&bytes)).unwrap().unwrap();
                while let Some(item) = reader.next_item().unwrap() {
                    let Item::Record(record) = item else {
                        panic!("{}: {item:?}", path.display())
                    };
                    record.encode(&mut again);
                    records += 1;
                }
                assert!(bytes.starts_with(&again), "{}", path.display());
                assert!(
                    bytes.len() - again.len() < 5000,
                    "{}: {} bytes left",
                    path.display(),
                    bytes.len() - again.len()
                );
                files += 1;
                size += bytes.len();
            }
        }
    }
    println!("{files} recordings, {records} records, {size} bytes, the same when written again");
    assert!(files > 0);
}
