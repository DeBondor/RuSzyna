// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_test_mode.cpp

use std::collections::BTreeMap;

use proptest::prelude::*;
use rsz_core::glam::{DVec3, Vec3};
use rsz_dynamics::derailment::{Notice, Reason};

use super::*;
use crate::blackbox::{
    Coupling, CouplingFlags, DerailCause, DerailPhase, Derailment, Driver, End, Look, Record, Recording,
    Track, TrackKind, Vehicle, VehicleNo, VehicleState,
};
use crate::tape::TapeRow;

fn frame(at_rest: bool, reported: Option<f64>) -> Frame<'static> {
    Frame {
        delta: 0.03,
        reported,
        reason: "",
        at_rest,
    }
}

/// Runs until the end, or for so many seconds.
fn run(judge: &mut Judge, settings: &TestSettings, seconds: f64, frame: Frame<'_>) -> Option<TestResult> {
    while judge.time() < seconds {
        if let Some(verdict) = judge.frame(&frame, settings) {
            return Some(verdict.result);
        }
    }
    None
}

fn near(one: f64, other: f64) -> bool {
    (one - other).abs() <= 0.1
}

#[test]
fn the_codes_are_public() {
    let codes = TestResult::ALL.map(TestResult::exit_code);
    assert_eq!(codes, [0, 10, 11, 12, 13, 14, 15]);
    for result in TestResult::ALL {
        assert_eq!(TestResult::from_exit_code(result.exit_code()), Some(result));
    }
    assert_eq!(TestResult::from_exit_code(1), None);
    assert_eq!(TestResult::SignalPassedAtDanger.name(), "signal passed at danger");
}

#[test]
fn seconds_of_a_command_line() {
    assert_eq!(
        ["240", "0.5", "0"].map(parse_seconds),
        [Some(240.0), Some(0.5), Some(0.0)]
    );
    for bad in ["", "-1", "60s", "abc", "inf", "nan", "+5", " 5"] {
        assert_eq!(parse_seconds(bad), None, "{bad}");
    }
}

fn options(arguments: &str) -> Result<TestOptions, String> {
    TestOptions::parse(arguments.split_whitespace()).map_err(|message| message.to_string())
}

#[test]
fn the_command_line() {
    assert_eq!(options("-s td.scn -v ep07-424"), Ok(TestOptions::default()));
    let all = TestOptions {
        enabled: true,
        timeout: Some(240.0),
        wall_timeout: Some(900.0),
        no_assets: false,
    };
    assert_eq!(
        options("--test-wall-timeout 900 -s td.scn --test --test-timeout 240"),
        Ok(all)
    );
    let needs = |option: &str| Err(format!("{option} needs a number of seconds"));
    assert_eq!(
        options("--test -s td.scn --test-timeout 4m"),
        needs("--test-timeout")
    );
    assert_eq!(
        options("--test -s td.scn --test-wall-timeout"),
        needs("--test-wall-timeout")
    );
    assert_eq!(
        options("--test --test-timeout x --test-wall-timeout y"),
        needs("--test-timeout")
    );
    assert_eq!(
        options("-s --test -ini --test-timeout -v --test-wall-timeout -seed --test"),
        Ok(TestOptions::default())
    );
    assert!(options("--snapshot-at 5 --test --test").unwrap().enabled);
    assert!(!options("--snapshot-at 5 --test").unwrap().enabled);
    assert!(options("--test-no-assets -s td.scn --test").unwrap().no_assets);
    assert_eq!(
        options("-s td.scn --test-no-assets"),
        Err("--test-no-assets needs --test".to_owned())
    );
    assert_eq!(
        options("--test-no-assets --test-timeout x"),
        needs("--test-timeout")
    );
}

fn read(settings: &mut TestSettings, text: &str, source: Source) -> Vec<SettingFault> {
    settings.read(text.split_whitespace(), source)
}

