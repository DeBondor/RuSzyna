// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_odometer.cpp

use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::num::near;

const TODAY: Day = Day(20_778);

fn days_ago(days: i32) -> Day {
    Day(TODAY.0 - days)
}

fn days_on(days: i32) -> Day {
    Day(TODAY.0 + days)
}

fn begun(km: f64) -> Odometer {
    started(km, OdometerSource::Saved)
}

fn run(km: f64, metres: f64) -> Odometer {
    let mut odometer = begun(km);
    odometer.run(metres);
    odometer
}

fn guessed_run(km: f64, metres: f64) -> Odometer {
    let mut odometer = started(km, OdometerSource::Guessed);
    odometer.run(metres);
    odometer
}

fn read(text: &str) -> Store {
    read_on(text, TODAY)
}

fn read_on(text: &str, today: Day) -> Store {
    let mut store = Store::default();
    store.read(text, today);
    store
}

fn read_file(path: &Path) -> Store {
    read(&fs::read_to_string(path).unwrap())
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir_in(scratch()).unwrap();
    let path = folder.path().join("eu07_odometers.txt");
    (folder, path)
}

/// The folder of the build, so that nothing is written on the system drive.
fn scratch() -> PathBuf {
    let folder = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("odometer-tests");
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn save_all(store: &mut Store, path: &Path, today: Day) -> Saved {
    save(store, path, today, EXPIRY).unwrap()
}

/// A comment added to the file; a save which writes the file drops it.
fn mark(path: &Path) {
    let text = fs::read_to_string(path).unwrap();
    fs::write(path, text + "# not written since\n").unwrap();
}

fn is_marked(path: &Path) -> bool {
    fs::read_to_string(path).unwrap().contains("# not written since")
}

/// The save of `late` reads the file before that of `early` writes it, and puts its own in place after.
fn interleave(early: &mut Store, late: &mut Store, path: &Path) {
    let view = path.with_file_name("late_view.txt");
    fs::copy(path, &view).unwrap();
    save_all(early, path, TODAY);
    save_all(late, &view, TODAY);
    fs::rename(&view, path).unwrap();
}

#[test]
fn a_day_is_a_date_and_back() {
    assert_eq!(Day::of(1970, 1, 1), Some(Day(0)));
    assert_eq!(Day::of(2026, 11, 21), Some(TODAY));
    assert_eq!(Day::of(2000, 2, 29).unwrap().to_string(), "2000-02-29");
    assert_eq!(Day::of(1900, 2, 29), None);
    assert_eq!(Day::of(2026, 13, 1), None);
    assert_eq!(Day::of(2026, 4, 31), None);
    assert_eq!(Day::of_unix_time(86_399), Day(0));
    assert_eq!(Day::of_unix_time(-1), Day(-1));
    for day in (-719_468 + 366..2_900_000).step_by(997) {
        let (year, month, of_month) = Day(day).date();
        assert_eq!(Day::of(year, month, of_month), Some(Day(day)));
    }
}

#[test]
fn a_store_reads_back_what_it_writes() {
    let mut store = Store::default();
    store.record("EN76-012a", &run(1_361_539.428_3, 1000.0), TODAY);
    store.record("loco with spaces", &run(42.0, 500.0), TODAY);
    assert!(store.is_modified());
    let mut other = Store::default();
    assert_eq!(other.read(&store.write(), TODAY), 2);
    assert!(near(other.find("EN76-012a").unwrap(), 1_361_540.428_3));
    assert!(near(other.find("loco with spaces").unwrap(), 42.5));
    assert_eq!(other.find("EN76-012"), None);
    assert!(!other.is_modified());
}

#[test]
fn comments_and_malformed_lines_are_skipped() {
    let mut store = Store::default();
    let text =
        "# comment\r\n100.5 good\r\n\nnonsense\nabc name\n-5 negative\nnan notanumber\n7 \n200\ttabbed\n";
    assert_eq!(store.read(text, TODAY), 2);
    assert_eq!(store.find("good"), Some(100.5));
    assert_eq!(store.find("tabbed"), Some(200.0));
    assert_eq!(store.len(), 2);

    let mut store = Store::default();
    let text = "~300 guessed one\n~ nothing\n~abc name\n~-5 negative\n~~5 twice\n400 known\n";
    assert_eq!(store.read(text, TODAY), 2);
    assert_eq!(store.find("guessed one"), Some(300.0));
    assert!(store.is_guessed("guessed one"));
    assert!(!store.is_guessed("known"));
    assert!(!store.is_guessed("missing"));
}

#[test]
fn a_vehicle_gets_in_once_it_has_run() {
    let mut store = Store::default();
    store.record("standing", &started(5000.0, OdometerSource::Guessed), TODAY);
    store.record("", &run(1.0, 1000.0), TODAY);
    store.record("two\nlines", &run(1.0, 1000.0), TODAY);
    assert!(store.is_empty());
    assert!(!store.is_modified());
    store.record("running", &run(5000.0, 250.0), TODAY);
    assert!(near(store.find("running").unwrap(), 5000.25));
    assert!(store.is_modified());

    let mut store = read("300 known\n");
    store.record("known", &begun(300.0), TODAY);
    assert!(!store.is_modified());
    store.record("known", &run(300.0, 1000.0), TODAY);
    assert!(near(store.find("known").unwrap(), 301.0));
    assert!(store.is_modified());
}

#[test]
fn the_files_of_the_screens_in_python_are_read() {
    assert_eq!(read_legacy("1361539.4283109533"), Some(1_361_539.428_310_953_3));
    assert_eq!(read_legacy("170650.0\n"), Some(170_650.0));
    assert_eq!(read_legacy("  5000 "), Some(5000.0));
    assert_eq!(read_legacy(""), None);
    assert_eq!(read_legacy("12 km"), None);
    assert_eq!(read_legacy("inf"), None);

    let files = legacy_files("EN76-022a");
    assert_eq!(
        files.in_vehicle_folder.as_deref(),
        Some("kilometry/EN76-022_przebieg.txt")
    );
    assert_eq!(
        files.in_scripts.as_deref(),
        Some("kilometry/EN76-022a_przebieg.txt")
    );
    assert_eq!(legacy_files("a").in_vehicle_folder, None);
    assert_eq!(
        legacy_files(""),
        LegacyFiles {
            in_vehicle_folder: None,
            in_scripts: None
        }
    );
}

#[test]
fn the_state_starts_from_the_store_else_from_python_else_from_a_guess() {
    let store = read("2000 EN76-012b\n");
    let saved = starting_state(&store, "EN76-012b", Some(1_361_539.5));
    assert_eq!((saved.source, saved.km), (OdometerSource::Saved, 2000.0));
    let legacy = starting_state(&store, "EN76-012a", Some(1_361_539.5));
    assert_eq!((legacy.source, legacy.km), (OdometerSource::Legacy, 1_361_539.5));
    assert_eq!(legacy.start, legacy.km);
    let guessed = starting_state(&store, "SM42-001", None);
    assert_eq!(
        (guessed.source, guessed.km),
        (OdometerSource::Guessed, guessed_state("SM42-001"))
    );
    assert!(!guessed.moved());
    for name in ["", "a", "EN57-1001ra", "ET22-100", "SM42-001"] {
        assert!((10_000.0..500_000.0).contains(&guessed_state(name)));
    }
    assert_ne!(guessed_state("ET22-100"), guessed_state("ET22-101"));
}

#[test]
fn the_counter_of_a_cab_replaces_only_a_guessed_state() {
    assert_eq!(counter_seed(101_532.0, 1.0), Some(101_532.0));
    assert!(near(counter_seed(1_015_320.0, 10.0).unwrap(), 101_532.0));
    assert_eq!(counter_seed(0.0, 1.0), None);
    assert_eq!(counter_seed(100.0, 0.0), None);
    assert_eq!(counter_seed(-100.0, 1.0), None);

    let mut odometer = guessed_run(33_333.0, 2000.0);
    seed(&mut odometer, 101_532.0);
    assert_eq!(odometer.source, OdometerSource::Counter);
    assert_eq!(odometer.start, 101_532.0);
    assert!(near(odometer.km, 101_534.0));
    // the next cab loaded doesn't seed it again
    seed(&mut odometer, 5.0);
    assert_eq!(odometer.start, 101_532.0);
    for source in [OdometerSource::Saved, OdometerSource::Legacy] {
        let mut odometer = started(777.0, source);
        seed(&mut odometer, 101_532.0);
        assert_eq!((odometer.km, odometer.source), (777.0, source));
    }
}

#[test]
fn a_state_counted_from_a_made_up_one_is_saved_as_such() {
    let name = "EU07-424";
    let guess = guessed_state(name);
    let mut first = Store::default();
    let mut ai = starting_state(&first, name, None);
    ai.run(30_000.0);
    first.record(name, &ai, TODAY);
    assert!(first.write().contains("\n~"));

    let mut second = read(&first.write());
    assert!(second.is_guessed(name));
    let mut player = starting_state(&second, name, None);
    assert_eq!(player.source, OdometerSource::Guessed);
    assert!(near(player.km, guess + 30.0));

    // it runs with no cab again: it stays guessed
    let mut again = second.clone();
    let mut without = player.clone();
    without.run(1000.0);
    again.record(name, &without, TODAY);
    assert!(again.is_guessed(name));
    assert!(near(again.find(name).unwrap(), guess + 31.0));

    // a cab whose counter has an offset: it replaces the made up state, the 30 km stay
    player.run(2000.0);
    seed(&mut player, 101_532.0);
    assert!(near(player.start, 101_562.0));
    assert!(near(player.km, 101_564.0));
    second.record(name, &player, TODAY);
    assert!(!second.is_guessed(name));
    assert!(near(second.find(name).unwrap(), 101_564.0));
    // also when it shows less than the made up one did
    let mut replaced = read("~400000 SM42-001\n");
    replaced.record("SM42-001", &started(10.0, OdometerSource::Counter), TODAY);
    assert_eq!(replaced.find("SM42-001"), Some(10.0));
    assert!(!replaced.is_guessed("SM42-001"));
    assert!(replaced.is_modified());
}

#[test]
fn a_state_is_replaced_only_by_a_newer_one() {
    let mut store = read("500 known\n~600 guessed\n");
    store.record("known", &run(400.0, 50_000.0), TODAY);
    assert_eq!(store.find("known"), Some(500.0));
    assert!(!store.is_modified());
    store.record("known", &run(900.0, 0.0), TODAY);
    assert_eq!(store.find("known"), Some(900.0));
    assert!(store.is_modified());
    let guessed = guessed_run(5000.0, 1000.0);
    store.record("known", &guessed, TODAY);
    assert_eq!(store.find("known"), Some(900.0));
    store.record("guessed", &guessed, TODAY);
    assert!(near(store.find("guessed").unwrap(), 5001.0));
    assert!(store.is_guessed("guessed"));
}

#[test]
fn only_a_vehicle_with_a_cab_or_an_odometer_shown_is_kept() {
    let mut guessed = guessed_run(5000.0, 1500.0);
    assert!(!is_kept(false, &guessed));
    assert!(is_kept(true, &guessed));
    guessed.shown = true;
    assert!(is_kept(false, &guessed));
    guessed.shown = false;
    seed(&mut guessed, 85.0);
    assert!(is_kept(false, &guessed));
    assert!(near(guessed.km, 86.5));
}

#[test]
fn two_simulations_saving_one_file_keep_each_others_states() {
    let (folder, path) = folder();
    fs::write(&path, "1000 shared\n~20000 both guessed\n50 untouched\n").unwrap();
    let (mut first, mut second) = (read_file(&path), read_file(&path));
    first.record("shared", &run(1000.0, 5000.0), TODAY);
    first.record("first only", &run(70.0, 1000.0), TODAY);
    first.record("both guessed", &guessed_run(20_000.0, 3000.0), TODAY);
    second.record("shared", &run(1000.0, 2000.0), TODAY);
    second.record("second only", &run(80.0, 1000.0), TODAY);
    second.record("both guessed", &guessed_run(20_000.0, 1000.0), TODAY);
    save_all(&mut first, &path, TODAY);
    assert!(!first.is_modified());
    save_all(&mut second, &path, TODAY);

    let saved = read_file(&path);
    assert_eq!(saved.len(), 5);
    // the larger state, not the sum of the two: they counted the same run
    assert!(near(saved.find("shared").unwrap(), 1005.0));
    assert!(near(saved.find("first only").unwrap(), 71.0));
    assert!(near(saved.find("second only").unwrap(), 81.0));
    assert!(near(saved.find("both guessed").unwrap(), 20_003.0));
    assert!(saved.is_guessed("both guessed"));
    assert_eq!(saved.find("untouched"), Some(50.0));
    assert!(near(second.find("first only").unwrap(), 71.0));
    // nothing but the file is left in the folder
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);

    // a known state saved by one replaces a guessed one of the other
    first.record("both guessed", &started(100.0, OdometerSource::Counter), TODAY);
    save_all(&mut first, &path, TODAY);
    second.record("both guessed", &guessed_run(20_003.0, 5000.0), TODAY);
    save_all(&mut second, &path, TODAY);
    let after = read_file(&path);
    assert_eq!(after.find("both guessed"), Some(100.0));
    assert!(!after.is_guessed("both guessed"));
    assert!(near(after.find("second only").unwrap(), 81.0));
}

