// SPDX-License-Identifier: MPL-2.0
//! The scenario tests of the original with a computer driver, driven by ours and judged by its rules: its sources are in
//! `RSZ_CPP_DIR`, the vehicles and `td.scn` in `RSZ_MASZYNA_DIR`. Run with
//! `cargo test --release -p rsz-ai --test cases -- --ignored --nocapture`. `RSZ_CASES` names other cases, with commas between them,
//! `RSZ_TAPES` a folder for their logs, `RSZ_SPEED` another speed \[km/h\] for those which begin on the way.
//!
//! What needs the log of the program or its black box isn't looked at, and told.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rsz_ai::Told;
use rsz_core::VehicleId;
use rsz_record::tape::TapeRow;
use rsz_record::trial::{
    Case, CaseFiles, Check, Evidence, Frame, Judge, RESULT_CELL, RunEnd, Source, TestResult, TestSettings,
    Verdict,
};
use support::{Content, FRAME, Session, on_one_thread, tell, trace};

/// Those whose checks go by the physics log.
const CASES: &[&str] = &[
    "eu07_td_timetable",
    "eu07_coaches_td_timetable",
    "en57_td_timetable",
    "sm42_td_timetable",
    "sn61_td_timetable",
    "ep05_td_timetable",
    "ep09_td_timetable",
    "et22_td_timetable",
    "vectron_td_timetable",
    "traxx_td_timetable",
    "traxx_td_timetable_cold",
    "ep05_td_dead_section",
    "ep05_td_interlock_dead_section_cold",
    "ep05_td_neutral_section",
    "ep05_td_section_insulator",
    "eu07_td_dead_section",
    "et42_td_converter_interlock",
    "et42_td_converter_interlock_cold",
    "et42_td_converter_interlock_slow_converter",
    "eu07_td_hauls_dead_vectron",
    "eu07_td_hauls_dead_vectron_cold",
    "e6actad_genset_td_timetable",
    "eu07_td_red_signal",
    "eu07_td_shunt_red_signal",
    "eu07_td_shunt_push_red_signal",
    "eu07_td_loop_red_signal_moving",
    "eu04x2_td_control_coupled_red_signal",
    "eu07x2_td_control_coupled_red_signal",
    "eu07_slippery_red_signal",
    "eu07_slippery_push_red_signal",
    "eu07_td_downgrade_w4_signal",
    "eu07_coaches_td_downgrade_w4_signal",
    "sn61_td_downgrade_w4_signal",
    "eu07_td_leaked_pipe_start",
    "sm42_td_leaked_pipe_start",
    "eu07a_coaches_td_upgrade_long",
    "et41_coal_td_downgrade_restriction",
    "et41_coal_td_upgrade_start",
    "et41_coal_td_slippery_start",
    "st43_steel_td_downgrade12_long",
    "eu07_td_cold_connect",
    "eu07_td_departure_station",
    "eu07_td_timetable_past_w4",
    "sm42_td_uncouple_past_signal",
    "sm42_td_derailer_ai_stops",
    "sm42_td_derailer_ai_opened",
    "sm42_td_derailer_ai_waits_opened",
    "test_mode_pass",
    "test_mode_signal_passed_at_danger",
    "test_mode_standing_1m_past_signal",
    "test_mode_standing_4m_past_signal",
    "e6actad_genset_takeover",
    "e6actad_genset_takeover_heating",
    "e6actad_genset_out_of_fuel",
    "e6actad_genset_selected",
    "et22_coal_td_bank_engine",
    "eu07_coaches_td_bank_standing_wagons",
    "eu07_coaches_td_powerless_section_ahead",
    "eu07x2_td_powerless_section_pushed",
    "traxx_td_powerless_section",
    "traxx_td_powerless_section_lowered",
    "sm42_td_shunt_at_w4",
    "sm42_td_shunt_next_w4",
    "sm42_td_shunt_past_w4",
    "sm42_td_shunt_to_w4",
    "sm42_td_shunt_vehicles_past_signal",
    "sm42_td_couple_past_shunt_signal",
    "et21_td_shunt_slow_red_signal",
    "eu04_td_shunt_slow_red_signal",
    "sm03_td_shunt_slow_red_signal",
    "sm03_coal_td_shunt_slow_red_signal",
    "golf_td_signal_beyond_crossroads",
    "golf_td_signal_before_crossroads",
    "golf_td_signal_behind_crossroads",
    "golf_td_turn_at_crossroads",
    "golf_td_start_on_crossroads",
    "golf_td_turn_closed_crossroads",
];

