// SPDX-License-Identifier: MPL-2.0

use super::cases::case;
use super::*;

// ---------------------------------------------------------------- checks of the log of a vehicle

/// Speeds by the second, ten rows each, with straight lines between them.
fn tape(speeds: &[f64]) -> Vec<TapeRow> {
    let mut rows = Vec::new();
    for (second, pair) in speeds.windows(2).enumerate() {
        for tenth in 0..10 {
            let share = f64::from(tenth) / 10.0;
            let speed = pair[0] + (pair[1] - pair[0]) * share;
            rows.push(TapeRow {
                time: second as f64 + share,
                wheel_speed_kmh: speed.abs(),
                vehicle_speed_kmh: Some(speed),
                ..TapeRow::default()
            });
        }
    }
    rows
}

fn check(rows: &[TapeRow], json: &str) -> bool {
    let check: Check = serde_json::from_str(json).unwrap_or_else(|error| panic!("{json}: {error}"));
    check
        .judge(
            &Evidence {
                rows,
                ..Evidence::default()
            },
            "loco",
        )
        .passed
}

#[test]
fn checks_of_speeds() {
    // 36 km/h after 10 s, 20 s so, at rest after 40 s, then 10 s more
    let mut speeds: Vec<f64> = (0..=10).map(|second| f64::from(second) * 3.6).collect();
    speeds.extend([36.0; 20]);
    speeds.extend((0..=10).rev().map(|second| f64::from(second) * 3.6));
    speeds.extend([0.0; 10]);
    let mut rows = tape(&speeds);
    for (json, passes) in [
        (r#"{"type":"starts","min_speed":20,"within":6}"#, true),
        (r#"{"type":"starts","min_speed":20,"within":5}"#, false),
        (
            r#"{"type":"starts","min_speed":20,"within":6,"after":5.9}"#,
            false,
        ),
        (r#"{"type":"max_speed","limit":36}"#, true),
        (r#"{"type":"max_speed","limit":30,"tolerance":5}"#, false),
        (r#"{"type":"max_speed","limit":20,"until_distance":10}"#, true),
        (
            r#"{"type":"max_speed","limit":20,"from_distance":10,"until_distance":40}"#,
            false,
        ),
        (r#"{"type":"max_speed","limit":99,"until_distance":400}"#, false),
        (r#"{"type":"max_speed","limit":99,"from_distance":400}"#, false),
        (r#"{"type":"distance","min":309,"max":312}"#, true),
        (r#"{"type":"distance","max":300}"#, false),
        (
            r#"{"type":"stops","moving_speed":20,"stop_speed":0.5,"hold":5,"min_distance":305,"max_distance":315}"#,
            true,
        ),
        (
            r#"{"type":"stops","moving_speed":20,"stop_speed":0.5,"hold":5,"max_distance":300}"#,
            false,
        ),
        (
            r#"{"type":"stops","moving_speed":20,"stop_speed":0.5,"hold":15}"#,
            false,
        ),
        (
            r#"{"type":"stops","moving_speed":20,"stop_speed":0.5,"hold":5,"max_time":40}"#,
            false,
        ),
        (
            r#"{"type":"stops","moving_speed":20,"stop_speed":0.5,"hold":5,"nth":2}"#,
            false,
        ),
        (
            r#"{"type":"stops","moving_speed":50,"stop_speed":0.5,"hold":5}"#,
            false,
        ),
        (
            r#"{"type":"stays_stopped","moving_speed":20,"stop_speed":0.5}"#,
            true,
        ),
        (
            r#"{"type":"holds_still","moving_speed":20,"stop_speed":0.01,"max_distance":0.01}"#,
            true,
        ),
        (r#"{"type":"ends_moving","min_speed":5}"#, false),
        (r#"{"type":"slips"}"#, false),
        (
            r#"{"type":"slip_clears","moving_speed":20,"stop_speed":0.5,"within":2}"#,
            true,
        ),
        (
            r#"{"type":"keeps_moving","moving_speed":20,"min_speed":30,"from_distance":60,"until_distance":240}"#,
            true,
        ),
        (
            r#"{"type":"keeps_moving","moving_speed":20,"min_speed":30,"until_distance":300}"#,
            false,
        ),
        (
            r#"{"type":"keeps_moving","moving_speed":20,"min_speed":0,"until_distance":400}"#,
            false,
        ),
        (r#"{"type":"brakes","min_pressure":1}"#, false),
    ] {
        assert_eq!(check(&rows, json), passes, "{json}");
        assert!(!check(&[], json), "nothing passes without a log: {json}");
    }
    // the wheels slip after the stop, and the vehicle slides on
    for row in rows.iter_mut().filter(|row| row.time > 45.0) {
        row.wheel_slip = true;
        row.vehicle_speed_kmh = Some(-1.0);
    }
    assert!(!check(
        &rows,
        r#"{"type":"slip_clears","moving_speed":20,"stop_speed":0.5,"within":2}"#
    ));
    assert!(!check(
        &rows,
        r#"{"type":"holds_still","moving_speed":20,"stop_speed":0.01,"max_distance":0.5}"#
    ));
    assert!(
        check(&rows, r#"{"type":"slips","within":46}"#) && !check(&rows, r#"{"type":"slips","within":44}"#)
    );
    // an old log hasn't got the speed of the vehicle
    rows.iter_mut().for_each(|row| row.vehicle_speed_kmh = None);
    assert!(!check(
        &rows,
        r#"{"type":"holds_still","moving_speed":20,"stop_speed":0.01,"max_distance":9}"#
    ));
    assert!(check(&rows, r#"{"type":"distance","min":309,"max":312}"#));
}

#[test]
fn checks_of_starting_again_and_of_a_second_stop() {
    let rows = tape(&[
        0.0, 30.0, 30.0, 0.0, 0.0, 0.0, -0.9, -0.9, 0.0, 10.0, 30.0, 0.0, 0.0, 0.0,
    ]);
    let again = |rest: &str| {
        check(
            &rows,
            &format!(r#"{{"type":"starts_again","after":4,"min_speed":10,{rest}}}"#),
        )
    };
    assert!(again(r#""within":5.5"#) && !again(r#""within":4"#));
    assert!(again(r#""within":6,"max_rollback":0.6"#) && !again(r#""within":6,"max_rollback":0.4"#));
    assert!(
        !check(
            &rows,
            r#"{"type":"starts_again","after":2,"min_speed":10,"within":9}"#
        ),
        "it moves then"
    );
    let stop = |nth: u32| {
        check(
            &rows,
            &format!(r#"{{"type":"stops","moving_speed":20,"stop_speed":0.5,"hold":1,"nth":{nth}}}"#),
        )
    };
    assert!(stop(1) && stop(2) && !stop(3));
    assert!(!check(
        &rows,
        r#"{"type":"stays_stopped","moving_speed":20,"stop_speed":0.5}"#
    ));
}

#[test]
fn checks_of_forces_and_handles() {
    // 10 m/s: the way is ten times the time
    let mut rows = tape(&[36.0; 31]);
    for row in &mut rows {
        row.traction_force = if row.time < 10.0 { 100_000.0 } else { 0.0 };
        row.main_controller = if row.time < 10.0 { 8 } else { 0 };
        row.train_brake = if row.time > 20.0 { 2.0 } else { 0.0 };
        row.brake_cylinder = if row.time > 20.0 { 1.5 } else { 0.0 };
    }
    for (json, passes) in [
        (
            r#"{"type":"traction","from_distance":0,"to_distance":90,"at_least":99}"#,
            true,
        ),
        (
            r#"{"type":"traction","from_distance":0,"to_distance":150,"reaches":100}"#,
            true,
        ),
        (
            r#"{"type":"traction","from_distance":0,"to_distance":150,"at_least":1}"#,
            false,
        ),
        (
            r#"{"type":"traction","from_distance":110,"to_distance":150,"at_most":0}"#,
            true,
        ),
        (
            r#"{"type":"traction","from_distance":50,"to_distance":150,"at_most":0}"#,
            false,
        ),
        (
            r#"{"type":"traction","from_distance":500,"to_distance":600,"at_most":0}"#,
            false,
        ),
        (
            r#"{"type":"master_controller","from_distance":110,"to_distance":300,"at_most":0}"#,
            true,
        ),
        (
            r#"{"type":"master_controller","from_distance":90,"to_distance":300,"at_most":7}"#,
            false,
        ),
        (
            r#"{"type":"traction_power","max_kw":1001,"min_peak_kw":999}"#,
            true,
        ),
        (r#"{"type":"traction_power","max_kw":999}"#, false),
        (
            r#"{"type":"traction_power","max_kw":2000,"min_peak_kw":1500}"#,
            false,
        ),
        (r#"{"type":"brakes","min_pressure":1.5}"#, true),
        (r#"{"type":"brakes","min_pressure":1.6}"#, false),
        (r#"{"type":"train_brake_alone"}"#, true),
        (r#"{"type":"train_brake_alone","min_applications":2}"#, false),
        (r#"{"type":"ends_moving","min_speed":36}"#, true),
    ] {
        assert_eq!(check(&rows, json), passes, "{json}");
    }
    rows.last_mut().unwrap().local_brake = 0.4;
    assert!(!check(&rows, r#"{"type":"train_brake_alone"}"#));
}

#[test]
fn the_light_of_the_security_system_comes_on_over_a_magnet() {
    let light = r#"{"type":"security_light","min_distance":45,"max_distance":55}"#;
    let mut rows = tape(&[36.0; 12]);
    assert!(!check(&rows, light), "it never came on");
    rows[5].security = true;
    assert!(!check(&rows, light), "only as the cab was taken");
    rows[50].security = true;
    assert!(check(&rows, light));
    rows[30].security = true;
    assert!(!check(&rows, light), "too early");
}

// ---------------------------------------------------------------- checks of the log of the program

const LOG: &str = "\
start
bufferstop: loco hit the buffer stop of Stub (friction) at 12 km/h: rode up, stop deformed 0.10 m, peak 900 kN, slid 3.50 m, absorber 0.00 m, end crushed 0.20 m
derailment: the bodies overlap by up to 0.40 m (a and b) over the last second, 0.30 m now
loco derailed
derailment: the bodies overlap by up to 0.10 m over the last second, 0.02 m now, all at rest
";

#[test]
fn checks_of_a_log() {
    let check = |log: &str, json: &str| {
        let check: Check = serde_json::from_str(json).unwrap();
        check
            .judge(
                &Evidence {
                    log,
                    ..Evidence::default()
                },
                "loco",
            )
            .passed
    };
    for (json, passes) in [
        (r#"{"type":"log_contains","pattern":"^loco \\w+led$"}"#, true),
        (r#"{"type":"log_contains","pattern":"nothing"}"#, false),
        (r#"{"type":"log_lacks","pattern":"nothing"}"#, true),
        (r#"{"type":"log_lacks","pattern":"loco"}"#, false),
        (
            r#"{"type":"log_lacks","pattern":"loco derailed","before":"overlap"}"#,
            true,
        ),
        (
            r#"{"type":"log_lacks","pattern":"nothing","before":"never"}"#,
            false,
        ),
        (
            r#"{"type":"no_overlap","max_transient":0.4,"max_at_rest":0.02}"#,
            true,
        ),
        (
            r#"{"type":"no_overlap","max_transient":0.3,"max_at_rest":0.02}"#,
            false,
        ),
        (
            r#"{"type":"no_overlap","max_transient":0.4,"max_at_rest":0.01}"#,
            false,
        ),
        (
            r#"{"type":"bufferstop","vehicle":"l\\w+","track":"stub","outcome":"rode_up","min_speed":12,"max_slid":3.5}"#,
            true,
        ),
        (r#"{"type":"bufferstop","outcome":"held"}"#, false),
        (r#"{"type":"bufferstop","vehicle":"loc"}"#, false),
        (r#"{"type":"bufferstop","max_peak":800}"#, false),
        (r#"{"type":"bufferstop","min_crushed":0.3}"#, false),
    ] {
        assert_eq!(check(LOG, json), passes, "{json}");
        assert!(!check(" \n", json), "nothing passes without a log: {json}");
    }
}

// ---------------------------------------------------------------- checks of the black box

fn no(number: u32) -> VehicleNo {
    VehicleNo::new(number).unwrap()
}

fn recording(names: &[&str]) -> Recording {
    let mut recording = Recording::default();
    for (number, name) in (1..).zip(names) {
        let vehicle = Vehicle {
            number: no(number),
            name: (*name).to_owned(),
            kind: String::new(),
            train: String::new(),
            length: 15.0,
            width: 3.0,
            category: 1,
        };
        recording.take(vehicle.into());
    }
    recording
}

fn judged(recording: &Recording, json: &str) -> bool {
    let check: Check = serde_json::from_str(json).unwrap_or_else(|error| panic!("{json}: {error}"));
    check
        .judge(
            &Evidence {
                black_box: Some(recording),
                ..Evidence::default()
            },
            "Loco",
        )
        .passed
}

fn coupling(time: f64, vehicle: u32, side: u8, other: Option<u32>, before: Option<u32>) -> Record {
    let flags = |held: Option<u32>| CouplingFlags(if held.is_some() { 3 } else { 0 });
    Coupling {
        time,
        vehicle: no(vehicle),
        side,
        other: other.map(no),
        other_side: 0,
        flags: flags(other),
        previous_flags: flags(before),
        previous_other: before.map(no),
        position: DVec3::ZERO,
    }
    .into()
}

#[test]
fn checks_of_couplings() {
    let mut run = recording(&["loco", "a", "b"]);
    run.take(coupling(0.0, 1, 0, Some(3), None));
    run.take(coupling(5.0, 1, 1, Some(2), None));
    let couples = |run: &Recording, other: &str| {
        judged(
            run,
            &format!(r#"{{"type":"couples","vehicle":"{{{{vehicle}}}}","other":"{other}"}}"#),
        )
    };
    assert!(couples(&run, "A"));
    assert!(!couples(&run, "b"), "coupled from the beginning");
    assert!(!couples(&run, "c"), "not there");
    let parts = r#"{"type":"parts","vehicle":"a","other":"loco","before":8}"#;
    assert!(!judged(&run, parts));
    run.take(coupling(7.0, 1, 1, None, Some(2)));
    assert!(judged(&run, parts) && !couples(&run, "a"));
    assert!(!judged(
        &run,
        r#"{"type":"parts","vehicle":"a","other":"loco","before":6}"#
    ));
    let without: Check = serde_json::from_str(parts).unwrap();
    assert!(!without.judge(&Evidence::default(), "loco").passed);
}

/// The vehicles in one look: number, x, z, speed, driver.
fn look(time: f64, states: &[(u32, f32, f32, f32, Driver)]) -> Record {
    let state = |&(vehicle, x, z, speed_kmh, driver): &(u32, f32, f32, f32, Driver)| VehicleState {
        vehicle: no(vehicle),
        position: Vec3::new(x, 0.0, z),
        heading: 0.0,
        speed_kmh,
        driver,
    };
    Look {
        time,
        keyframe: false,
        vehicles: states.iter().map(state).collect(),
    }
    .into()
}

#[test]
fn checks_of_drivers() {
    let mut run = recording(&["loco"]);
    run.take(look(0.0, &[(1, 0.0, 0.0, -36.0, Driver::Computer)]));
    // 10 m/s to a stand in 50 m: 1 m/s2
    run.take(look(10.0, &[(1, 0.0, 100.0, -36.0, Driver::None)]));
    run.take(look(20.0, &[(1, 0.0, 150.0, 0.0, Driver::None)]));
    run.take(look(80.0, &[(1, 0.0, 150.5, 0.0, Driver::None)]));
    run.take(End { time: 80.0 }.into());
    let changes = |rest: &str| {
        judged(
            &run,
            &format!(r#"{{"type":"driver_changes","vehicle":"loco",{rest}}}"#),
        )
    };
    assert!(changes(r#""to":"none","after":5,"before":15"#));
    assert!(!changes(r#""to":"none","after":11"#) && !changes(r#""to":"none","before":9"#));
    assert!(!changes(r#""to":"ai""#) && !changes(r#""to":"user""#));
    let stops = |rest: &str| {
        judged(
            &run,
            &format!(r#"{{"type":"stops_driverless","vehicle":"loco",{rest}}}"#),
        )
    };
    assert!(stops(
        r#""min_speed":30,"within":10,"min_deceleration":0.9,"max_deceleration":1.1"#
    ));
    for wrong in [
        r#""min_speed":40,"within":10"#,
        r#""min_speed":30,"within":9"#,
        r#""min_speed":30,"within":10,"hold":61"#,
        r#""min_speed":30,"within":10,"max_creep":0.4"#,
        r#""min_speed":30,"within":10,"min_deceleration":1.1"#,
    ] {
        assert!(!stops(wrong), "{wrong}");
    }
    let moves = |direction: &str| {
        judged(
            &run,
            &format!(r#"{{"type":"moves","vehicle":"loco","min_speed":30{direction}}}"#),
        )
    };
    assert!(moves(r#","direction":"rear""#) && !moves(""));
}

#[test]
fn a_vehicle_moved_by_more_than_its_speed_has_jumped() {
    let mut run = recording(&["loco"]);
    for (time, x, z) in [(0.0, 0.0, 0.0), (1.0, 0.0, 10.0), (2.0, 4.0, 20.0)] {
        run.take(look(time, &[(1, x, z, 36.0, Driver::Computer)]));
    }
    let jumps = |rest: &str| {
        judged(
            &run,
            &format!(r#"{{"type":"no_jumps","vehicle":"{{{{vehicle}}}}"{rest}}}"#),
        )
    };
    assert!(jumps(""));
    assert!(!jumps(r#","max_jump":0.5"#), "0.8 m aside");
    run.take(look(3.0, &[(1, 40.0, 30.0, 36.0, Driver::Computer)]));
    assert!(!judged(&run, r#"{"type":"no_jumps","vehicle":"loco"}"#));
}

fn derailment(vehicle: u32, time: f64, phase: DerailPhase, offset: f32, heading: f32) -> Record {
    Derailment {
        time,
        vehicle: no(vehicle),
        phase,
        cause: DerailCause::Overturned,
        position: DVec3::new(3.0, 0.0, 4.0),
        heading: heading.to_radians(),
        speed_kmh: 40.0,
        offset,
        roll: 1.5,
        travelled: 30.0,
        lying: true,
        reason_code: 0,
        track: String::new(),
    }
    .into()
}

#[test]
fn checks_of_derailments() {
    let mut run = recording(&["loco", "a", "b", "c"]);
    let leaves = r#"{"type":"leaves_track","vehicle":"loco","cause":"overturned","min_offset":5,"max_distance":31,"lying":true}"#;
    run.take(derailment(1, 1.0, DerailPhase::Derailed, 0.0, 0.0));
    assert!(!judged(&run, leaves));
    run.take(derailment(1, 1.0, DerailPhase::LeftTrack, 0.0, 0.0));
    assert!(!judged(&run, leaves), "it never came to rest");
    for (vehicle, offset, heading) in [(1, -6.0, 0.0), (2, 4.0, 40.0), (3, -4.0, 180.0), (4, 4.0, 45.0)] {
        run.take(derailment(vehicle, 9.0, DerailPhase::AtRest, offset, heading));
    }
    assert!(judged(&run, leaves));
    for wrong in [
        r#""cause":"collision""#,
        r#""max_offset":5"#,
        r#""min_distance":31"#,
        r#""lying":false"#,
    ] {
        assert!(
            !judged(
                &run,
                &format!(r#"{{"type":"leaves_track","vehicle":"loco",{wrong}}}"#)
            ),
            "{wrong}"
        );
    }
    let at = |most: f64| {
        judged(
            &run,
            &format!(r#"{{"type":"derails_at","vehicle":"loco","point":[0,0],"max_distance":{most}}}"#),
        )
    };
    assert!(at(5.0) && !at(4.9));
    // bends of 40, -40 and 45 degrees: a vehicle turned about doesn't count as a bend
    let folds = |rest: &str| {
        judged(
            &run,
            &format!(
                r#"{{"type":"consist_folds","vehicles":"{{{{vehicle}}}}, a, b, c","min_bend":35{rest}}}"#
            ),
        )
    };
    assert!(folds(r#","min_folds":3,"alternate":true,"both_sides":true"#));
    assert!(!folds(r#","min_folds":4"#));
}

#[test]
fn checks_of_the_way_on_the_tracks() {
    let mut run = recording(&["train_1", "train_2", "other"]);
    let mut track = |number, name: &str, way: Option<u8>, points: &[(f32, f32)]| {
        run.take(
            Track {
                number,
                name: name.to_owned(),
                kind: if way.is_some() {
                    TrackKind::SwitchWay
                } else {
                    TrackKind::Plain
                },
                way: way.unwrap_or(0),
                category: 1,
                points: points.iter().map(|(x, z)| Vec3::new(*x, 0.0, *z)).collect(),
            }
            .into(),
        );
    };
    track(0, "in", None, &[(0.0, 0.0), (0.0, 100.0)]);
    track(1, "points", Some(0), &[(0.0, 100.0), (0.0, 130.0)]);
    track(1, "points", Some(1), &[(0.0, 100.0), (4.0, 130.0)]);
    track(2, "left", None, &[(0.1, 130.1), (0.0, 400.0)]);
    track(3, "right", None, &[(4.0, 130.0), (4.0, 400.0)]);
    run.take(coupling(0.0, 1, 1, Some(2), None));
    let states = |x: f32, z: f32| {
        [
            (1, 0.0, z + 18.0, 40.0, Driver::Computer),
            (2, x, z, 40.0, Driver::Computer),
        ]
    };
    run.take(look(0.0, &states(0.0, 10.0)));
    run.take(look(9.0, &states(0.3, 120.0)));
    let fits = |run: &Recording, rest: &str| {
        judged(
            run,
            &format!(r#"{{"type":"on_track","vehicles":"TRAIN_"{rest}}}"#),
        )
    };
    assert!(fits(&run, ""));
    assert!(!fits(&run, r#","max_offset":0.05"#));
    // the second one went the other way: side by side, but far apart along the tracks
    run.take(look(20.0, &states(4.0, 200.0)));
    assert!(!fits(&run, "") && fits(&run, r#","max_detour":1000"#));
    assert!(fits(&run, r#","exclude":"train_2""#));
    assert!(!judged(&run, r#"{"type":"on_track","vehicles":"nobody"}"#));
    run.take(look(30.0, &[(1, 2.0, 300.0, 40.0, Driver::Computer)]));
    assert!(!fits(&run, r#","max_detour":1000"#), "beside the track");
}

proptest! {
    #[test]
    fn garbage_does_no_harm(text in ".{0,300}", words in proptest::collection::vec("(test\\.[a-z_]{0,12}|[-0-9.a-z]{0,6})", 0..20)) {
        _ = Case::parse(&text);
        _ = TapeRow::parse(&text);
        _ = crate::tape::parse_tape(&text);
        _ = TestOptions::parse(text.split(' '));
        TestSettings::default().read(words.iter().map(String::as_str), Source::Scenery);
        let case = case(r#","track_events":{"t1":"a"},"fragment":"f","vars":{"a":"b"},"track_friction":0.1,"time":"9:00""#);
        let game = |_: &str| Some(format!("{text}\nnode 1 0 t1 track\nendtrack"));
        _ = case.scenery("c", &game, CaseFiles { fragment: Some(&text), ..CaseFiles::default() });
    }
}

/// All cases of the original: they are read, and their sceneries are made from the installation.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_cases_of_the_original() {
    let (Some(cpp), Some(game)) = (
        std::env::var_os("RSZ_CPP_DIR"),
        std::env::var_os("RSZ_MASZYNA_DIR"),
    ) else {
        return;
    };
    let folder = std::path::Path::new(&cpp).join("tests/scenarios/cases");
    let game = std::path::Path::new(&game);
    let text = |path: &std::path::Path| {
        std::fs::read(path)
            .ok()
            .map(|bytes| rsz_text::decode_1250(&bytes).into_owned())
    };
    let (mut cases, mut checks, mut made) = (0, BTreeMap::new(), 0);
    let mut unmade = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap();
        let case = Case::parse(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|fault| panic!("{name}: {fault}"));
        cases += 1;
        for check in &case.checks {
            *checks.entry(check.name()).or_insert(0) += 1;
        }
        let beside = |file: &Option<String>| file.as_ref().and_then(|file| text(&path.with_file_name(file)));
        let (fragment, timetable) = (beside(&case.fragment), beside(&case.timetable));
        let script = beside(&case.script);
        let files = CaseFiles {
            fragment: fragment.as_deref(),
            timetable: timetable.as_deref(),
            script: script.as_deref(),
        };
        match case.scenery(name, &|path| text(&game.join(path)), files) {
            Ok(scenery) => {
                let text = &scenery.files[&format!("scenery/{}", scenery.scenery)];
                assert!(text.contains("test.vehicle") && !text.contains("{{"), "{name}");
                made += 1;
            }
            Err(fault) => unmade.push(format!("{name}: {fault}")),
        }
    }
    println!(
        "{cases} cases, {} checks of {} types, {made} sceneries made",
        checks.values().sum::<i32>(),
        checks.len()
    );
    println!(
        "not made, for the installation is another one:\n{}",
        unmade.join("\n")
    );
    assert!(cases > 100 && made > 100);
}

/// Runs made up by `tests/compare_checks.py` and judged by the runner of the original: the checks here have to agree.
#[test]
#[ignore = "needs the runs of tests/compare_checks.py in RSZ_CHECKS_DIR"]
fn the_same_as_the_original() {
    #[derive(serde::Deserialize)]
    struct Run {
        name: String,
        checks: Vec<Judged>,
    }
    #[derive(serde::Deserialize)]
    struct Judged {
        check: serde_json::Value,
        passed: bool,
        detail: String,
    }
    let Some(folder) = std::env::var_os("RSZ_CHECKS_DIR") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    let runs: Vec<Run> =
        serde_json::from_str(&std::fs::read_to_string(folder.join("runs.json")).unwrap()).unwrap();
    let (mut count, mut others) = (0, Vec::new());
    for run in &runs {
        let text = std::fs::read_to_string(folder.join(format!("{}.dat", run.name))).unwrap();
        let rows = crate::tape::parse_tape(&text);
        let recording = Recording::read(&folder.join(format!("{}.blackbox", run.name))).unwrap();
        let evidence = Evidence {
            rows: &rows,
            log: "",
            black_box: Some(&recording),
        };
        for judged in &run.checks {
            let check: Check = serde_json::from_value(judged.check.clone()).unwrap();
            let found = check.judge(&evidence, "loco");
            count += 1;
            if found.passed != judged.passed {
                let (check, theirs) = (&judged.check, &judged.detail);
                others.push(format!(
                    "run {}: {check}\n  there: {theirs}\n  here:  {}",
                    run.name, found.detail
                ));
            }
        }
    }
    println!(
        "{count} checks of {} runs, {} judged otherwise",
        runs.len(),
        others.len()
    );
    assert!(
        others.is_empty() && count > 0,
        "{}",
        others[..others.len().min(8)].join("\n")
    );
}