#[test]
fn a_save_another_one_was_put_over_is_written_again() {
    let (_folder, path) = folder();
    fs::write(&path, "1000 shared\n").unwrap();
    let (mut first, mut second) = (read_file(&path), read_file(&path));
    first.record("first only", &run(70.0, 1000.0), TODAY);
    second.record("second only", &run(80.0, 1000.0), TODAY);
    interleave(&mut second, &mut first, &path);
    assert_eq!(read_file(&path).find("second only"), None);

    assert!(!second.is_modified());
    let saved = save_all(&mut second, &path, TODAY);
    assert!(saved.written && saved.again);
    let there = read_file(&path);
    assert_eq!(there.len(), 3);
    assert!(near(there.find("second only").unwrap(), 81.0));
    assert!(near(there.find("first only").unwrap(), 71.0));

    mark(&path);
    for _ in 0..3 {
        assert_eq!(save_all(&mut first, &path, TODAY), Saved::default());
        assert_eq!(save_all(&mut second, &path, TODAY), Saved::default());
    }
    assert!(is_marked(&path));
}

#[test]
fn two_simulations_settle_on_the_newer_state() {
    let (_folder, path) = folder();
    fs::write(&path, "1000 shared\n~20000 guessed by both\n").unwrap();
    let (mut first, mut second) = (read_file(&path), read_file(&path));
    first.record("shared", &run(1000.0, 10_000.0), TODAY);
    second.record("shared", &run(1000.0, 5000.0), TODAY);
    first.record("guessed by both", &guessed_run(20_000.0, 9000.0), TODAY);
    second.record("guessed by both", &started(300.0, OdometerSource::Counter), TODAY);
    interleave(&mut second, &mut first, &path);
    assert!(read_file(&path).is_guessed("guessed by both"));

    save_all(&mut second, &path, TODAY);
    save_all(&mut first, &path, TODAY);
    let settled = read_file(&path);
    assert!(near(settled.find("shared").unwrap(), 1010.0));
    assert_eq!(settled.find("guessed by both"), Some(300.0));
    assert!(!settled.is_guessed("guessed by both"));
    assert_eq!(first.find("guessed by both"), Some(300.0));
    assert!(near(second.find("shared").unwrap(), 1010.0));
    mark(&path);
    for _ in 0..3 {
        save_all(&mut first, &path, TODAY);
        save_all(&mut second, &path, TODAY);
    }
    assert!(is_marked(&path));
}