#[test]
fn the_settings_of_a_scenery() {
    let mut settings = TestSettings::default();
    let text = "skyenabled no Test.Timeout 600 test.wall_timeout 900 test.standstill -5 test.pass_on_standstill yes \
                test.fail_if_stop_overran no test.no_movement_before_pass 0 test.fail_on_derailment 1 \
                test.vehicle EP07-424 test.vehicle ep07-424 test.vehicle test.other test.step 0.05 friction 0.3";
    assert_eq!(read(&mut settings, text, Source::Scenery), []);
    assert_eq!(
        (settings.timeout, settings.wall_timeout, settings.standstill),
        (600.0, Some(900.0), 0.0)
    );
    let switches = (
        settings.pass_on_standstill,
        settings.fail_if_stop_overran,
        settings.no_movement_before_pass,
        settings.fail_on_derailment,
    );
    assert_eq!(switches, (true, false, false, true));
    assert_eq!(
        (settings.vehicles.join(","), settings.frame_step()),
        ("ep07-424,test.other".to_owned(), 0.05)
    );

    // what the scenery can't change, what is wrong, and what isn't known
    let faults = read(
        &mut settings,
        "test.noassets yes test.timeout soon test.standstill test.wrong 5",
        Source::Scenery,
    );
    assert_eq!(
        faults,
        [
            SettingFault::NotFromScenery("test.noassets".to_owned()),
            SettingFault::BadValue {
                key: "test.timeout".to_owned(),
                found: "soon".to_owned()
            },
            SettingFault::BadValue {
                key: "test.standstill".to_owned(),
                found: String::new()
            },
            SettingFault::UnknownKey("test.wrong".to_owned()),
        ]
    );
    assert_eq!((settings.no_assets, settings.timeout), (false, 600.0));
    assert_eq!(
        read(
            &mut settings,
            "test.noassets yes test.roadtraffic yes",
            Source::Settings
        ),
        []
    );
    assert!(settings.no_assets && settings.road_traffic);

    // the command line wins
    settings.apply(&options("--test --test-timeout 60 --test-wall-timeout 70").unwrap());
    read(
        &mut settings,
        "test.timeout 5000 test.wall_timeout 6000",
        Source::Scenery,
    );
    assert_eq!((settings.timeout, settings.wall_timeout), (60.0, Some(70.0)));
}

#[test]
fn the_length_of_a_frame_and_the_limit_in_real_time() {
    let step = |step| {
        TestSettings {
            step,
            ..TestSettings::default()
        }
        .frame_step()
    };
    assert_eq!(
        [0.0, -1.0, 0.05, 0.1, 0.001, 1.0].map(step),
        [0.03, 0.03, 0.05, 0.1, 0.01, 0.2]
    );
    assert_eq!(wall_clock_limit(Some(120.0), 3600.0), 120.0);
    assert_eq!(wall_clock_limit(Some(0.0), 3600.0), 0.0);
    assert_eq!(wall_clock_limit(None, 240.0), 840.0);
    assert_eq!(TestSettings::default().wall_clock_limit(), 4200.0);
    assert_eq!(wall_clock_limit(None, 0.0), 0.0);
    assert_eq!(wall_clock_limit(Some(300.0), 0.0), 300.0);
}

#[test]
fn the_end_conditions() {
    let settings = TestSettings::default();
    let mut judge = Judge::new();
    assert_eq!(judge.frame(&frame(false, None), &settings), None);
    assert_eq!(judge.time(), 0.03);
    // a cell nobody wrote to, and a number which means nothing
    judge.frame(&frame(false, Some(-1.0)), &settings);
    judge.frame(&frame(false, Some(2.0)), &settings);
    assert!(judge.verdict().is_none() && !judge.pass_requested());

    let verdict = judge
        .frame(
            &Frame {
                reason: "wrong_track",
                ..frame(false, Some(0.0))
            },
            &settings,
        )
        .unwrap();
    assert_eq!(
        (verdict.result, verdict.reason.as_str()),
        (TestResult::Fail, "__test.result set to 0 (wrong_track)")
    );
    // the first end is the one which counts
    assert!(!judge.end(Verdict {
        result: TestResult::Pass,
        reason: String::new()
    }));
    assert_eq!(judge.exit_code(), 10);
    assert_eq!(
        judge.line().unwrap(),
        "test: fail (exit code 10) after 0.1 s of simulation time: __test.result set to 0 (wrong_track)"
    );
}

