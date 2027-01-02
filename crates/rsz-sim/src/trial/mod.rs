// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationtest.cpp, tests/scenarios/run.py
//! Unattended test mode for scenarios: runs a scenery with `__test.result`, a wall-clock watchdog thread,
//! physics logs, black box and snapshot checks, or runs a suite of case files in parallel within a memory budget.

pub mod ini;
mod logs;
mod run;
mod runner;
mod snapshot;
mod tidings;
pub(crate) mod words;

pub use ini::{ParsedIni, default_test_seed, parse_ini, seed_of};
pub(crate) use run::RESULT_CELL_LAYER;
pub use run::{TrialConfig, TrialOutcome, run_scenery};
pub use runner::{
    CaseRunOptions, CaseRunResult, SuiteOptions, SuiteReport, list_cases, load_case, run_case, run_cases,
};

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use rsz_record::trial::{TestOptions, TestResult};
    use rsz_vfs::{Layer, LayerSource, Vfs};

    use super::*;

    fn testowo_layer() -> Arc<Layer> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("content")
            .join("testowo");
        Arc::new(Layer::scan(LayerSource::installation(&root)).expect("content/testowo exists"))
    }

    #[test]
    fn test_mode_runs_testowo_to_timeout_with_tapes_and_blackbox() {
        let layer = testowo_layer();
        let vfs = Vfs::new(vec![layer]).unwrap();
        let out = tempfile::tempdir().unwrap();
        let outcome = run_scenery(
            vfs,
            &TrialConfig {
                scenery: "testowo_jazda.scn".into(),
                options: TestOptions {
                    enabled: true,
                    timeout: Some(5.0),
                    wall_timeout: Some(60.0),
                    no_assets: true,
                },
                out_dir: Some(out.path().to_owned()),
                ..TrialConfig::default()
            },
        );
        assert_eq!(outcome.verdict.result, TestResult::Timeout, "{}", outcome.line);
        assert_eq!(outcome.exit_code, 12);
        assert!(outcome.log.contains("test: started, testing every vehicle"));
        assert!(outcome.log.contains("test: timeout (exit code 12)"));
        assert!(outcome.blackbox.as_ref().is_some_and(|p| p.exists()));
        let dat = out.path().join("TEK4-007.dat");
        assert!(dat.exists(), "physicslog should be written");
        let rows = rsz_record::tape::parse_tape(&std::fs::read_to_string(&dat).unwrap());
        assert!(rows.len() > 50, "got {} rows", rows.len());
    }

    #[test]
    fn test_mode_honours_result_cell_pass_and_fail() {
        let base = testowo_layer();
        let overlay_dir = tempfile::tempdir().unwrap();
        let base_vfs = Vfs::new(vec![Arc::clone(&base)]).unwrap();
        let orig = String::from_utf8_lossy(&base_vfs.read("scenery/testowo_jazda.scn").unwrap()).into_owned();

        // what is read after `FirstInit` never fires, so it goes in before
        let with_before = |extra: &str| {
            let mut text = orig.clone();
            if let Some(pos) = text.to_lowercase().find("firstinit") {
                text.insert_str(pos, &format!("\n{extra}\n"));
            } else {
                text.push_str(extra);
            }
            text
        };
        let pass_text = with_before(
            "config\ntest.no_movement_before_pass no\nendconfig\n\
             event trial_pass UpdateValues 0 __test.result arrived 1 * endevent\n\
             node -1 0 l_pass eventlauncher 0 0 0 -1 none 1001 trial_pass none end\n",
        );
        let fail_text = with_before(
            "event trial_fail UpdateValues 0 __test.result bad_signal 0 * endevent\n\
             node -1 0 l_fail eventlauncher 0 0 0 -1 none 1001 trial_fail none end\n",
        );
        std::fs::create_dir_all(overlay_dir.path().join("scenery")).unwrap();
        std::fs::write(overlay_dir.path().join("scenery/trial_pass.scn"), pass_text).unwrap();
        std::fs::write(overlay_dir.path().join("scenery/trial_fail.scn"), fail_text).unwrap();
        let overlay = Arc::new(Layer::scan(LayerSource::addon("trial", overlay_dir.path())).unwrap());
        let vfs = Vfs::new(vec![base, overlay]).unwrap();

        let pass = run_scenery(
            vfs.clone(),
            &TrialConfig {
                scenery: "trial_pass.scn".into(),
                options: TestOptions {
                    enabled: true,
                    timeout: Some(120.0),
                    wall_timeout: Some(60.0),
                    no_assets: true,
                },
                physics_log: false,
                black_box: false,
                ..TrialConfig::default()
            },
        );
        assert_eq!(pass.verdict.result, TestResult::Pass, "{}", pass.line);
        assert_eq!(pass.exit_code, 0);
        assert!(pass.line.contains("arrived"), "{}", pass.line);

        let fail = run_scenery(
            vfs,
            &TrialConfig {
                scenery: "trial_fail.scn".into(),
                options: TestOptions {
                    enabled: true,
                    timeout: Some(120.0),
                    wall_timeout: Some(60.0),
                    no_assets: true,
                },
                physics_log: false,
                black_box: false,
                ..TrialConfig::default()
            },
        );
        assert_eq!(fail.verdict.result, TestResult::Fail, "{}", fail.line);
        assert_eq!(fail.exit_code, 10);
        assert!(fail.line.contains("bad_signal"), "{}", fail.line);
    }

    /// `test.roadtraffic`: the road vehicles go with the assets, but for those under test; the trains stay.
    #[test]
    fn road_vehicles_are_left_out_with_the_assets() {
        const CAR: &str = include_str!("../../tests/fixtures/road/dynamic/testowo/auto.fiz");
        const COACH: &str = include_str!("../../tests/fixtures/steam/wagon.fiz");
        let folder = tempfile::tempdir().unwrap();
        let mut text = String::from("config test.vehicle auto3 endconfig\ntime 10:00 6:00 19:30 endtime\n");
        for (name, kind, x) in [("tor", "normal", 0), ("droga", "road", 50)] {
            text += &format!(
                "node -1 0 {name} track {kind} 1000 1.435 0.25 25 20 0 flat unvis \
                 {x} 0 0 0  0 0 0  0 0 0  {x} 0 1000 0  0 endtrack\n"
            );
        }
        text += "node -1 0 ulica road 100 0 0 0  0 0 0  0 0 0  100 0 1000 0  0 lanes 1 0 endroad\n";
        text += "node -1 0 zrodlo spawn 100 0 500 count 2 node -1 0 x dynamic a none auto droga 0 headdriver 0 0 enddynamic \
                 endspawn\nFirstInit\n";
        for (name, kind, track, offset) in [
            ("wagon", "wagon", "tor", 100),
            ("auto1", "auto", "droga", 100),
            ("auto3", "auto", "droga", 300),
        ] {
            text +=
                &format!("node -1 0 {name} dynamic a none {kind} {track} {offset} nobody 0 0 enddynamic\n");
        }
        text += "trainset none droga 200 0\nnode -1 0 auto2 dynamic a none auto 0 nobody 0 0 enddynamic\nendtrainset\n";
        for (path, text) in [
            ("scenery/drogi.scn", text.as_str()),
            ("dynamic/a/auto.fiz", CAR),
            ("dynamic/a/auto.mmd", "models: auto.t3d\nendmodels\n"),
            ("dynamic/a/wagon.fiz", COACH),
            ("dynamic/a/wagon.mmd", "models: wagon.t3d\nendmodels\n"),
        ] {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let layer = Arc::new(Layer::scan(LayerSource::installation(folder.path())).unwrap());
        let log = |no_assets: bool, ini: &[&str]| {
            let config = TrialConfig {
                scenery: "drogi.scn".into(),
                options: TestOptions {
                    enabled: true,
                    timeout: Some(0.1),
                    wall_timeout: Some(120.0),
                    no_assets,
                },
                ini: ini.iter().map(|line| (*line).to_owned()).collect(),
                physics_log: false,
                black_box: false,
                ..TrialConfig::default()
            };
            run_scenery(Vfs::new(vec![Arc::clone(&layer)]).unwrap(), &config).log
        };
        let left_out = log(true, &[]);
        assert!(
            left_out.contains("test: 2 road vehicles left out (test.roadtraffic)"),
            "{left_out}"
        );
        for all in [log(true, &["test.roadtraffic yes"]), log(false, &[])] {
            assert!(!all.contains("left out (test.roadtraffic)"), "{all}");
        }

        let vehicles = |without: Option<Vec<String>>| {
            let wish = crate::load::Wish {
                scenery: "drogi.scn".into(),
                vehicle_models: false,
                without_road_traffic: without,
                ..Default::default()
            };
            let files = Vfs::new(vec![Arc::clone(&layer)]).unwrap();
            let content = crate::load::Content::load(files, &wish, &crate::load::Watch::new()).unwrap();
            let simulation = crate::Simulation::new(&content, crate::Rules::default());
            let mut names: Vec<String> = simulation
                .vehicles()
                .vehicles()
                .map(|one| one.name().to_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(vehicles(Some(Vec::new())), ["auto3", "wagon"]);
        assert_eq!(
            vehicles(None),
            ["auto1", "auto2", "auto3", "wagon", "zrodlo:1", "zrodlo:2"]
        );
    }

    #[test]
    fn test_mode_snapshot_case_round_trips_and_continues_to_the_bit() {
        let layer = testowo_layer();
        let cases_dir = tempfile::tempdir().unwrap();
        let case_json = r#"{
            "description": "snapshot on testowo",
            "base_scenery": "testowo_jazda.scn",
            "strip_trainsets": false,
            "vehicle": "TEK4-007",
            "physicslog": false,
            "snapshot": { "at": 2.0, "until": 5.0 }
        }"#;
        std::fs::write(cases_dir.path().join("snap_testowo.json"), case_json).unwrap();
        let result = run_case(
            &layer,
            cases_dir.path(),
            "snap_testowo",
            &CaseRunOptions::default(),
        );
        assert!(result.report.status.is_good(), "{:#?}", result.report);
        assert!(
            result
                .report
                .findings
                .iter()
                .any(|f| f.check == "snapshot_continues" && f.passed),
            "{:#?}",
            result.report
        );
    }

    #[test]
    fn test_mode_wall_timeout_stops_run() {
        let layer = testowo_layer();
        let vfs = Vfs::new(vec![layer]).unwrap();
        let outcome = run_scenery(
            vfs,
            &TrialConfig {
                scenery: "testowo_jazda.scn".into(),
                options: TestOptions {
                    enabled: true,
                    timeout: Some(36000.0),
                    wall_timeout: Some(0.05),
                    no_assets: true,
                },
                physics_log: false,
                black_box: false,
                ..TrialConfig::default()
            },
        );
        assert_eq!(outcome.verdict.result, TestResult::Timeout, "{}", outcome.line);
        assert!(outcome.line.contains("of real time"), "{}", outcome.line);
    }

    #[test]
    fn odometers_persist_between_drives_through_begin_and_ended() {
        use rsz_core::PlayerId;
        use rsz_record::blackbox::LocalTime;
        use rsz_vehicle::odometer::{Day, Store, file};

        use crate::load::{Content, Watch, Wish};
        use crate::record::Begin;
        use crate::{Rules, Simulation};

        let layer = testowo_layer();
        let vfs = Vfs::new(vec![layer]).unwrap();
        let wish = Wish {
            scenery: "testowo_jazda.scn".into(),
            seed: 1,
            ..Wish::default()
        };
        let content = Content::load(vfs, &wish, &Watch::new()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let odo_path = dir.path().join("eu07_odometers.txt");
        let day = Day::of(2026, 12, 24).unwrap();
        let local = LocalTime {
            year: 2026,
            month: 12,
            day: 24,
            hour: 10,
            minute: 0,
            second: 0,
        };

        // Pre-populate a known odometer for TEK4-007.
        let mut initial = Store::default();
        // names are kept in lower case, as the scenery is read
        initial.read("12345.5000 tek4-007\n", day);
        let mut sim1 = Simulation::new(&content, Rules::default());
        sim1.begin_recording(&Begin {
            player: PlayerId(0),
            folder: None,
            local,
            version: "test".into(),
            odometers: Some(initial),
        })
        .unwrap();
        let engine = sim1
            .vehicles()
            .vehicles()
            .find(|v| v.name().eq_ignore_ascii_case("TEK4-007"))
            .unwrap()
            .id();
        sim1.push_train(engine, 10.0);
        for _ in 0..100 {
            sim1.step();
        }
        let mut ended1 = sim1.end_recording().unwrap();
        let km1 = ended1.odometers.find("tek4-007").expect("recorded TEK4-007");
        assert!(
            km1 > 12_345.505,
            "odometer should advance from 12345.5, got {km1}"
        );

        // Save to disk, reload, and start a second drive.
        let saved = file::save(
            &mut ended1.odometers,
            &odo_path,
            day,
            rsz_vehicle::odometer::EXPIRY,
        )
        .unwrap();
        assert!(saved.written);
        let reloaded = file::load(&odo_path, day).unwrap();

        let mut sim2 = Simulation::new(&content, Rules::default());
        sim2.begin_recording(&Begin {
            player: PlayerId(0),
            folder: None,
            local,
            version: "test".into(),
            odometers: Some(reloaded),
        })
        .unwrap();
        let engine2 = sim2
            .vehicles()
            .vehicles()
            .find(|v| v.name().eq_ignore_ascii_case("TEK4-007"))
            .unwrap()
            .id();
        let start_km = sim2
            .vehicles()
            .fleet()
            .vehicle(engine2)
            .unwrap()
            .state
            .cab
            .odometer
            .km;
        assert!(
            (start_km - km1).abs() < 1e-3,
            "drive 2 started at {start_km}, wanted {km1}"
        );
    }
}
