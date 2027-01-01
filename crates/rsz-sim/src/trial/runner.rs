// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py
//! Running scenario cases from `cases/<name>.json`, one by one or several in parallel within a memory budget.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rsz_record::blackbox::Recording;
use rsz_record::tape::{parse_tape, tape_file_name};
use rsz_record::trial::{Case, CaseFiles, CaseReport, Check, Evidence, Finding, RunEnd, Status, TestOptions};
use rsz_vfs::{Layer, LayerSource, Vfs};

use super::run::{TrialConfig, run_scenery};
use super::snapshot::run_snapshot_case;
use super::words::UNTOLD;

/// Default maximum concurrent `slow` cases (each loads a large scenery).
const DEFAULT_SLOW_AT_ONCE: usize = 1;

/// Options for running one case.
#[derive(Clone, Debug, Default)]
pub struct CaseRunOptions {
    /// Override random seed.
    pub seed: Option<String>,
    /// Skip models, textures and terrain (`--test-no-assets`).
    pub no_assets: bool,
    /// Directory to keep per-case outputs (`log.txt`, `.dat`, `.blackbox`). If `None`, uses a temp folder.
    pub out_dir: Option<PathBuf>,
    /// Physics worker threads per case simulation.
    pub threads: Option<usize>,
    /// See [`TrialConfig::exit_when_stuck`].
    pub exit_when_stuck: bool,
}

/// Options for running a suite of cases.
#[derive(Clone, Debug)]
pub struct SuiteOptions {
    /// Maximum cases running at once (default 2, to stay safely within 4 GB memory).
    pub jobs: usize,
    /// Maximum `slow` cases running at once (default 1).
    pub slow_limit: usize,
    /// Include `slow` cases when running all cases.
    pub include_slow: bool,
    /// Run with `--test-no-assets`, and skip the cases which can't pass so (`needs_models`), named or not.
    pub no_assets: bool,
    /// Physics worker threads of each case; without it two, or four if the cases run one by one.
    pub threads: Option<usize>,
    /// Override random seed.
    pub seed: Option<String>,
    /// Optional base output folder; each case gets `<out_dir>/<case_name>/`.
    pub out_dir: Option<PathBuf>,
    /// See [`TrialConfig::exit_when_stuck`]; with it the whole suite ends when one case hangs.
    pub exit_when_stuck: bool,
}

impl Default for SuiteOptions {
    fn default() -> Self {
        Self {
            jobs: 2,
            slow_limit: DEFAULT_SLOW_AT_ONCE,
            include_slow: false,
            no_assets: false,
            threads: None,
            seed: None,
            out_dir: None,
            exit_when_stuck: false,
        }
    }
}

/// Result of running a single case.
#[derive(Clone, Debug)]
pub struct CaseRunResult {
    /// Case name (file stem).
    pub name: String,
    /// Case description from JSON.
    pub description: String,
    /// Verdict and check findings.
    pub report: CaseReport,
    /// Real wall-clock seconds taken.
    pub wall_seconds: f64,
    /// If the case was skipped (e.g. missing game content).
    pub skipped: Option<String>,
    /// Checks which hold only because our log never speaks of what they look for: they say nothing of the run.
    pub empty_checks: Vec<String>,
}

/// Result of running a suite of cases.
#[derive(Clone, Debug)]
pub struct SuiteReport {
    /// Per-case results in the requested order.
    pub results: Vec<CaseRunResult>,
    /// Total wall-clock seconds.
    pub wall_seconds: f64,
}

impl SuiteReport {
    /// True if every non-skipped case passed or failed as expected (`xfail`).
    pub fn is_good(&self) -> bool {
        self.results
            .iter()
            .filter(|r| r.skipped.is_none())
            .all(|r| r.report.status.is_good())
    }
}

/// Decodes raw bytes as Latin-1 so CP1250 sceneries round-trip losslessly, matching `run.py`.
pub(super) fn decode_latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

/// Encodes a Latin-1 string back into its original bytes.
pub(super) fn encode_latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|ch| u8::try_from(u32::from(ch)).unwrap_or(b'?'))
        .collect()
}