#[test]
fn a_pass_waits_for_the_trains() {
    let mut settings = TestSettings::default();
    let mut judge = Judge::new();
    judge.frame(&frame(false, Some(1.0)), &settings);
    assert!(judge.pass_requested());
    assert_eq!(run(&mut judge, &settings, 30.0, frame(false, Some(1.0))), None);
    let stopped = judge.time();
    // it stays requested when the cell changes back
    assert_eq!(
        run(&mut judge, &settings, 60.0, frame(true, Some(-1.0))),
        Some(TestResult::Pass)
    );
    assert!(near(judge.time() - stopped, 1.0));

    settings.no_movement_before_pass = false;
    let mut judge = Judge::new();
    let verdict = judge
        .frame(
            &Frame {
                reason: "reached_the_stop",
                ..frame(false, Some(1.0))
            },
            &settings,
        )
        .unwrap();
    assert_eq!(verdict.reason, "__test.result set to 1 (reached_the_stop)");
}

#[test]
fn standing_and_the_time() {
    let mut settings = TestSettings {
        standstill: 120.0,
        ..TestSettings::default()
    };
    let mut judge = Judge::new();
    assert_eq!(run(&mut judge, &settings, 100.0, frame(true, None)), None);
    // a move starts it over
    judge.frame(&frame(false, None), &settings);
    assert_eq!(
        run(&mut judge, &settings, 1000.0, frame(true, None)),
        Some(TestResult::Standstill)
    );
    assert!(near(judge.time(), 220.0), "{}", judge.time());

    settings.pass_on_standstill = true;
    assert_eq!(
        run(&mut Judge::new(), &settings, 1000.0, frame(true, None)),
        Some(TestResult::Pass)
    );
    (settings.standstill, settings.timeout) = (0.0, 0.0);
    assert_eq!(run(&mut Judge::new(), &settings, 5000.0, frame(true, None)), None);

    settings.timeout = 240.0;
    let mut judge = Judge::new();
    assert_eq!(
        run(&mut judge, &settings, 1000.0, frame(false, None)),
        Some(TestResult::Timeout)
    );
    assert_eq!(judge.verdict().unwrap().reason, "no result after 240 s");
    assert!(near(judge.time(), 240.0));
    // a result in the last frame wins over the time
    settings.timeout = 0.03;
    assert_eq!(
        run(&mut Judge::new(), &settings, 1.0, frame(false, Some(0.0))),
        Some(TestResult::Fail)
    );
}

fn notice(vehicle: &str, reason: Reason, velocity: f64) -> Notice {
    Notice {
        vehicle: vehicle.to_owned(),
        reason,
        track: "tdo_n222".to_owned(),
        velocity,
    }
}

#[test]
fn a_derailment() {
    let mut settings = TestSettings::default();
    let first = notice("autotest_x", Reason::Buckle, 46.0);
    let second = notice("autotest_x_w1", Reason::PulledOff, 31.0);
    let mut judge = Judge::new();
    assert_eq!(
        judge.derailed(&second, false, &settings),
        None,
        "of another train"
    );
    judge.derailed(&first, true, &settings);
    judge.derailed(&second, true, &settings);
    judge.derailed(&second, true, &settings);
    assert_eq!(
        run(&mut judge, &settings, 4000.0, frame(false, None)),
        Some(TestResult::Timeout)
    );
    let line = judge.line().unwrap();
    let reason = line.split("simulation time: ").nth(1).unwrap();
    assert_eq!(
        reason,
        "no result after 3600 s [derailed: autotest_x derailed (buckle) on track tdo_n222 at 46 km/h, and 2 more]"
    );
    settings.fail_on_derailment = true;
    let mut judge = Judge::new();
    assert_eq!(judge.derailed(&first, false, &settings), None);
    let verdict = judge.derailed(&first, true, &settings).unwrap();
    assert_eq!(
        (verdict.result, verdict.reason.clone()),
        (TestResult::Derailment, first.describe())
    );
}

