// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationtest.cpp
//! Running one scenery in unattended test mode, with `__test.result`, a dedicated wall-clock watchdog thread,
//! physics logs, black box and optional snapshots.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rsz_ai::scene::SignId;
use rsz_ai::{PhysicsLog, Telling, Told};
use rsz_core::{End, PlayerId, VehicleId};
use rsz_record::blackbox::LocalTime;
use rsz_record::trial::{Frame, Judge, RESULT_CELL, Source, TestOptions, TestResult, TestSettings, Verdict};
use rsz_text::Severity;
use rsz_vehicle::world::Notice;
use rsz_vehicle_def::fiz::Couplings;
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::Choice;

use super::ini::{default_test_seed, parse_ini, seed_of};
use super::logs::{log_train_samples, log_trains, write_outputs};
use super::tidings;
use super::words::{self, Teller};
use crate::happening::Happening;
use crate::load::ground::GroundDetail;
use crate::load::{Content, Watch, Wish};
use crate::record::Begin;
use crate::save::Saved;
use crate::sim::{FRAME, Simulation};

/// Interval \[s\] of simulation time between `test: sample at ...` lines in the log.
const TRAIN_SAMPLE_INTERVAL: f64 = 30.0;
/// Polling period of the wall-clock watchdog thread.
const WATCHDOG_POLL: Duration = Duration::from_millis(50);
/// Moving speed threshold \[m/s\] for `tested_trains_at_rest`, matching `simulationtest.cpp`.
const REST_SPEED_MPS: f64 = 0.01;
/// How long a run past its limit in real time may take to come to its end before the program is ended for it.
const STUCK_AFTER: Duration = Duration::from_secs(20);
/// The memory cell, written before the text of a scenery so that `__test.result` is there with -1 before anything else is read.
/// Without an end of line, or the lines of all faults of the scenery would be one too high.
const RESULT_CELL_NODE: &[u8] = b"node -1 0 __test.result memcell 0 0 0 __untold -1 0 none endmemcell ";
/// The text the cell has until the scenery writes one. The original makes the cell without a text, which a scenery can't: an empty
/// pair of quotes is no word, and the numbers would move up into its place.
const NOTHING_SAID: &str = "__untold";
/// The mark some editors begin a file with.
const BYTE_ORDER_MARK: &[u8] = b"\xef\xbb\xbf";

/// Configuration for running one scenery in test mode.
#[derive(Clone, Debug)]
pub struct TrialConfig {
    /// File name under `scenery/`, e.g. `td.scn` or `autotest_foo.scn`.
    pub scenery: String,
    /// Command-line test options (`--test-timeout`, `--test-wall-timeout`, `--test-no-assets`).
    pub options: TestOptions,
    /// Additional `eu07.ini` lines layered over the defaults.
    pub ini: Vec<String>,
    /// Explicit seed override (`-seed`); `None` uses `ini`'s `randomseed` or `seed_of("test")`.
    pub seed: Option<String>,
    /// Default physics log setting when `ini` does not specify `physicslog`.
    pub physics_log: bool,
    /// Write a `.blackbox` recording into `out_dir` when `ini` does not disable `blackbox`.
    pub black_box: bool,
    /// Directory for outputs (`log.txt`, `errors.txt`, `<vehicle>.dat`, `.blackbox`).
    pub out_dir: Option<PathBuf>,
    /// Snapshots to write when simulation time reaches each timestamp `(seconds, path)`.
    pub snapshots_at: Vec<(f64, PathBuf)>,
    /// Optional snapshot file to restore before running.
    pub load_snapshot: Option<PathBuf>,
    /// Number of physics worker threads for this simulation (`None` keeps the default).
    pub threads: Option<usize>,
    /// The program is ended if the run hangs: past the limit in real time, and still not back 20 s later. As the original does,
    /// for a thread which hangs can't be stopped. Only for programs which do nothing but run tests.
    pub exit_when_stuck: bool,
}