/// Checks which go by the physics log alone.
fn is_looked_at(check: &Check) -> bool {
    use Check as C;
    matches!(
        check,
        C::Starts { .. }
            | C::MaxSpeed { .. }
            | C::Brakes { .. }
            | C::TrainBrakeAlone { .. }
            | C::Stops { .. }
            | C::StaysStopped { .. }
            | C::Distance { .. }
            | C::Slips { .. }
            | C::HoldsStill { .. }
            | C::EndsMoving { .. }
            | C::KeepsMoving { .. }
            | C::StartsAgain { .. }
            | C::SlipClears { .. }
            | C::Traction { .. }
            | C::MasterController { .. }
            | C::TractionPower { .. }
    )
}

/// What a run left: how it ended, and the log of the vehicle under test.
struct Run {
    end: Verdict,
    line: String,
    rows: Vec<TapeRow>,
    tape: String,
    notes: Vec<String>,
}

fn run(session: &mut Session<'_>, case: &Case, vehicle: &str) -> Run {
    let mut settings = TestSettings::default();
    let mut words = vec!["test.vehicle", vehicle];
    words.extend(case.test_config.iter().flat_map(|line| line.split_whitespace()));
    settings.read(words, Source::Scenery);
    settings.timeout = case.duration.unwrap_or(case.timeout);
    let mut judge = Judge::begin(&settings, session.vehicles.ids().len(), |name| {
        session.vehicles.find(name).is_some()
    });
    session.log_physics();
    let tested: Vec<VehicleId> = settings
        .vehicles
        .iter()
        .filter_map(|name| session.vehicles.find(name))
        .collect();
    let id = session.vehicles.find(vehicle);
    let cell = session.events.program().cell(RESULT_CELL);
    let (mut rows, mut tape, mut notes) = (Vec::new(), String::new(), Vec::new());
    let mut next_line = 0.0;
    while judge.verdict().is_none() {
        session.frame();
        if let (Some(every), Some(id)) = (trace(), id)
            && session.now >= next_line
        {
            next_line += every;
            tell(session, id);
        }
        for telling in session.drivers.take_told() {
            match &telling.what {
                Told::PhysicsLog(line) if Some(telling.by) == id => {
                    rows.extend(TapeRow::parse(line));
                    tape.push_str(line);
                    tape.push('\n');
                }
                Told::PassedAtDanger(_) => {
                    let name = session.name(telling.by).to_owned();
                    notes.push(format!("{:.1} s: {name} passed a signal at danger", session.now));
                    if settings.fail_if_stop_overran {
                        let reason = format!("{name} passed a signal at stop");
                        judge.end(Verdict {
                            result: TestResult::SignalPassedAtDanger,
                            reason,
                        });
                    }
                }
                Told::PowerStall { .. } | Told::BrakesNotCharged { .. } => {
                    notes.push(format!("{:.1} s: {:?}", session.now, telling.what));
                }
                _ => {}
            }
        }
        let contents = cell.and_then(|cell| session.events.cell(cell)).cloned();
        let at_rest = tested.iter().all(|id| {
            let train = session.vehicles.train(
                *id,
                rsz_core::End::Front,
                rsz_vehicle_def::fiz::Couplings::COUPLER,
            );
            train
                .iter()
                .all(|(id, _)| session.state(*id).body.velocity.abs() < 0.01)
        });
        let frame = Frame {
            delta: FRAME,
            reported: contents.as_ref().map(|contents| contents.values[0]),
            reason: "",
            at_rest,
        };
        judge.frame(&frame, &settings);
    }
    notes.append(&mut session.accidents);
    notes.append(&mut session.lost);
    Run {
        end: judge.verdict().expect("it has ended").clone(),
        line: judge.line().unwrap_or_default(),
        rows,
        tape,
        notes,
    }
}

fn read(path: PathBuf) -> String {
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    String::from_utf8(bytes).unwrap_or_else(|error| error.into_bytes().into_iter().map(char::from).collect())
}

