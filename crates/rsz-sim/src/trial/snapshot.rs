// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (_run_snapshot_case, check_snapshot_round_trip, check_snapshot_continues)
//! Running and judging snapshot scenario cases: save at `at`, run to `until`, restore `at` and verify round-trip and continuation.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use rsz_record::trial::{
    Case, CaseReport, Evidence, Expected, Finding, SnapshotPlan, Status, TestOptions, TestResult,
};
use rsz_vfs::{Layer, LayerSource, Vfs};

use super::run::{TrialConfig, TrialOutcome, run_scenery};
use super::runner::{CaseRunOptions, decode_latin1, encode_latin1};
use super::words;
use crate::load::Content;
use crate::save::Saved;
use crate::sim::Simulation;

/// How far the simulation which went on from a snapshot may be from the one which ran through, unless the case says otherwise
/// (`SNAPSHOT_TOLERANCES` of `tests/scenarios/run.py`, the newer and narrower ones).
const TOLERANCES: [(&str, f64, &str); 4] = [
    ("position", 0.01, "m"),
    ("speed", 0.01, "km/h"),
    ("pipe", 0.001, "bar"),
    ("cylinder", 0.001, "bar"),
];

/// Runs a case that has a `snapshot` plan.
pub(crate) fn run_snapshot_case(
    files: Vfs,
    name: &str,
    scenery: &str,
    case: &Case,
    plan: &SnapshotPlan,
    options: &CaseRunOptions,
) -> (CaseReport, f64) {
    let CaseRunOptions {
        seed,
        out_dir,
        threads,
        exit_when_stuck,
        ..
    } = options.clone();
    let vehicle = case.vehicle_name(name);
    let settings = |own: &[String]| [&case.ini[..], own].concat();
    let temp;
    let dir = match out_dir {
        Some(dir) => dir,
        None => {
            temp = tempfile::tempdir().expect("tempdir for snapshot case");
            temp.path().to_owned()
        }
    };
    let _ = fs::create_dir_all(&dir);

    let first_path = dir.join("first.snapshot");
    let reference_path = dir.join("reference.snapshot");
    let resaved_path = dir.join("resaved.snapshot");
    let continued_path = dir.join("continued.snapshot");

    let expect = case.expected();
    let expected_code = match expect {
        Expected::Pass => TestResult::Pass.exit_code(),
        Expected::Fail => TestResult::Fail.exit_code(),
        Expected::SignalPassedAtDanger => TestResult::SignalPassedAtDanger.exit_code(),
        Expected::Timeout | Expected::WallTimeout => TestResult::Timeout.exit_code(),
        Expected::Standstill => TestResult::Standstill.exit_code(),
        Expected::Error => TestResult::Error.exit_code(),
        Expected::Derailment => TestResult::Derailment.exit_code(),
    };

    let mut findings = Vec::new();
    let mut wall_total = 0.0;

    // Run 1: from start to `until + 1.0`, taking snapshots at `at` and `until`.
    let run1 = run_scenery(
        files.clone(),
        &TrialConfig {
            scenery: scenery.to_owned(),
            options: TestOptions {
                enabled: true,
                timeout: Some(plan.until + 1.0),
                wall_timeout: Some(case.timeout),
                // as in the original: a snapshot is always of the whole scenery
                no_assets: false,
            },
            ini: settings(&plan.ini),
            seed: seed.clone(),
            physics_log: false,
            black_box: false,
            out_dir: Some(dir.join("run1")),
            snapshots_at: vec![
                (plan.at, first_path.clone()),
                (plan.until, reference_path.clone()),
            ],
            load_snapshot: None,
            threads,
            exit_when_stuck,
        },
    );
    wall_total += run1.wall_seconds;
    let run1_ok = run1.exit_code == expected_code && !ran_out(&run1, expect);
    findings.push(Finding {
        check: "run_from_start",
        passed: run1_ok,
        detail: format!(
            "exit code {} (expected {:?}): {}",
            run1.exit_code, expect, run1.line
        ),
    });
    if !run1_ok || !all_written(&[&first_path, &reference_path], &mut findings) {
        return (finalize(case, findings), wall_total);
    }

    // somebody changed the scenery in between
    let _changed;
    let files = if plan.changes.is_empty() {
        files
    } else {
        match change_scenery(&files, scenery, plan, &vehicle) {
            Ok((files, folder)) => {
                _changed = folder;
                files
            }
            Err(detail) => {
                findings.push(Finding {
                    check: "changes",
                    passed: false,
                    detail,
                });
                return (finalize(case, findings), wall_total);
            }
        }
    };

    // Run 2: restore `first` at `at`, immediately resave at `at`, run to `until`, save `continued`.
    let run2 = run_scenery(
        files,
        &TrialConfig {
            scenery: scenery.to_owned(),
            options: TestOptions {
                enabled: true,
                timeout: Some((plan.until - plan.at).max(0.0) + 1.0),
                wall_timeout: Some(case.timeout),
                no_assets: false,
            },
            ini: settings(&plan.load_ini),
            seed,
            physics_log: false,
            black_box: false,
            out_dir: Some(dir.join("run2")),
            snapshots_at: vec![
                (plan.at, resaved_path.clone()),
                (plan.until, continued_path.clone()),
            ],
            load_snapshot: Some(first_path.clone()),
            threads,
            exit_when_stuck,
        },
    );
    wall_total += run2.wall_seconds;
    if let Some(refused) = &plan.refused {
        // nothing was loaded, so there is nothing to compare
        findings.push(Finding {
            check: "snapshot_refused",
            passed: run2.exit_code == TestResult::Error.exit_code() && refused.0.is_match(&run2.log),
            detail: format!("wanted /{}/: {}", refused.0.as_str(), run2.line),
        });
        return (finalize(case, findings), wall_total);
    }
    let run2_ok = run2.exit_code == expected_code && !ran_out(&run2, expect);
    findings.push(Finding {
        check: "run_from_snapshot",
        passed: run2_ok,
        detail: format!(
            "exit code {} (expected {:?}): {}",
            run2.exit_code, expect, run2.line
        ),
    });
    if !run2_ok || !all_written(&[&resaved_path, &continued_path], &mut findings) {
        return (finalize(case, findings), wall_total);
    }

    let load = |path: &PathBuf| {
        fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Saved::from_bytes(&bytes).map_err(|e| e.to_string()))
    };
    let (first, reference, resaved, continued) = match (
        load(&first_path),
        load(&reference_path),
        load(&resaved_path),
        load(&continued_path),
    ) {
        (Ok(a), Ok(b), Ok(c), Ok(d)) => (a, b, c, d),
        (a, b, c, d) => {
            findings.push(Finding {
                check: "snapshot_load",
                passed: false,
                detail: format!(
                    "failed to read snapshots: {:?} {:?} {:?} {:?}",
                    a.err(),
                    b.err(),
                    c.err(),
                    d.err()
                ),
            });
            return (finalize(case, findings), wall_total);
        }
    };

    // in a scenery which has changed the same things have other numbers: what was saved there is taken back to the scenery as it was
    let before = run1.content.as_ref().filter(|_| !plan.changes.is_empty());
    let back = |saved: Saved| match before {
        Some(content) => taken_over(content, &saved),
        None => Ok(saved),
    };
    let (resaved, continued) = match (back(resaved), back(continued)) {
        (Ok(resaved), Ok(continued)) => (resaved, continued),
        (Err(detail), _) | (_, Err(detail)) => {
            findings.push(Finding {
                check: "snapshot_back",
                passed: false,
                detail,
            });
            return (finalize(case, findings), wall_total);
        }
    };

    // 1. Round-trip check: `first` vs `resaved`.
    let rt_diffs = first.differences(&resaved);
    let rt_ok = rt_diffs.len() <= plan.round_trip_differences as usize;
    findings.push(Finding {
        check: "snapshot_round_trip",
        passed: rt_ok,
        detail: if rt_diffs.is_empty() {
            "saved again right after loading it is identical".to_owned()
        } else {
            format!("{} difference(s): {}", rt_diffs.len(), rt_diffs.join(", "))
        },
    });

    // 2. Continuation check: `reference` vs `continued`.
    findings.push(compare_continued(&reference, &continued, plan));

    // 3. Log checks on run 2.
    let evidence = Evidence {
        rows: &[],
        log: &run2.log,
        black_box: None,
    };
    for check in &case.checks {
        findings.push(check.judge(&evidence, &vehicle));
    }

    (finalize(case, findings), wall_total)
}