impl Default for TrialConfig {
    fn default() -> Self {
        Self {
            scenery: String::new(),
            options: TestOptions {
                enabled: true,
                ..TestOptions::default()
            },
            ini: Vec::new(),
            seed: None,
            physics_log: true,
            black_box: true,
            out_dir: None,
            snapshots_at: Vec::new(),
            load_snapshot: None,
            threads: Some(2),
            exit_when_stuck: false,
        }
    }
}

/// Outcome of a single test-mode scenery run.
#[derive(Clone, Debug)]
pub struct TrialOutcome {
    /// How and why the test ended.
    pub verdict: Verdict,
    /// Exit code matching MaSzyna's test mode (0, 10..=15).
    pub exit_code: i32,
    /// The formatted `test: ...` summary line.
    pub line: String,
    /// Simulation time reached \[s\].
    pub sim_seconds: f64,
    /// Real wall-clock time spent \[s\], loading included.
    pub wall_seconds: f64,
    /// Collected log text of the run.
    pub log: String,
    /// Collected error lines of the run.
    pub errors: Vec<String>,
    /// Path to the written black box recording, if any.
    pub blackbox: Option<PathBuf>,
    /// The scenery as it was read, of a run which took a snapshot.
    pub(crate) content: Option<Arc<Content>>,
}

/// How the names of the layers begin which have nothing but a scenery with the cell of the result.
pub(crate) const RESULT_CELL_LAYER: &str = "trial-result-cell-";

/// Ensures the scenery has `__test.result` declared with `-1` before it is read by layering a temporary overlay
/// over `files`. Returns the augmented [`Vfs`] and the temporary directory guard that keeps the overlay alive.
pub(crate) fn with_result_cell(
    files: &Vfs,
    scenery: &str,
) -> Result<(Vfs, Option<tempfile::TempDir>), String> {
    let rel = format!("scenery/{scenery}");
    let Some(file) = files.find(&rel) else {
        return Err(format!("the scenery {scenery} was not found"));
    };
    let bytes = file
        .read()
        .map_err(|error| format!("failed to read {rel}: {error}"))?;
    let (mark, text) = match bytes.strip_prefix(BYTE_ORDER_MARK) {
        Some(text) => (BYTE_ORDER_MARK, text),
        None => (&b""[..], &bytes[..]),
    };
    let patched = [mark, RESULT_CELL_NODE, text].concat();

    let dir = tempfile::tempdir().map_err(|error| format!("cannot create overlay folder: {error}"))?;
    let dest = dir.path().join("scenery").join(scenery);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("cannot prepare overlay folder: {error}"))?;
    }
    fs::write(&dest, patched).map_err(|error| format!("cannot write overlay scenery: {error}"))?;

    let mut layers = files.layers().to_vec();
    let overlay_id = format!("{RESULT_CELL_LAYER}{}", std::process::id());
    let layer = Layer::scan(LayerSource::addon(overlay_id, dir.path()))
        .map_err(|error| format!("cannot scan overlay layer: {error}"))?;
    layers.push(Arc::new(layer));
    let vfs = Vfs::new(layers).map_err(|error| format!("cannot mount overlay VFS: {error}"))?;
    Ok((vfs, Some(dir)))
}