/// Drives a case, those which begin on the way from another speed \[km/h\] if one is given. Whether it passed, and what to tell of it.
fn judge(folder: &Path, name: &str, speed: Option<&str>) -> (bool, String) {
    let beside = |file: &str| read(folder.join(file));
    let mut text = beside(&format!("{name}.json"));
    if let Some(speed) = speed {
        let (before, rest) = text
            .split_once("\"velocity\": \"")
            .expect("the case begins at a speed");
        let (_, after) = rest.split_once('"').expect("it is closed");
        text = format!("{before}\"velocity\": \"{speed}\"{after}");
    }
    let mut case = match Case::parse(&text) {
        Ok(case) => case,
        Err(fault) => return (false, format!("{name}: {fault}")),
    };
    let checks = case.checks.len();
    case.checks.retain(is_looked_at);
    let left = checks - case.checks.len();
    let mut content = Content::installation().expect("looked for before");
    let (fragment, timetable) = (
        case.fragment.as_deref().map(beside),
        case.timetable.as_deref().map(beside),
    );
    let files = CaseFiles {
        fragment: fragment.as_deref(),
        timetable: timetable.as_deref(),
        script: None,
    };
    let made = match case.scenery(name, &|path| content.text(path), files) {
        Ok(made) => made,
        Err(fault) => return (false, format!("{name}: {fault}")),
    };
    for (path, text) in &made.files {
        let mut text = text.clone();
        if *path == format!("scenery/{}", made.scenery) {
            // the cell the result goes to has to be there before the scenery is read
            text.insert_str(
                0,
                &format!("node -1 0 {RESULT_CELL} memcell 0 0 0 none -1 0 none endmemcell\n"),
            );
        }
        content.over.insert(path, text);
    }
    let mut session = Session::new(&content, &made.scenery);
    let vehicle = case.vehicle_name(name);
    let start = std::time::Instant::now();
    let run = run(&mut session, &case, &vehicle);
    if let Ok(folder) = std::env::var("RSZ_TAPES") {
        std::fs::write(Path::new(&folder).join(format!("{name}.dat")), &run.tape).expect("it can be written");
    }
    let evidence = Evidence {
        rows: &run.rows,
        ..Evidence::default()
    };
    let end = RunEnd {
        exit_code: Some(run.end.result.exit_code()),
        line: &run.line,
        errors: 0,
    };
    let report = case.judge(name, &end, &evidence);
    let mut text = format!(
        "{} {name} ({:.0} s in {:.0} s{})",
        if report.status.is_good() { "good" } else { "BAD " },
        session.now,
        start.elapsed().as_secs_f64(),
        if left > 0 {
            format!(", {left} checks not looked at")
        } else {
            String::new()
        }
    );
    for finding in &report.findings {
        let sign = if finding.passed { ' ' } else { '!' };
        text += &format!("\n  {sign} {}: {}", finding.check, finding.detail);
    }
    for note in run.notes.iter().take(8) {
        text += &format!("\n    {note}");
    }
    (report.status.is_good(), text)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_scenario_tests_of_the_original() {
    let folder =
        std::env::var_os("RSZ_CPP_DIR").map(|folder| PathBuf::from(folder).join("tests/scenarios/cases"));
    let (Some(folder), Some(_)) = (folder, std::env::var_os("RSZ_MASZYNA_DIR")) else {
        return;
    };
    let given = std::env::var("RSZ_CASES").ok();
    let names: Vec<&str> = given
        .as_ref()
        .map_or_else(|| CASES.to_vec(), |names| names.split(',').collect());
    let speed = std::env::var("RSZ_SPEED").ok();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (good, text) = on_one_thread(|| judge(&folder, name, speed.as_deref()));
                    println!("{text}");
                    results.lock().expect("nobody panicked").insert(*name, good);
                }
            });
        }
    });
    let results = results.into_inner().expect("nobody panicked");
    let bad: Vec<_> = results
        .iter()
        .filter(|(_, good)| !**good)
        .map(|(name, _)| *name)
        .collect();
    println!(
        "{} of {} good; bad: {bad:?}",
        results.len() - bad.len(),
        results.len()
    );
    assert!(bad.is_empty(), "{bad:?}");
}

/// The moment his look falls on differs with the speed they begin at: whatever it is, two locomotives in multiple stand before the
/// signal. The original's rules let about half of them pass it.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn locomotives_in_multiple_stand_before_the_signal_from_any_speed() {
    let folder =
        std::env::var_os("RSZ_CPP_DIR").map(|folder| PathBuf::from(folder).join("tests/scenarios/cases"));
    let (Some(folder), Some(_)) = (folder, std::env::var_os("RSZ_MASZYNA_DIR")) else {
        return;
    };
    let runs: Vec<(&str, String)> = (40..=90)
        .step_by(5)
        .flat_map(|speed| ["eu07x2", "eu04x2"].map(|pair| (pair, speed.to_string())))
        .collect();
    let next = AtomicUsize::new(0);
    let passed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((pair, speed)) = runs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let name = format!("{pair}_td_control_coupled_red_signal");
                    let (_, text) = on_one_thread(|| judge(&folder, &name, Some(speed)));
                    if text.contains("passed a signal at danger") {
                        passed
                            .lock()
                            .expect("nobody panicked")
                            .push(format!("{pair} from {speed} km/h"));
                    }
                }
            });
        }
    });
    let passed = passed.into_inner().expect("nobody panicked");
    assert!(passed.is_empty(), "{passed:?}");
}