/// A saved state as another version of its scenery gives it once it has been loaded there.
fn taken_over(content: &Arc<Content>, saved: &Saved) -> Result<Saved, String> {
    let (simulation, _) =
        Simulation::restore_told(content, saved).map_err(|error| words::of_snapshot(&error.to_string()))?;
    simulation.save().map_err(|error| error.to_string())
}

/// The files of the game with the scenery of the case as somebody changed it after the snapshot was taken. They are there for as long as
/// the folder is.
fn change_scenery(
    files: &Vfs,
    scenery: &str,
    plan: &SnapshotPlan,
    vehicle: &str,
) -> Result<(Vfs, tempfile::TempDir), String> {
    let path = format!("scenery/{scenery}");
    let file = files.find(&path).ok_or_else(|| format!("{path} isn't there"))?;
    let bytes = file.read().map_err(|error| error.to_string())?;
    let text = decode_latin1(&bytes).replace("\r\n", "\n");
    let text = plan.changed(text, vehicle).map_err(|error| error.to_string())?;
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let target = folder.path().join("scenery");
    fs::create_dir_all(&target).map_err(|error| error.to_string())?;
    fs::write(target.join(scenery), encode_latin1(&text)).map_err(|error| error.to_string())?;
    let source = LayerSource::addon(format!("changed-{scenery}"), folder.path());
    let layer = Layer::scan(source).map_err(|error| error.to_string())?;
    let mut layers = files.layers().to_vec();
    layers.push(Arc::new(layer));
    let files = Vfs::new(layers).map_err(|error| error.to_string())?;
    Ok((files, folder))
}