#[test]
fn nothing_recorded_since_writes_nothing() {
    let (_folder, path) = folder();
    let mut store = Store::default();
    store.record("known", &run(1000.0, 1234.56789), TODAY);
    store.record("guessed", &guessed_run(12_345.678912, 98.76543), TODAY);
    assert!(save_all(&mut store, &path, TODAY).written);
    mark(&path);
    assert!(!save_all(&mut store, &path, TODAY).written);
    assert!(is_marked(&path));
    // the saves after it don't look at the file any more
    fs::remove_file(&path).unwrap();
    save_all(&mut store, &path, TODAY);
    assert!(!path.exists());
}

#[test]
fn a_file_without_stamps_counts_from_the_day_it_is_read() {
    let text = "# odometer states\n1000.0000 EU07-424\n~20000.0000 SM42-001\n42.5000 loco with spaces\n";
    let (_folder, path) = folder();
    fs::write(&path, text).unwrap();
    let mut store = read_file(&path);
    for name in ["EU07-424", "SM42-001", "loco with spaces"] {
        assert_eq!(store.updated(name), Some(TODAY));
    }
    assert_eq!(store.updated("EU07-425"), None);
    store.record("EU07-424", &run(1000.0, 1000.0), TODAY);
    save_all(&mut store, &path, TODAY);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("# updated 2026-11-21\n"));
    let after = read_on(&text, days_on(10));
    assert_eq!(after.len(), 3);
    assert!(near(after.find("EU07-424").unwrap(), 1001.0));
    assert_eq!(after.updated("SM42-001"), Some(TODAY));
}