/// Dedicated wall-clock watchdog thread that ends a hung or slow test run once `limit` real seconds elapse.
struct Watchdog {
    done: Arc<AtomicBool>,
    limit_bits: Arc<std::sync::atomic::AtomicU64>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Watchdog {
    fn start(
        started: Instant,
        limit: f64,
        judge: Arc<Mutex<Judge>>,
        timed_out: Arc<AtomicBool>,
        load_watch: Watch,
        exit_when_stuck: bool,
    ) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let limit_bits = Arc::new(std::sync::atomic::AtomicU64::new(limit.to_bits()));
        let done_bg = Arc::clone(&done);
        let limit_bg = Arc::clone(&limit_bits);
        let handle = std::thread::Builder::new()
            .name("rsz-trial-watchdog".into())
            .spawn(move || {
                while !done_bg.load(Ordering::Relaxed) {
                    let current_limit = f64::from_bits(limit_bg.load(Ordering::Relaxed));
                    if current_limit > 0.0 && started.elapsed().as_secs_f64() >= current_limit {
                        let elapsed = started.elapsed().as_secs_f64();
                        if let Ok(mut guard) = judge.lock() {
                            let _ = guard.wall_clock(elapsed, current_limit);
                        }
                        timed_out.store(true, Ordering::Release);
                        load_watch.stop();
                        if exit_when_stuck {
                            end_if_stuck(&done_bg, &judge);
                        }
                        break;
                    }
                    std::thread::sleep(WATCHDOG_POLL);
                }
            })
            .ok();
        Self {
            done,
            limit_bits,
            handle,
        }
    }

    fn set_limit(&self, limit: f64) {
        self.limit_bits.store(limit.to_bits(), Ordering::Relaxed);
    }

    fn stop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Waits for the run to end, and ends the program if it doesn't: whoever started it learns that it hangs, and doesn't wait for ever.
fn end_if_stuck(done: &AtomicBool, judge: &Mutex<Judge>) {
    let since = Instant::now();
    while since.elapsed() < STUCK_AFTER {
        if done.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(WATCHDOG_POLL);
    }
    let (line, code) = match judge.try_lock() {
        Ok(judge) => (judge.line(), judge.exit_code()),
        Err(_) => (None, TestResult::Timeout.exit_code()),
    };
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{}", line.unwrap_or_default());
    let _ = writeln!(out, "test: the run hangs, the program is ended");
    let _ = out.flush();
    std::process::exit(code);
}

/// Checks whether a vehicle belongs to the tested trains (the consists of `test.vehicle`, or every vehicle without it).
fn is_tested_vehicle(simulation: &Simulation, vehicle: VehicleId, settings: &TestSettings) -> bool {
    if settings.vehicles.is_empty() {
        return true;
    }
    let world = simulation.vehicles();
    settings.vehicles.iter().any(|name| {
        world
            .vehicles()
            .find(|v| v.name().eq_ignore_ascii_case(name))
            .is_some_and(|root| {
                world
                    .train(root.id(), End::Front, Couplings::COUPLER)
                    .iter()
                    .any(|(id, _)| *id == vehicle)
            })
    })
}

/// Checks whether every vehicle of the tested trains is standing still (`|v| <= 0.01 m/s`).
fn tested_trains_at_rest(simulation: &Simulation, settings: &TestSettings) -> bool {
    let world = simulation.vehicles();
    let fleet = world.fleet();
    let is_moving = |id: VehicleId| {
        fleet
            .vehicle(id)
            .is_some_and(|body| body.state.body.velocity.abs() > REST_SPEED_MPS)
    };
    if settings.vehicles.is_empty() {
        return !world.ids().into_iter().any(is_moving);
    }
    for name in &settings.vehicles {
        if let Some(root) = world.vehicles().find(|v| v.name().eq_ignore_ascii_case(name)) {
            for (member, _) in world.train(root.id(), End::Front, Couplings::COUPLER) {
                if is_moving(member) {
                    return false;
                }
            }
        }
    }
    true
}

fn finish_error(
    started: Instant,
    mut log: String,
    mut errors: Vec<String>,
    reason: String,
    out_dir: Option<&Path>,
) -> TrialOutcome {
    let mut judge = Judge::new();
    judge.end(Verdict {
        result: TestResult::Error,
        reason: reason.clone(),
    });
    let line = judge
        .line()
        .unwrap_or_else(|| format!("test: error (exit code 14) after 0.0 s of simulation time: {reason}"));
    let _ = writeln!(log, "{line}");
    errors.push(line.clone());
    write_outputs(out_dir, &log, &errors);
    TrialOutcome {
        verdict: judge.verdict().cloned().unwrap_or(Verdict {
            result: TestResult::Error,
            reason,
        }),
        exit_code: judge.exit_code(),
        line,
        sim_seconds: 0.0,
        wall_seconds: started.elapsed().as_secs_f64(),
        log,
        errors,
        blackbox: None,
        content: None,
    }
}

/// Runs a single scenery in unattended test mode.
pub fn run_scenery(files: Vfs, config: &TrialConfig) -> TrialOutcome {
    let started = Instant::now();
    let mut log = String::new();
    let mut errors = Vec::new();

    if config.scenery.is_empty() {
        return finish_error(
            started,
            log,
            errors,
            "no scenery given".into(),
            config.out_dir.as_deref(),
        );
    }

    let mut parsed = parse_ini(&config.ini, &config.options, config.physics_log);
    for fault in &parsed.faults {
        let _ = writeln!(log, "test: setting warning: {fault}");
    }
    if let Some(threads) = config.threads {
        parsed.rules.threads = Some(threads);
    }

    let loaded_snapshot = match &config.load_snapshot {
        Some(path) => match fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Saved::from_bytes(&bytes).map_err(|e| e.to_string()))
        {
            Ok(saved) => Some(saved),
            Err(why) => {
                return finish_error(
                    started,
                    log,
                    errors,
                    format!("failed to load snapshot {}: {why}", path.display()),
                    config.out_dir.as_deref(),
                );
            }
        },
        None => None,
    };