/// Lists all case names (`<stem>.json`) in `cases_dir`, sorted.
pub fn list_cases(cases_dir: &Path) -> std::io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(cases_dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
        {
            names.push(stem.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// Reads and parses a single case file from `cases_dir/<name>.json`.
pub fn load_case(cases_dir: &Path, name: &str) -> Result<Case, String> {
    let path = cases_dir.join(format!("{name}.json"));
    let text =
        fs::read_to_string(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Case::parse(&text).map_err(|error| format!("{name}: {error}"))
}

/// Runs one case against the read-only `game` layer without ever writing into it.
pub fn run_case(game: &Arc<Layer>, cases_dir: &Path, name: &str, options: &CaseRunOptions) -> CaseRunResult {
    let started = Instant::now();
    let case = match load_case(cases_dir, name) {
        Ok(case) => case,
        Err(why) => {
            return CaseRunResult {
                name: name.to_owned(),
                description: String::new(),
                report: CaseReport {
                    status: Status::Fail,
                    findings: vec![Finding {
                        check: "parse",
                        passed: false,
                        detail: why,
                    }],
                },
                wall_seconds: started.elapsed().as_secs_f64(),
                skipped: None,
                empty_checks: Vec::new(),
            };
        }
    };

    let base_vfs = match Vfs::new(vec![Arc::clone(game)]) {
        Ok(vfs) => vfs,
        Err(error) => {
            return CaseRunResult {
                name: name.to_owned(),
                description: case.description.clone(),
                report: CaseReport {
                    status: Status::Fail,
                    findings: vec![Finding {
                        check: "vfs",
                        passed: false,
                        detail: error.to_string(),
                    }],
                },
                wall_seconds: started.elapsed().as_secs_f64(),
                skipped: None,
                empty_checks: Vec::new(),
            };
        }
    };

    let read_side = |file: &Option<String>| -> Result<Option<String>, String> {
        let Some(file) = file else {
            return Ok(None);
        };
        let path = cases_dir.join(file);
        let bytes = fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        Ok(Some(decode_latin1(&bytes)))
    };

    let fragment = match read_side(&case.fragment) {
        Ok(text) => text,
        Err(why) => return fail_case(name, &case, "fragment", why, started),
    };
    let timetable = match read_side(&case.timetable) {
        Ok(text) => text,
        Err(why) => return fail_case(name, &case, "timetable", why, started),
    };
    let script = match read_side(&case.script) {
        Ok(text) => text,
        Err(why) => return fail_case(name, &case, "script", why, started),
    };

    let game_reader = |rel: &str| -> Option<String> {
        let file = base_vfs.find(rel)?;
        let bytes = file.read().ok()?;
        Some(decode_latin1(&bytes))
    };
    let generated = match case.scenery(
        name,
        &game_reader,
        CaseFiles {
            fragment: fragment.as_deref(),
            timetable: timetable.as_deref(),
            script: script.as_deref(),
        },
    ) {
        Ok(scenery) => scenery,
        Err(error) => {
            let msg = error.to_string();
            // If the game installation lacks the base scenery or a variant source file, mark as skipped.
            if msg.starts_with("the game has no ") {
                return CaseRunResult {
                    name: name.to_owned(),
                    description: case.description.clone(),
                    report: CaseReport {
                        status: Status::Pass,
                        findings: Vec::new(),
                    },
                    wall_seconds: started.elapsed().as_secs_f64(),
                    skipped: Some(msg),
                    empty_checks: Vec::new(),
                };
            }
            return fail_case(name, &case, "scenery", msg, started);
        }
    };

    // Write generated case files into a temporary overlay layer so the game folder stays strictly read-only.
    let overlay_dir = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(error) => return fail_case(name, &case, "overlay", error.to_string(), started),
    };
    for (rel, content) in &generated.files {
        let dest = overlay_dir.path().join(rel);
        if let Some(parent) = dest.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            return fail_case(name, &case, "overlay", error.to_string(), started);
        }
        if let Err(error) = fs::write(&dest, encode_latin1(content)) {
            return fail_case(name, &case, "overlay", error.to_string(), started);
        }
    }
    let overlay_layer = match Layer::scan(LayerSource::addon(format!("case-{name}"), overlay_dir.path())) {
        Ok(layer) => Arc::new(layer),
        Err(error) => return fail_case(name, &case, "overlay", error.to_string(), started),
    };
    let case_vfs = match Vfs::new(vec![Arc::clone(game), overlay_layer]) {
        Ok(vfs) => vfs,
        Err(error) => return fail_case(name, &case, "vfs", error.to_string(), started),
    };

    // Snapshot cases run two passes (from start & from snapshot) and compare them.
    if let Some(plan) = &case.snapshot {
        let (report, wall) = run_snapshot_case(case_vfs, name, &generated.scenery, &case, plan, options);
        return CaseRunResult {
            name: name.to_owned(),
            description: case.description.clone(),
            report,
            wall_seconds: wall,
            skipped: None,
            empty_checks: empty_checks(&case),
        };
    }

    let temp_out;
    let out_dir = match &options.out_dir {
        Some(dir) => dir.clone(),
        None => match tempfile::tempdir() {
            Ok(dir) => {
                temp_out = dir;
                temp_out.path().to_owned()
            }
            Err(error) => return fail_case(name, &case, "out_dir", error.to_string(), started),
        },
    };

    let outcome = run_scenery(
        case_vfs,
        &TrialConfig {
            scenery: generated.scenery,
            options: TestOptions {
                enabled: true,
                timeout: case.duration,
                wall_timeout: Some(case.timeout),
                no_assets: options.no_assets,
            },
            ini: case.ini.clone(),
            seed: options.seed.clone(),
            physics_log: case.physicslog,
            black_box: case.physicslog,
            out_dir: Some(out_dir.clone()),
            snapshots_at: Vec::new(),
            load_snapshot: None,
            threads: options.threads,
            exit_when_stuck: options.exit_when_stuck,
        },
    );

    let vehicle = case.vehicle_name(name);
    let tape_path = out_dir.join(tape_file_name(&vehicle));
    let rows = fs::read_to_string(&tape_path)
        .map(|text| parse_tape(&text))
        .unwrap_or_default();
    let recording = outcome
        .blackbox
        .as_deref()
        .and_then(|path| Recording::read(path).ok());

    let report = case.judge(
        name,
        &RunEnd {
            exit_code: Some(outcome.exit_code),
            line: &outcome.line,
            errors: outcome.errors.len(),
        },
        &Evidence {
            rows: &rows,
            log: &outcome.log,
            black_box: recording.as_ref(),
        },
    );

    CaseRunResult {
        name: name.to_owned(),
        description: case.description.clone(),
        report,
        wall_seconds: outcome.wall_seconds,
        skipped: None,
        empty_checks: empty_checks(&case),
    }
}

fn fail_case(
    name: &str,
    case: &Case,
    check: &'static str,
    detail: String,
    started: Instant,
) -> CaseRunResult {
    CaseRunResult {
        name: name.to_owned(),
        description: case.description.clone(),
        report: CaseReport {
            status: Status::Fail,
            findings: vec![Finding {
                check,
                passed: false,
                detail,
            }],
        },
        wall_seconds: started.elapsed().as_secs_f64(),
        skipped: None,
        empty_checks: Vec::new(),
    }
}

impl CaseRunResult {
    /// The case failed, but only for lines which our log never has: what the vehicles did is as it was to be.
    pub fn fails_by_words_only(&self) -> bool {
        let mut failed = self
            .report
            .findings
            .iter()
            .filter(|finding| !finding.passed)
            .peekable();
        self.report.status == Status::Fail
            && failed.peek().is_some()
            && failed.all(|finding| UNTOLD.iter().any(|words| finding.detail.contains(words)))
    }
}

/// The checks of a case that a line is missing which our log never has.
fn empty_checks(case: &Case) -> Vec<String> {
    let lacking = case.checks.iter().filter_map(|check| match check {
        Check::LogLacks { pattern, .. } => Some(pattern.0.as_str()),
        _ => None,
    });
    lacking
        .filter(|pattern| UNTOLD.iter().any(|words| pattern.contains(words)))
        .map(str::to_owned)
        .collect()
}

/// A case which panics fails by itself: the others go on, as they would with a program for each.
fn run_guarded(name: &str, run: impl FnOnce() -> CaseRunResult) -> CaseRunResult {
    let started = Instant::now();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|panic| {
        let text = (panic.downcast_ref::<String>().map(String::as_str))
            .or_else(|| panic.downcast_ref::<&str>().copied())
            .unwrap_or("no reason given");
        CaseRunResult {
            name: name.to_owned(),
            description: String::new(),
            report: CaseReport {
                status: Status::Fail,
                findings: vec![Finding {
                    check: "panic",
                    passed: false,
                    detail: text.to_owned(),
                }],
            },
            wall_seconds: started.elapsed().as_secs_f64(),
            skipped: None,
            empty_checks: Vec::new(),
        }
    })
}

/// Runs several cases in parallel within the configured concurrency and slow-case limits,
/// starting the longest cases first and invoking `on_done` as each finishes.
pub fn run_cases(
    game: &Arc<Layer>,
    cases_dir: &Path,
    requested: &[String],
    options: &SuiteOptions,
    on_done: &(dyn Fn(&CaseRunResult) + Sync),
) -> SuiteReport {
    let started = Instant::now();
    let explicit = !requested.is_empty();
    let names = if explicit {
        requested.to_vec()
    } else {
        list_cases(cases_dir).unwrap_or_default()
    };

    struct Job {
        name: String,
        slow: bool,
        sort_key: (bool, i64, i64),
    }

    let mut pending = Vec::new();
    let mut skipped_results = BTreeMap::new();

    for name in &names {
        let Ok(case) = load_case(cases_dir, name) else {
            pending.push(Job {
                name: name.clone(),
                slow: false,
                sort_key: (false, 0, 0),
            });
            continue;
        };
        if !explicit && !options.include_slow && case.slow {
            skipped_results.insert(
                name.clone(),
                CaseRunResult {
                    name: name.clone(),
                    description: case.description,
                    report: CaseReport {
                        status: Status::Pass,
                        findings: Vec::new(),
                    },
                    wall_seconds: 0.0,
                    skipped: Some("marked slow (pass --slow or name it)".into()),
                    empty_checks: Vec::new(),
                },
            );
            continue;
        }
        if options.no_assets && case.needs_models.is_some() {
            skipped_results.insert(
                name.clone(),
                CaseRunResult {
                    name: name.clone(),
                    description: case.description,
                    report: CaseReport {
                        status: Status::Pass,
                        findings: Vec::new(),
                    },
                    wall_seconds: 0.0,
                    skipped: Some(format!(
                        "needs models ({})",
                        case.needs_models.unwrap_or_default()
                    )),
                    empty_checks: Vec::new(),
                },
            );
            continue;
        }
        let sort_key = (
            case.slow,
            case.timeout.round() as i64,
            case.duration.unwrap_or(0.0).round() as i64,
        );
        pending.push(Job {
            name: name.clone(),
            slow: case.slow,
            sort_key,
        });
    }

    // Longest cases first, matching run.py.
    pending.sort_by(|a, b| b.sort_key.cmp(&a.sort_key).then_with(|| a.name.cmp(&b.name)));

    struct Queue {
        pending: Vec<Job>,
        slow_running: usize,
        done: BTreeMap<String, CaseRunResult>,
    }

    let queue = Mutex::new(Queue {
        pending,
        slow_running: 0,
        done: skipped_results,
    });
    let workers = options.jobs.max(1);
    let slow_limit = options.slow_limit.max(1);
    let usual_threads = if workers > 1 { 2 } else { 4 };
    let per_case_threads = Some(options.threads.unwrap_or(usual_threads));

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let job = {
                        let mut q = queue.lock().unwrap();
                        let next_idx = q
                            .pending
                            .iter()
                            .position(|job| !job.slow || q.slow_running < slow_limit);
                        match next_idx {
                            Some(idx) => {
                                let job = q.pending.remove(idx);
                                if job.slow {
                                    q.slow_running += 1;
                                }
                                Some(job)
                            }
                            None if q.pending.is_empty() => break,
                            None => None,
                        }
                    };
                    let Some(job) = job else {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        continue;
                    };
                    let case_opts = CaseRunOptions {
                        seed: options.seed.clone(),
                        no_assets: options.no_assets,
                        out_dir: options.out_dir.as_ref().map(|dir| dir.join(&job.name)),
                        threads: per_case_threads,
                        exit_when_stuck: options.exit_when_stuck,
                    };
                    let result = run_guarded(&job.name, || run_case(game, cases_dir, &job.name, &case_opts));
                    on_done(&result);
                    let mut q = queue.lock().unwrap();
                    if job.slow {
                        q.slow_running = q.slow_running.saturating_sub(1);
                    }
                    q.done.insert(job.name, result);
                }
            });
        }
    });

    let mut done = queue.into_inner().unwrap().done;
    let results = names.iter().filter_map(|name| done.remove(name)).collect();
    SuiteReport {
        results,
        wall_seconds: started.elapsed().as_secs_f64(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_can_fail_for_the_words_of_the_log_alone() {
        let finding = |check, detail: &str| Finding {
            check,
            passed: false,
            detail: detail.to_owned(),
        };
        let mut result = run_guarded("told", || panic!("nothing"));
        assert!(!result.fails_by_words_only());
        result.report.findings = vec![finding(
            "log_contains",
            "no log line matches /counted other axles/",
        )];
        assert!(result.fails_by_words_only());
        result
            .report
            .findings
            .push(finding("starts", "top speed 0.0 km/h, wanted 10"));
        assert!(!result.fails_by_words_only());
    }

    #[test]
    fn a_case_which_panics_fails_and_does_not_take_the_others_along() {
        let result = run_guarded("broken", || panic!("no such axle"));
        assert_eq!(result.report.status, Status::Fail);
        assert_eq!(result.report.findings[0].detail, "no such axle");
    }
}