#[test]
fn the_day_of_an_update_is_written_and_read_back() {
    let mut store = Store::default();
    store.record("EU07-424", &run(1000.0, 1000.0), days_ago(10));
    store.record("loco with spaces", &run(42.0, 500.0), TODAY);
    store.record("SM42-001", &guessed_run(20_000.0, 1000.0), days_ago(10));
    store.record("ET22-001", &run(5.0, 1000.0), days_ago(400));
    let text = store.write();
    assert!(
        text.ends_with(
            "# updated 2025-10-17\n6.0000 ET22-001\n\
             # updated 2026-11-11\n1001.0000 EU07-424\n~20001.0000 SM42-001\n\
             # updated 2026-11-21\n42.5000 loco with spaces\n"
        ),
        "{text}"
    );
    let back = read(&text);
    assert_eq!(back.updated("EU07-424"), Some(days_ago(10)));
    assert_eq!(back.updated("ET22-001"), Some(days_ago(400)));
    assert!(back.is_guessed("SM42-001"));
    assert_eq!(back.write(), text);
}

#[test]
fn a_malformed_stamp_does_not_make_a_state_expire() {
    let store = read(
        "# updated 2099-01-01\n1 future\n# updated 2025-01-01\n2 dated\n# a comment between\n3 after a comment\n\
         # updated nonsense\n4 malformed\n# updated 2026-02-30\n5 no such day\n# updated 2025-1-01\n6 short\n\
         # updated 2025-01-01 \r\n7 trailing space\n#updated 2024-01-01\n8 not a stamp\n",
    );
    let newyear = Day::of(2025, 1, 1);
    assert_eq!(store.len(), 8);
    assert_eq!(store.updated("future"), Day::of(2099, 1, 1));
    for (name, day) in [
        ("dated", newyear),
        ("after a comment", newyear),
        ("malformed", Some(TODAY)),
        ("no such day", Some(TODAY)),
        ("short", Some(TODAY)),
        ("trailing space", newyear),
        ("not a stamp", newyear),
    ] {
        assert_eq!(store.updated(name), day, "{name}");
    }
}