#[test]
fn other_ends() {
    let mut settings = TestSettings::default();
    let mut judge = Judge::new();
    let verdict = judge.signal_passed_at_danger("loco", "a_sem", &settings).unwrap();
    assert_eq!(verdict.reason, "loco passed signal a_sem at danger");
    settings.fail_if_stop_overran = false;
    assert_eq!(
        Judge::new().signal_passed_at_danger("loco", "a_sem", &settings),
        None
    );

    let mut judge = Judge::new();
    assert_eq!(judge.wall_clock(99.0, 100.0), None);
    assert_eq!(judge.wall_clock(1e9, 0.0), None);
    assert_eq!(judge.exit_code(), 14, "a run which didn't end is an error");
    assert_eq!(
        judge.wall_clock(100.0, 100.0).unwrap().result,
        TestResult::Timeout
    );

    settings.vehicles = vec!["loco".to_owned(), "gone".to_owned()];
    let judge = |count| {
        Judge::begin(&settings, count, |name| name == "loco")
            .verdict()
            .map(|verdict| verdict.reason.clone())
    };
    assert_eq!(judge(0).unwrap(), "the scenery has no vehicles");
    assert_eq!(
        judge(3).unwrap(),
        "the scenery has no vehicle gone (test.vehicle)"
    );
}

// ---------------------------------------------------------------- cases

const SCENERY: &str = "\
time 8:00 0 0 endtime
node -1 0 t1 track normal 100 1.435 0.15 25 20 0 flat vis
 endtrack
node -1 0 t2 track normal 100 1.435 0.25 25 20 0 flat vis
endtrack
trainset none t1 0 0 // of the scenery
node -1 0 old dynamic a b c 0 headdriver 0 enddynamic
endtrainset
FirstInit
trainset none t2 0 0 endtrainset
";

fn game(path: &str) -> Option<String> {
    Some(match path {
        "scenery/line.scn" => SCENERY.to_owned(),
        "dynamic/made/fox.fiz" => "Mass=80 Mass=80".to_owned(),
        "dynamic/made/fox.mmd" => "models: (p2).t3d".to_owned(),
        "models/house/a.t3d" => "Parent: none".to_owned(),
        _ => return None,
    })
}

#[test]
fn the_scenery_of_a_case() {
    let case = r#"{
        "description": "x", "base_scenery": "line.scn", "time": "10:34", "track_friction": 0.03,
        "track_events": { "t1": "event0 a", "t2": ["event0 b", "event1 c"] },
        "test_config": ["test.timeout 90"], "fragment": "f.scn", "timetable": "t.txt",
        "vars": { "consist": ["one {{vehicle}}", "two {{variant_v}}"], "speed": 5 },
        "vehicle_variants": [{ "name": "v", "from": "made/fox", "replace": [["Mass=80", "Mass=90"]] }],
        "file_variants": [{ "name": "h", "from": "models/house/a.t3d", "replace": [["none", "$x"]] }]
    }"#;
    let fragment = "event e {{speed}} {{file_h}} {{timetable}}\ntrainset x\n{{consist}}\nendtrainset\n";
    let beside = CaseFiles {
        fragment: Some(fragment),
        timetable: Some("rows"),
    };
    let case = Case::parse(case).unwrap();
    let CaseScenery { scenery, files } = case.scenery("c", &game, beside).unwrap();
    assert_eq!(scenery, "autotest_c.scn");
    let expected = "\
time 10:34 0 0 endtime
node -1 0 t1 track normal 100 1.435 0.03 25 20 0 flat vis
event0 a
 endtrack
node -1 0 t2 track normal 100 1.435 0.03 25 20 0 flat vis
event0 b
event1 c
endtrack

// ---- autotest: c ----
config
test.vehicle autotest_c
test.timeout 90
endconfig
event e 5 house\\autotest_c_h.t3d autotest_c

FirstInit

// ---- autotest: c ----
trainset x
one autotest_c
two autotest_c_v
endtrainset