    let seed = config
        .seed
        .as_deref()
        .map(seed_of)
        .or(parsed.seed)
        .or_else(|| loaded_snapshot.as_ref().map(|saved| saved.seed))
        .unwrap_or_else(default_test_seed);

    let judge = Arc::new(Mutex::new(Judge::new()));
    let timed_out = Arc::new(AtomicBool::new(false));
    let load_watch = Watch::new();
    let mut watchdog = Watchdog::start(
        started,
        parsed.test.wall_clock_limit(),
        Arc::clone(&judge),
        Arc::clone(&timed_out),
        load_watch.clone(),
        config.exit_when_stuck,
    );

    let (vfs, _overlay_guard) = match with_result_cell(&files, &config.scenery) {
        Ok(ok) => ok,
        Err(why) => {
            watchdog.stop();
            return finish_error(started, log, errors, why, config.out_dir.as_deref());
        }
    };

    let wish = Wish {
        scenery: config.scenery.clone(),
        seed,
        ground: if parsed.test.no_assets {
            GroundDetail::None
        } else {
            GroundDetail::Walk
        },
        vehicle_models: !parsed.test.no_assets,
        // the weather mustn't decide the result, unless the scenery describes it
        weather: Some(Choice::Scenery),
        without_road_traffic: (parsed.test.no_assets && !parsed.test.road_traffic)
            .then(|| parsed.test.vehicles.clone()),
        ..Wish::default()
    };

    let content = match Content::load(vfs, &wish, &load_watch) {
        Ok(content) => content,
        Err(error) => {
            watchdog.stop();
            if timed_out.load(Ordering::Acquire) {
                let guard = judge.lock().unwrap();
                let line = guard.line().unwrap_or_default();
                let verdict = guard.verdict().cloned().unwrap_or(Verdict {
                    result: TestResult::Timeout,
                    reason: "wall timeout during loading".into(),
                });
                let code = guard.exit_code();
                let _ = writeln!(log, "{line}");
                errors.push(line.clone());
                write_outputs(config.out_dir.as_deref(), &log, &errors);
                return TrialOutcome {
                    verdict,
                    exit_code: code,
                    line,
                    sim_seconds: 0.0,
                    wall_seconds: started.elapsed().as_secs_f64(),
                    log,
                    errors,
                    blackbox: None,
                    content: None,
                };
            }
            return finish_error(
                started,
                log,
                errors,
                format!("failed to load scenery {}: {error}", config.scenery),
                config.out_dir.as_deref(),
            );
        }
    };