#[test]
fn a_state_left_as_it_was_keeps_its_day() {
    let mut store = read("# updated 2026-08-13\n300 known\n");
    store.record("known", &begun(300.0), TODAY);
    assert_eq!(store.updated("known"), Some(days_ago(100)));
    store.record("known", &run(300.0, 1000.0), TODAY);
    assert_eq!(store.updated("known"), Some(TODAY));

    let other = read("# updated 2026-11-01\n100 known\n# updated 2026-11-20\n200 other\n");
    let mut mine = read("# updated 2026-11-10\n150 known\n# updated 2026-11-15\n250 other\n");
    mine.merge(&other);
    assert_eq!(
        (mine.find("known"), mine.updated("known")),
        (Some(150.0), Some(days_ago(11)))
    );
    assert_eq!(
        (mine.find("other"), mine.updated("other")),
        (Some(250.0), Some(days_ago(1)))
    );
    mine.merge(&read("# updated 2026-11-01\n500 known\n"));
    assert_eq!(
        (mine.find("known"), mine.updated("known")),
        (Some(500.0), Some(days_ago(11)))
    );
}

#[test]
fn a_save_drops_the_states_not_updated_for_a_year() {
    let (_folder, path) = folder();
    fs::write(&path, "# updated 2025-11-20\n100 over a year\n# updated 2025-11-21\n200 a year\n# updated 2026-11-21\n300 fresh\n").unwrap();
    let mut store = read_file(&path);
    // another simulation saved meanwhile, with a state as old
    fs::write(
        &path,
        "# updated 2025-11-20\n100 over a year\n# updated 2025-11-21\n200 a year\n\
         # updated 2025-06-01\n5 old of another\n# updated 2026-11-21\n300 fresh\n6 fresh of another\n",
    )
    .unwrap();
    store.record("run today", &run(70.0, 1000.0), TODAY);
    assert_eq!(save_all(&mut store, &path, TODAY).expired, 2);
    let saved = read_file(&path);
    assert_eq!(saved.len(), 4);
    assert_eq!(saved.find("over a year"), None);
    assert_eq!(saved.find("old of another"), None);
    assert_eq!(saved.updated("a year"), Some(days_ago(365)));
    assert_eq!(saved.find("fresh of another"), Some(6.0));
    assert_eq!(store.len(), 4);

    // the session goes on the next day: counted from the day the file had when the session read it
    let tomorrow = days_on(1);
    store.record("run today", &run(71.0, 1000.0), tomorrow);
    save_all(&mut store, &path, tomorrow);
    let mut next = read_on(&fs::read_to_string(&path).unwrap(), tomorrow);
    assert!(next.find("a year").is_some());
    next.record("run today", &run(72.0, 1000.0), tomorrow);
    save_all(&mut next, &path, tomorrow);
    let later = read_on(&fs::read_to_string(&path).unwrap(), tomorrow);
    assert_eq!(later.len(), 3);
    assert_eq!(later.find("a year"), None);
}