";
    assert_eq!(files["scenery/autotest_c.scn"], expected);
    let others: Vec<_> = files
        .iter()
        .filter(|(path, _)| !path.ends_with(".scn"))
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    assert_eq!(
        others,
        [
            ("dynamic/made/autotest_c_v.fiz", "Mass=90 Mass=90"),
            ("dynamic/made/autotest_c_v.mmd", "models: fox.t3d"),
            ("models/house/autotest_c_h.t3d", "Parent: $x"),
            ("scenery/autotest_c.txt", "rows"),
        ]
    );
}

#[test]
fn cases_which_cant_be() {
    let make = |json: &str| {
        let case = Case::parse(json).map_err(|fault| fault.to_string())?;
        case.scenery("c", &game, CaseFiles::default())
            .map_err(|fault| fault.to_string())
    };
    let error = |json: &str| make(json).unwrap_err();
    assert!(error(r#"{"base_scenery":"line.scn","replace":[["nowhere","x"]]}"#).contains("nowhere"));
    assert!(error(r#"{"base_scenery":"line.scn","track_events":{"t9":"a"}}"#).contains("no track t9"));
    assert!(error(r#"{"base_scenery":"../../secret"}"#).contains("leads out"));
    assert!(error(r#"{"base_scenery":"other.scn"}"#).contains("other.scn"));
    assert!(error(r#"{"base_scenery":"line.scn","wrong":1}"#).contains("wrong"));
    assert!(
        error(r#"{"base_scenery":"line.scn","checks":[{"type":"log_lacks","pattern":"("}]}"#)
            .contains("read")
    );
    assert!(
        error(r#"{"base_scenery":"line.scn","physicslog":false,"checks":[{"type":"slips"}]}"#)
            .contains("slips")
    );
    let beside = CaseFiles {
        fragment: Some("{{nothing}}"),
        timetable: None,
    };
    let case = Case::parse(r#"{"base_scenery":"line.scn","fragment":"f"}"#).unwrap();
    assert!(
        case.scenery("c", &game, beside)
            .unwrap_err()
            .to_string()
            .contains("{{nothing}}")
    );
    // the trains of the scenery stay for a case on one of them
    let mission = make(r#"{"base_scenery":"line.scn","strip_trainsets":false,"vehicle":"old"}"#).unwrap();
    assert!(mission.files["scenery/autotest_c.scn"].contains("test.vehicle old"));
    assert!(mission.files["scenery/autotest_c.scn"].contains("0 old dynamic"));
}

fn case(rest: &str) -> Case {
    Case::parse(&format!(r#"{{"base_scenery":"line.scn"{rest}}}"#)).unwrap()
}

#[test]
fn how_a_run_was_to_end() {
    let status = |rest: &str, code: i32, line: &str| {
        let end = RunEnd {
            exit_code: Some(code),
            line,
            errors: 1,
        };
        case(rest).judge("c", &end, &Evidence::default()).status
    };
    assert_eq!(status("", 0, ""), Status::Pass);
    assert_eq!(status("", 13, ""), Status::Fail);
    assert_eq!(status(r#","duration":60"#, 12, "test: timeout ..."), Status::Pass);
    let hung = "test: timeout (exit code 12) after 1.0 s of simulation time: still running after 60 s of real time (test.wall_timeout)";
    assert_eq!(status(r#","duration":60"#, 12, hung), Status::Fail);
    assert_eq!(status(r#","expect":"wall_timeout""#, 12, hung), Status::Pass);
    assert_eq!(status(r#","xfail":"known""#, 13, ""), Status::ExpectedFailure);
    assert_eq!(status(r#","xfail":"known""#, 0, ""), Status::UnexpectedPass);
    assert_eq!(status(r#","fail_on_errors":true"#, 0, ""), Status::Fail);
    assert!(Status::ExpectedFailure.is_good() && !Status::UnexpectedPass.is_good());
    let crash = case("").judge("c", &RunEnd::default(), &Evidence::default());
    assert_eq!(crash.status, Status::Fail);
}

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
        _ = case.scenery("c", &game, CaseFiles { fragment: Some(&text), timetable: None });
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
        let files = CaseFiles {
            fragment: fragment.as_deref(),
            timetable: timetable.as_deref(),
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