    for fault in &content.report.faults {
        if fault.severity == Severity::Error {
            errors.push(format!("{}: {}", fault.at, fault.message));
        }
    }

    if content.road_vehicles_left_out > 0 {
        let _ = writeln!(
            log,
            "test: {} road vehicles left out (test.roadtraffic)",
            content.road_vehicles_left_out
        );
    }

    // Apply `test.*` keys from the scenery's `config` blocks (command line still wins).
    let mut settings = parsed.test;
    let config_words: Vec<&str> = content.config.iter().map(String::as_str).collect();
    for fault in settings.read(config_words, Source::Scenery) {
        let _ = writeln!(log, "test: scenery config: {fault}");
    }
    if settings.step > 0.0 && (settings.frame_step() - FRAME).abs() > 1e-9 {
        let _ = writeln!(log, "test: test.step is left out, a frame is always {FRAME:.2} s");
    }
    // Update watchdog limit in case the scenery changed test.timeout / test.wall_timeout.
    watchdog.set_limit(settings.wall_clock_limit());

    let mut simulation = match loaded_snapshot {
        Some(saved) => match Simulation::restore_told(&content, &saved) {
            Ok((sim, remarks)) => {
                for remark in &remarks {
                    let _ = writeln!(log, "snapshot: {}", words::of_snapshot(remark));
                }
                // the first remark is that the scenery has changed, each of the others that something has no place in it now
                let left_out = remarks.len().saturating_sub(1);
                let _ = writeln!(
                    log,
                    "snapshot: loaded, the simulation goes on from {:.2} s: {} vehicles put in place, {left_out} left out",
                    sim.time(),
                    sim.vehicles().ids().len(),
                );
                let made = Simulation::new(&content, saved.rules.clone());
                if let Some(text) = tidings::couplings(&made, &sim) {
                    let _ = writeln!(log, "snapshot: {text}");
                }
                sim
            }
            Err(error) => {
                watchdog.stop();
                return finish_error(
                    started,
                    log,
                    errors,
                    format!(
                        "failed to restore snapshot: {}",
                        words::of_snapshot(&error.to_string())
                    ),
                    config.out_dir.as_deref(),
                );
            }
        },
        None => Simulation::new(&content, parsed.rules),
    };

    let vehicle_count = simulation.vehicles().ids().len();
    {
        let mut guard = judge.lock().unwrap();
        if guard.verdict().is_none() {
            let begun = Judge::begin(&settings, vehicle_count, |name| {
                simulation
                    .vehicles()
                    .vehicles()
                    .any(|v| v.name().eq_ignore_ascii_case(name))
            });
            if let Some(verdict) = begun.verdict().cloned() {
                guard.end(verdict);
            }
        }
    }

    let tested_label = if settings.vehicles.is_empty() {
        "every vehicle".to_owned()
    } else {
        format!("the consists of {}", settings.vehicles.join(" "))
    };
    let wall_limit = settings.wall_clock_limit();
    let _ = writeln!(
        log,
        "test: started, testing {tested_label}, timeout {:.0} s, real time limit {}, standstill {:.0} s{}{}{}{}",
        settings.timeout,
        if wall_limit > 0.0 {
            format!("{wall_limit:.0} s")
        } else {
            "none".to_owned()
        },
        settings.standstill,
        if settings.pass_on_standstill {
            ", standstill passes"
        } else {
            ""
        },
        if settings.fail_if_stop_overran {
            ""
        } else {
            ", signals passed at danger allowed"
        },
        if settings.no_movement_before_pass {
            ""
        } else {
            ", pass without waiting for a stop"
        },
        if settings.fail_on_derailment {
            ", a derailment fails"
        } else {
            ""
        },
    );