#[test]
fn a_wrong_clock_does_not_drop_states() {
    let text = "# updated 2025-12-01\n100 a year ago\n# updated 2026-11-11\n200 driven\n# updated 2026-11-21\n300 fresh\n";
    let (_folder, path) = folder();
    // a dead battery of the clock
    fs::write(&path, text).unwrap();
    let then = Day::of(2000, 1, 1).unwrap();
    let mut back = read_on(text, then);
    back.record("driven", &run(200.0, 1000.0), then);
    assert_eq!(back.updated("driven"), Some(days_ago(10)));
    save_all(&mut back, &path, then);
    let written = fs::read_to_string(&path).unwrap();
    assert!(!written.contains("# updated 2000-01-01"));
    assert_eq!(read(&written).len(), 3);

    // two years ahead
    fs::write(&path, text).unwrap();
    let mut ahead = read_on(text, days_on(730));
    for km in [200.0, 201.0] {
        ahead.record("driven", &run(km, 1000.0), days_on(730));
        save_all(&mut ahead, &path, days_on(730));
    }
    let mut right = read_on(&fs::read_to_string(&path).unwrap(), days_on(1));
    assert_eq!(right.updated("driven"), Some(days_on(730)));
    right.record("fresh", &run(300.0, 1000.0), days_on(1));
    save_all(&mut right, &path, days_on(1));
    let after = read_file(&path);
    assert_eq!(after.len(), 3);
    assert_eq!(after.updated("a year ago"), Some(days_ago(355)));
}

#[test]
fn a_player_back_after_a_break_keeps_the_states_in_that_session() {
    let (_folder, path) = folder();
    fs::write(
        &path,
        "# updated 2024-05-19\n10 too old\n# updated 2025-01-31\n20 older\n# updated 2025-07-09\n30 last run\n40 not run since\n",
    )
    .unwrap();
    let mut back = read_file(&path);
    back.record("last run", &run(30.0, 1000.0), TODAY);
    save_all(&mut back, &path, TODAY);
    let first = read_file(&path);
    assert_eq!(first.find("too old"), None);
    assert!(first.find("older").is_some() && first.find("not run since").is_some());
    let mut next = read_on(&fs::read_to_string(&path).unwrap(), days_on(1));
    next.record("last run", &run(31.0, 1000.0), days_on(1));
    save_all(&mut next, &path, days_on(1));
    assert_eq!(read_file(&path).len(), 1);
}

#[test]
fn a_period_of_zero_keeps_every_state() {
    let text = "# updated 2000-01-01\n1 long ago\n# updated 2026-10-21\n2 a month ago\n# updated 2026-11-21\n3 fresh\n";
    for (period, dropped) in [(0, 0), (-5, 0), (30, 2)] {
        let mut store = read(text);
        assert_eq!(store.expire(TODAY, period), dropped);
        assert_eq!(store.len(), 3 - dropped);
    }
}

