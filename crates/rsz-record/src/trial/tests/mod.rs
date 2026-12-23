// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_test_mode.cpp

mod cases;
mod checks;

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
        "test.noassets yes test.timeout soon test.wrong 5 test.standstill",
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
            SettingFault::UnknownKey("test.wrong".to_owned()),
            SettingFault::BadValue {
                key: "test.standstill".to_owned(),
                found: String::new()
            },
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