    // Prepare physics logs and black box if requested.
    let write_bbx = parsed
        .black_box
        .unwrap_or(config.black_box && parsed.physics_log != PhysicsLog::Off);
    if let Some(out_dir) = &config.out_dir {
        let _ = fs::create_dir_all(out_dir);
        if parsed.physics_log != PhysicsLog::Off
            && let Err(error) = simulation.records_mut().begin_tapes(out_dir)
        {
            let _ = writeln!(log, "test: cannot start physics logs: {error}");
        }
        if write_bbx {
            let begin = Begin {
                player: PlayerId(0),
                folder: Some(out_dir.clone()),
                local: LocalTime::now(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                odometers: None,
            };
            if let Err(error) = simulation.begin_recording(&begin) {
                let _ = writeln!(log, "test: cannot start black box: {error}");
            }
        }
    }

    for text in tidings::scene(&simulation, &content, parsed.debug_log) {
        words::line(&mut log, simulation.time(), &text);
    }
    let mut teller = Teller::new(&simulation);
    simulation.log_events();
    let result_cell = content.program.cell(RESULT_CELL);
    let mut next_sample = 0.0;
    let mut pending_snapshots: Vec<(f64, PathBuf)> = config.snapshots_at.clone();
    pending_snapshots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut snap_index = 0;

    // Save any snapshot requested at or before starting simulation time (e.g. resaving right after restore).
    while snap_index < pending_snapshots.len() && simulation.time() + 1e-9 >= pending_snapshots[snap_index].0
    {
        let (_, path) = &pending_snapshots[snap_index];
        if let Err(why) = write_snapshot(&mut simulation, path) {
            let _ = writeln!(log, "test: failed to write snapshot {}: {why}", path.display());
        }
        snap_index += 1;
    }

    // Main simulation loop.
    loop {
        if timed_out.load(Ordering::Acquire) {
            break;
        }
        {
            let guard = judge.lock().unwrap();
            if guard.verdict().is_some() {
                break;
            }
        }

        simulation.step();

        let now = simulation.time();
        for text in simulation.take_event_log() {
            words::line(&mut log, now, &text);
        }
        for happening in simulation.take_happenings() {
            match happening {
                Happening::Accident(notice) => {
                    for text in teller.accident(&simulation, &notice) {
                        words::line(&mut log, now, &text);
                    }
                    if let Notice::Derailed { vehicle, notice } = notice {
                        let tested = is_tested_vehicle(&simulation, vehicle, &settings);
                        let mut guard = judge.lock().unwrap();
                        if guard.derailed(&notice, tested, &settings).is_none() && tested {
                            let text = format!(
                                "test: {} at {:.1} s, allowed by test.fail_on_derailment",
                                notice.describe(),
                                guard.time()
                            );
                            words::line(&mut log, now, &text);
                        }
                    }
                }
                Happening::Driver(Telling {
                    by,
                    what: Told::PassedAtDanger(sign),
                }) => {
                    let vehicle = simulation.vehicles().vehicle(by);
                    let vehicle = vehicle.map_or("(none)", |vehicle| vehicle.name());
                    let signal = match sign {
                        SignId::Event(event) => {
                            let name = content.program.event_name(event);
                            name.map_or("(none)", |name| &**name).to_owned()
                        }
                        SignId::Road(track, _) => {
                            let track = simulation.network().track(track);
                            let name = track.and_then(|track| track.name.as_deref());
                            name.unwrap_or("(none)").to_owned()
                        }
                    };
                    let mut guard = judge.lock().unwrap();
                    if guard
                        .signal_passed_at_danger(vehicle, &signal, &settings)
                        .is_none()
                    {
                        let text = format!(
                            "test: {vehicle} passed signal {signal} at danger at {:.1} s, allowed by test.fail_if_stop_overran",
                            guard.time()
                        );
                        words::line(&mut log, now, &text);
                    }
                }
                Happening::Script { error, text } => {
                    words::line(&mut log, now, &format!("script: {text}"));
                    if error {
                        errors.push(format!("script: {text}"));
                    }
                }
                Happening::Message(text) => words::line(&mut log, now, &format!("message: {text}")),
                happening => {
                    if let Some(text) = teller.happened(&simulation, &happening) {
                        words::line(&mut log, now, &text);
                    }
                }
            }
        }
        for text in teller.power(&simulation) {
            words::line(&mut log, now, &text);
        }
        for text in teller.off_track(&simulation, now) {
            words::line(&mut log, now, &text);
        }

        // Write scheduled snapshots once simulation time reaches their timestamp.
        while snap_index < pending_snapshots.len()
            && simulation.time() + 1e-9 >= pending_snapshots[snap_index].0
        {
            let (_, path) = &pending_snapshots[snap_index];
            if let Err(why) = write_snapshot(&mut simulation, path) {
                let _ = writeln!(log, "test: failed to write snapshot {}: {why}", path.display());
            }
            snap_index += 1;
        }

        // Evaluate end conditions for this frame.
        let cell_state = result_cell.and_then(|id| simulation.events().cell(id));
        let reported = cell_state.map(|c| c.values[0]);
        let reason = cell_state.map_or("", |c| &*c.text);
        let reason = if reason == NOTHING_SAID { "" } else { reason };
        let at_rest = tested_trains_at_rest(&simulation, &settings);

        let (verdict_now, pass_requested_now, elapsed_sim) = {
            let mut guard = judge.lock().unwrap();
            let before_req = guard.pass_requested();
            let v = guard
                .frame(
                    &Frame {
                        delta: FRAME,
                        reported,
                        reason,
                        at_rest,
                    },
                    &settings,
                )
                .is_some();
            let newly_req = guard.pass_requested() && !before_req;
            (v, newly_req, guard.time())
        };

        if elapsed_sim >= next_sample {
            log_train_samples(&simulation, elapsed_sim, &mut log);
            next_sample += TRAIN_SAMPLE_INTERVAL;
        }
        if pass_requested_now {
            let suffix = if reason.is_empty() {
                String::new()
            } else {
                format!(" ({reason})")
            };
            let _ = writeln!(
                log,
                "test: pass requested at {elapsed_sim:.1} s{suffix}, waiting for the tested trains to stop"
            );
        }
        if verdict_now {
            break;
        }
    }

    watchdog.stop();
    log_trains(&simulation, &mut log);

    let tape_errors = simulation.records_mut().end_tapes();
    for (file, err) in tape_errors {
        let _ = writeln!(log, "test: physics log {file}: {err}");
    }
    let blackbox = simulation.records_mut().end().and_then(|ended| ended.path);

    let (verdict, exit_code, line, sim_seconds) = {
        let mut guard = judge.lock().unwrap();
        if guard.verdict().is_none() {
            guard.end(Verdict {
                result: TestResult::Error,
                reason: "run ended without a verdict".into(),
            });
        }
        let line = guard.line().unwrap_or_default();
        (
            guard.verdict().cloned().unwrap(),
            guard.exit_code(),
            line,
            guard.time(),
        )
    };
    let _ = writeln!(log, "{line}");
    if verdict.result != TestResult::Pass {
        errors.push(line.clone());
    }
    write_outputs(config.out_dir.as_deref(), &log, &errors);

    TrialOutcome {
        verdict,
        exit_code,
        line,
        sim_seconds,
        wall_seconds: started.elapsed().as_secs_f64(),
        log,
        errors,
        blackbox,
        content: (!config.snapshots_at.is_empty()).then_some(content),
    }
}

fn write_snapshot(simulation: &mut Simulation, path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let saved = simulation.save().map_err(|e| e.to_string())?;
    let bytes = saved.to_bytes().map_err(|e| e.to_string())?;
    let tmp = path.with_extension("snapshot.tmp");
    fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}