/// Ended by the limit in real time, which has the exit code of a timeout, though the case didn't expect that.
fn ran_out(run: &TrialOutcome, expected: Expected) -> bool {
    run.line.contains("of real time") && expected != Expected::WallTimeout
}

/// Whether a run left the snapshots it was asked for. A finding tells of those which are missing: without it a run which wrote none
/// would pass, with nothing compared.
fn all_written(paths: &[&PathBuf], findings: &mut Vec<Finding>) -> bool {
    let missing: Vec<_> = paths
        .iter()
        .filter(|path| !path.exists())
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy())
        .collect();
    if !missing.is_empty() {
        findings.push(Finding {
            check: "snapshots_written",
            passed: false,
            detail: format!("not written: {}", missing.join(", ")),
        });
    }
    missing.is_empty()
}

fn compare_continued(reference: &Saved, continued: &Saved, plan: &SnapshotPlan) -> Finding {
    let diffs = reference.differences(continued);
    if diffs.is_empty() {
        let count = reference
            .vehicles
            .vehicles
            .iter()
            .filter(|slot| slot.is_some())
            .count();
        return Finding {
            check: "snapshot_continues",
            passed: true,
            detail: format!("{count} vehicles, bit-for-bit identical at {:.1} s", plan.until),
        };
    }

    // two states which aren't the same to the bit may still be near enough, as the runner of the original has it
    let mut worst = [0.0_f64; 4];
    let mut problems = Vec::new();
    let mut count = 0_usize;
    let (own, others) = (&reference.vehicles, &continued.vehicles);
    if own.vehicles.len() != others.vehicles.len() || own.fleet.vehicles.len() != others.fleet.vehicles.len()
    {
        problems.push(format!(
            "{} vehicles, then {}",
            own.vehicles.len(),
            others.vehicles.len()
        ));
    }
    for (one, other) in own.vehicles.iter().zip(&others.vehicles) {
        match (one, other) {
            // the original looks at their tracks as well; two at one place within the metre allowed are on the same or on the next
            (Some((_, one)), Some((_, other))) => {
                count += 1;
                note(&mut worst[0], one.frame.position.distance(other.frame.position));
            }
            (Some((identity, _)), None) | (None, Some((identity, _))) => {
                problems.push(format!("{} is in one only", identity.name));
            }
            (None, None) => {}
        }
    }
    for ((_, one), (_, other)) in own.fleet.vehicles.iter().zip(&others.fleet.vehicles) {
        note(&mut worst[1], (one.body.velocity - other.body.velocity) * 3.6);
        note(
            &mut worst[2],
            one.air.brake_pipe.pressure - other.air.brake_pipe.pressure,
        );
        note(
            &mut worst[3],
            one.air.brakes.cylinder_pressure - other.air.brakes.cylinder_pressure,
        );
    }
    let mut measured = Vec::new();
    for ((what, usual, unit), worst) in TOLERANCES.into_iter().zip(worst) {
        let most = plan.tolerances.get(what).copied().unwrap_or(usual);
        measured.push(format!("{what} {worst:.3} {unit}"));
        if worst > most {
            problems.push(format!("{what} {worst:.3} {unit} > {most}"));
        }
    }
    // the rest of the state has no measure: it is the same or it isn't. That of the vehicles was just looked at
    let rest = diffs
        .iter()
        .filter(|part| !part.starts_with("the vehicle ") && *part != "vehicles");
    problems.extend(rest.cloned());
    let mut detail = format!("{count} vehicles, {}", measured.join(", "));
    if !problems.is_empty() {
        detail = format!("{detail} -- {}", problems.join("; "));
    }
    Finding {
        check: "snapshot_continues",
        passed: problems.is_empty(),
        detail,
    }
}

/// Keeps the largest difference. One which is no number is beyond any limit.
fn note(worst: &mut f64, difference: f64) {
    let size = if difference.is_finite() {
        difference.abs()
    } else {
        f64::INFINITY
    };
    *worst = worst.max(size);
}

fn finalize(case: &Case, findings: Vec<Finding>) -> CaseReport {
    let passed = findings.iter().all(|f| f.passed);
    let status = match (passed, &case.xfail) {
        (true, None) => Status::Pass,
        (false, None) => Status::Fail,
        (true, Some(_)) => Status::UnexpectedPass,
        (false, Some(_)) => Status::ExpectedFailure,
    };
    CaseReport { status, findings }
}
