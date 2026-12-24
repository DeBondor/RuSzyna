// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (_run_snapshot_case, check_snapshot_round_trip, check_snapshot_continues)
//! Running and judging snapshot scenario cases: save at `at`, run to `until`, restore `at` and verify round-trip and continuation.

use std::fs;
use std::path::PathBuf;

use rsz_record::trial::{Case, CaseReport, Evidence, Expected, Finding, SnapshotPlan, Status, TestOptions, TestResult};
use rsz_vfs::Vfs;

use super::run::{TrialConfig, run_scenery};
use crate::save::Saved;

/// Default tolerances matching `SNAPSHOT_TOLERANCES` in `tests/scenarios/run.py`.
const DEFAULT_POSITION_TOL: f64 = 1.0;
const DEFAULT_SPEED_TOL: f64 = 1.0;
const DEFAULT_PIPE_TOL: f64 = 0.1;
const DEFAULT_CYLINDER_TOL: f64 = 0.1;

/// Runs a case that has a `snapshot` plan.
pub(crate) fn run_snapshot_case(
    files: Vfs,
    scenery: &str,
    case: &Case,
    plan: &SnapshotPlan,
    out_dir: Option<PathBuf>,
    seed: Option<String>,
    threads: Option<usize>,
) -> (CaseReport, f64) {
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
                no_assets: false,
            },
            ini: case.ini.clone(),
            seed: seed.clone(),
            physics_log: false,
            black_box: false,
            out_dir: Some(dir.join("run1")),
            snapshots_at: vec![(plan.at, first_path.clone()), (plan.until, reference_path.clone())],
            load_snapshot: None,
            threads,
        },
    );
    wall_total += run1.wall_seconds;
    let run1_ok = run1.exit_code == expected_code;
    findings.push(Finding {
        check: "run_from_start",
        passed: run1_ok,
        detail: format!(
            "exit code {} (expected {:?}): {}",
            run1.exit_code, expect, run1.line
        ),
    });
    if !run1_ok || !first_path.exists() || !reference_path.exists() {
        return (finalize(case, findings), wall_total);
    }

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
            ini: case.ini.clone(),
            seed,
            physics_log: false,
            black_box: false,
            out_dir: Some(dir.join("run2")),
            snapshots_at: vec![(plan.at, resaved_path.clone()), (plan.until, continued_path.clone())],
            load_snapshot: Some(first_path.clone()),
            threads,
        },
    );
    wall_total += run2.wall_seconds;
    let run2_ok = run2.exit_code == expected_code;
    findings.push(Finding {
        check: "run_from_snapshot",
        passed: run2_ok,
        detail: format!(
            "exit code {} (expected {:?}): {}",
            run2.exit_code, expect, run2.line
        ),
    });
    if !run2_ok || !resaved_path.exists() || !continued_path.exists() {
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
    let vehicle = case.vehicle_name("snapshot");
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

    // Measure numeric tolerances if anything differed.
    let pos_tol = plan
        .tolerances
        .get("position")
        .copied()
        .unwrap_or(DEFAULT_POSITION_TOL);
    let speed_tol = plan
        .tolerances
        .get("speed")
        .copied()
        .unwrap_or(DEFAULT_SPEED_TOL);
    let pipe_tol = plan
        .tolerances
        .get("pipe")
        .copied()
        .unwrap_or(DEFAULT_PIPE_TOL);
    let cyl_tol = plan
        .tolerances
        .get("cylinder")
        .copied()
        .unwrap_or(DEFAULT_CYLINDER_TOL);

    let mut max_pos = 0.0_f64;
    let mut max_speed = 0.0_f64;
    let mut max_pipe = 0.0_f64;
    let mut max_cyl = 0.0_f64;
    let mut count = 0_usize;
    let mut structural = Vec::new();

    for (a, b) in reference
        .vehicles
        .vehicles
        .iter()
        .zip(&continued.vehicles.vehicles)
    {
        match (a, b) {
            (Some((id_a, st_a)), Some((_, st_b))) => {
                count += 1;
                let dist = st_a.world.frame.position.distance(st_b.world.frame.position);
                max_pos = max_pos.max(dist);
                let dv = (st_a.physics.body.velocity - st_b.physics.body.velocity).abs() * 3.6;
                max_speed = max_speed.max(dv);
                let dp = (st_a.physics.air.brake_pipe.pressure - st_b.physics.air.brake_pipe.pressure).abs();
                max_pipe = max_pipe.max(dp);
                let dc = (st_a.physics.air.brakes.cylinder_pressure
                    - st_b.physics.air.brakes.cylinder_pressure)
                    .abs();
                max_cyl = max_cyl.max(dc);
                if st_a.world.registered != st_b.world.registered {
                    structural.push(format!("track of {}", id_a.name));
                }
            }
            (Some((id, _)), None) | (None, Some((id, _))) => {
                structural.push(format!("missing vehicle {}", id.name));
            }
            (None, None) => {}
        }
    }

    let mut problems = Vec::new();
    if max_pos > pos_tol {
        problems.push(format!("position {max_pos:.3} m > {pos_tol}"));
    }
    if max_speed > speed_tol {
        problems.push(format!("speed {max_speed:.3} km/h > {speed_tol}"));
    }
    if max_pipe > pipe_tol {
        problems.push(format!("pipe {max_pipe:.3} bar > {pipe_tol}"));
    }
    if max_cyl > cyl_tol {
        problems.push(format!("cylinder {max_cyl:.3} bar > {cyl_tol}"));
    }
    if !structural.is_empty() {
        problems.push(structural.join(", "));
    }

    let passed = problems.is_empty() && diffs.iter().all(|d| d.starts_with("the vehicle ") || d == "vehicles" || d == "drivers");
    let detail = if problems.is_empty() {
        format!(
            "{count} vehicles, position {max_pos:.3} m, speed {max_speed:.3} km/h, pipe {max_pipe:.3} bar, \
             cylinder {max_cyl:.3} bar (diffs: {})",
            diffs.join(", ")
        )
    } else {
        format!(
            "{count} vehicles, position {max_pos:.3} m, speed {max_speed:.3} km/h, pipe {max_pipe:.3} bar, \
             cylinder {max_cyl:.3} bar -- {}",
            problems.join("; ")
        )
    };
    Finding {
        check: "snapshot_continues",
        passed,
        detail,
    }
}

fn finalize(case: &Case, findings: Vec<Finding>) -> CaseReport {
    let passed = findings.iter().all(|f| f.passed);
    let status = match (passed, &case.xfail) {
        (true, None) => Status::Pass,
        (false, None) => Status::Fail,
        (true, Some(_)) => Status::XPass,
        (false, Some(_)) => Status::XFail,
    };
    CaseReport { status, findings }
}