#[test]
fn a_save_that_fails_drops_nothing_and_names_the_file() {
    let (_folder, path) = folder();
    fs::write(
        &path,
        "# updated 2025-01-01\n1 long ago\n# updated 2026-11-21\n2 fresh\n",
    )
    .unwrap();
    let mut store = read_file(&path);
    store.record("fresh", &run(2.0, 1000.0), TODAY);
    let aside = path.with_file_name(format!("eu07_odometers.txt.{}.tmp", std::process::id()));
    fs::create_dir_all(aside.join("blocked")).unwrap();
    for _ in 0..2 {
        let error = save(&mut store, &path, TODAY, EXPIRY).unwrap_err().to_string();
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(!error.contains(&aside.display().to_string()), "{error}");
    }
    assert!(store.is_modified());
    assert!(read_file(&path).find("long ago").is_some());
    fs::remove_dir_all(&aside).unwrap();
    assert!(save_all(&mut store, &path, TODAY).written);
    assert_eq!(read_file(&path).find("long ago"), None);
    assert_eq!(save_all(&mut store, &path, TODAY).expired, 0);
}

proptest::proptest! {
    #[test]
    fn garbage_gives_a_store_which_writes_what_it_reads(text in "[-~0-9a-z .#\t\r\nupdate]{0,300}") {
        let store = read(&text);
        let written = store.write();
        proptest::prop_assert_eq!(read(&written).write(), written);
    }
}

#[test]
fn both_cabs_of_a_unit_nothing_is_known_about_start_from_the_same_state() {
    let start = |vehicle| starting_state(&Store::default(), vehicle, None).km;
    for (one, other) in [
        ("EN76-022a", "EN76-022d"),
        ("EN57-001ra", "EN57-001rb"),
        ("EN57-2062RA'21", "EN57-2062RB'21"),
        ("EN57-082'11RA", "EN57-082'11RB"),
    ] {
        assert_eq!(start(one), start(other));
    }
    // other units have states of their own
    assert_ne!(start("EN76-022a"), start("EN76-023a"));
    for (vehicle, unit) in [
        ("EN76-022a", "EN76-022"),
        ("EN57-1051RA", "EN57-1051"),
        ("EN57-2062RA'21", "EN57-2062'21"),
        ("EN57-082'11S", "EN57-082'11"),
        ("36WEa-008c", "36WEa-008"),
        ("SM42-001", "SM42-001"),
        ("EN57-2062'21", "EN57-2062'21"),
        ("loco", "loco"),
        ("wagon_a", "wagon_a"),
        ("a", "a"),
        ("", ""),
        ("'21", "'21"),
        ("ra'21", "ra'21"),
        ("12", "12"),
        ("EN57-1abc", "EN57-1abc"),
        ("żółw1a", "żółw1"),
    ] {
        assert_eq!(unit_name(vehicle), unit);
    }
}

#[test]
fn a_saved_state_counted_from_the_whole_name_of_the_car_keeps_its_distance_run() {
    // the made up states of the names, as every build before gave them
    for (vehicle, made_up) in [
        ("EN76-022a", 375_849.0),
        ("EN76-022d", 300_482.0),
        ("EN57-001ra", 232_917.0),
        ("EN57-001rb", 308_284.0),
    ] {
        // saved by such a build, and by this one: 12.5 km run either way
        for from in [made_up, guessed_state(vehicle)] {
            let store = read(&format!("~{} {vehicle}\n", from + 12.5));
            let state = starting_state(&store, vehicle, None);
            assert_eq!(state.source, OdometerSource::Guessed);
            assert!((state.km - from - 12.5).abs() < 1e-6 && (state.guess - from).abs() < 1e-6);
        }
    }
}

#[test]
fn a_name_with_a_path_in_it_has_no_file_of_the_screens() {
    for name in ["../SM42-001", "a\\b", "c:x", "x\0y"] {
        let files = legacy_files(name);
        assert_eq!((files.in_vehicle_folder, files.in_scripts), (None, None));
    }
}
