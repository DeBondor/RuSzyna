// SPDX-License-Identifier: MPL-2.0
//! The `rsz-check test` subcommand: runs one scenery in unattended test mode, or a suite of C++-compatible scenario
//! cases (`cases/*.json`) in parallel within a memory budget.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use clap::Args;
use rsz_record::trial::{Status, TestOptions};
use rsz_sim::trial::{CaseRunResult, SuiteOptions, TrialConfig, run_cases, run_scenery};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// Runs a scenery in unattended test mode, or a suite of scenario case files (`cases/*.json`).
#[derive(Args, Debug)]
pub struct TestArgs {
    /// The folder of the MaSzyna installation (never modified).
    #[arg(long, value_name = "FOLDER", env = "RSZ_MASZYNA_DIR")]
    pub game: Option<PathBuf>,
    /// Extra folder layered over `--game` (repeatable, last on top).
    #[arg(long, value_name = "FOLDER")]
    pub addon: Vec<PathBuf>,
    /// Run one scenery by its filename under `scenery/`, e.g. `td.scn`.
    #[arg(long, value_name = "NAME", conflicts_with = "cases")]
    pub scenery: Option<String>,
    /// Run scenario case files (`<name>.json`) from this directory.
    #[arg(long, value_name = "FOLDER")]
    pub cases: Option<PathBuf>,
    /// Override simulation timeout in seconds (`--test-timeout`).
    #[arg(long = "test-timeout", value_name = "SECONDS")]
    pub test_timeout: Option<f64>,
    /// Override wall-clock timeout in seconds (`--test-wall-timeout`).
    #[arg(long = "test-wall-timeout", value_name = "SECONDS")]
    pub test_wall_timeout: Option<f64>,
    /// Skip models, textures and terrain (`--test-no-assets`).
    #[arg(long = "no-assets", alias = "test-no-assets")]
    pub no_assets: bool,
    /// Override RNG seed (integer or word, matching MaSzyna's `seed_of`).
    #[arg(long, value_name = "SEED")]
    pub seed: Option<String>,
    /// Extra `eu07.ini` line for single-scenery mode (repeatable).
    #[arg(long, value_name = "LINE")]
    pub ini: Vec<String>,
    /// File with extra `eu07.ini` lines for single-scenery mode.
    #[arg(long = "ini-file", value_name = "FILE")]
    pub ini_file: Option<PathBuf>,
    /// Folder for output files (`log.txt`, `<vehicle>.dat`, `.blackbox`).
    #[arg(long, value_name = "FOLDER")]
    pub out: Option<PathBuf>,
    /// Disable `<vehicle>.dat` physics logs in single-scenery mode.
    #[arg(long = "no-physicslog")]
    pub no_physicslog: bool,
    /// Disable `.blackbox` recording in single-scenery mode.
    #[arg(long = "no-blackbox")]
    pub no_blackbox: bool,
    /// Save a snapshot at `SECONDS=FILE` (repeatable, single-scenery mode).
    #[arg(long = "snapshot-at", value_name = "SECONDS=FILE", value_parser = parse_snapshot_at)]
    pub snapshot_at: Vec<(f64, PathBuf)>,
    /// Restore a snapshot before running (single-scenery mode).
    #[arg(long = "load-snapshot", value_name = "FILE")]
    pub load_snapshot: Option<PathBuf>,
    /// Maximum cases running at once. Without it: as many as the free memory and half the processors allow, 4 at most.
    #[arg(short = 'j', long)]
    pub jobs: Option<usize>,
    /// Maximum `slow` cases running at once (default 1).
    #[arg(long = "slow-limit", default_value_t = 1)]
    pub slow_limit: usize,
    /// Include `slow` cases when running all cases in `--cases`.
    #[arg(long)]
    pub slow: bool,
    /// Physics worker threads per simulation (default 2).
    #[arg(long, default_value_t = 2)]
    pub threads: usize,
    /// Specific case names (stems or paths) to run from `--cases`.
    pub names: Vec<String>,
}

/// Memory a case on a small scenery is reckoned with \[bytes\].
const MEMORY_OF_CASE: u64 = 1 << 30;
/// Memory left to the other programs of the computer \[bytes\].
const MEMORY_LEFT: u64 = 2 << 30;
/// More at once than this has to be asked for.
const MOST_JOBS: usize = 4;

/// How many cases may run at once on a computer with so much free memory and so many processors.
fn jobs_for(free: u64, processors: usize) -> usize {
    let fitting = usize::try_from(free.saturating_sub(MEMORY_LEFT) / MEMORY_OF_CASE).unwrap_or(MOST_JOBS);
    fitting.min(processors / 2).clamp(1, MOST_JOBS)
}

fn jobs_here() -> usize {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    let processors = std::thread::available_parallelism().map_or(2, usize::from);
    jobs_for(system.available_memory(), processors)
}

fn parse_snapshot_at(spec: &str) -> Result<(f64, PathBuf), String> {
    let (secs, path) = spec
        .split_once('=')
        .ok_or_else(|| "expected SECONDS=FILE, e.g. 30=first.snapshot".to_owned())?;
    let seconds: f64 = secs
        .trim()
        .parse()
        .map_err(|_| format!("invalid snapshot time '{secs}'"))?;
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(format!("snapshot time must be finite and >= 0, got '{secs}'"));
    }
    if path.trim().is_empty() {
        return Err("snapshot path cannot be empty".to_owned());
    }
    Ok((seconds, PathBuf::from(path.trim())))
}

/// Runs `rsz-check test` and returns the exit code.
pub fn run(args: &TestArgs) -> ExitCode {
    match run_inner(args) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "rsz-check test: {error}");
            ExitCode::from(14)
        }
    }
}

fn run_inner(args: &TestArgs) -> Result<u8, Box<dyn std::error::Error>> {
    if let Some(scenery) = &args.scenery {
        return run_single(args, scenery);
    }
    if let Some(cases_dir) = &args.cases {
        return run_suite(args, cases_dir);
    }
    Err("give --scenery <NAME> to run one scenery, or --cases <FOLDER> to run scenario cases".into())
}

fn check_out_outside_game(out: Option<&Path>, game: Option<&Path>) -> Result<(), Box<dyn std::error::Error>> {
    let (Some(out), Some(game)) = (out, game) else {
        return Ok(());
    };
    let parent = if out.exists() {
        out.to_path_buf()
    } else {
        out.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf()
    };
    if let (Ok(parent), Ok(game)) = (parent.canonicalize(), game.canonicalize())
        && parent.starts_with(&game)
    {
        return Err("outputs cannot be written inside the MaSzyna installation".into());
    }
    Ok(())
}

fn run_single(args: &TestArgs, scenery: &str) -> Result<u8, Box<dyn std::error::Error>> {
    check_out_outside_game(args.out.as_deref(), args.game.as_deref())?;
    let mut layers = Vec::new();
    if let Some(game) = &args.game {
        layers.push(Arc::new(Layer::scan(LayerSource::installation(game))?));
    }
    for (i, addon) in args.addon.iter().enumerate() {
        let id = format!("addon-{}", i + 1);
        layers.push(Arc::new(Layer::scan(LayerSource::addon(id, addon))?));
    }
    if layers.is_empty() {
        return Err("give --game or --addon".into());
    }
    let files = Vfs::new(layers)?;

    let mut ini = Vec::new();
    if let Some(ini_file) = &args.ini_file {
        let text = std::fs::read_to_string(ini_file)?;
        ini.extend(text.lines().map(ToOwned::to_owned));
    }
    ini.extend(args.ini.iter().cloned());

    let outcome = run_scenery(
        files,
        &TrialConfig {
            scenery: scenery.to_owned(),
            options: TestOptions {
                enabled: true,
                timeout: args.test_timeout,
                wall_timeout: args.test_wall_timeout,
                no_assets: args.no_assets,
            },
            ini,
            seed: args.seed.clone(),
            physics_log: !args.no_physicslog,
            black_box: !args.no_blackbox,
            out_dir: args.out.clone(),
            snapshots_at: args.snapshot_at.clone(),
            load_snapshot: args.load_snapshot.clone(),
            threads: Some(args.threads.max(1)),
            exit_when_stuck: true,
        },
    );
    let _ = writeln!(std::io::stdout(), "{}", outcome.line);
    Ok(u8::try_from(outcome.exit_code).unwrap_or(14))
}

fn run_suite(args: &TestArgs, cases_dir: &Path) -> Result<u8, Box<dyn std::error::Error>> {
    let game = args
        .game
        .as_deref()
        .ok_or("--cases requires --game <FOLDER> (or RSZ_MASZYNA_DIR)")?;
    check_out_outside_game(args.out.as_deref(), Some(game))?;

    let base = Arc::new(Layer::scan(LayerSource::installation(game))?);
    let requested: Vec<String> = args
        .names
        .iter()
        .map(|name| {
            Path::new(name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone())
        })
        .collect();

    let out_lock = Mutex::new(());
    let report = run_cases(
        &base,
        cases_dir,
        &requested,
        &SuiteOptions {
            jobs: args.jobs.unwrap_or_else(jobs_here).max(1),
            slow_limit: args.slow_limit.max(1),
            include_slow: args.slow || !requested.is_empty(),
            no_assets: args.no_assets,
            threads: Some(args.threads.max(1)),
            seed: args.seed.clone(),
            out_dir: args.out.clone(),
            exit_when_stuck: true,
        },
        &|result| {
            let _guard = out_lock.lock().unwrap();
            let mut out = std::io::stdout();
            print_case_result(&mut out, result);
            let _ = out.flush();
        },
    );

    let mut out = std::io::stdout();
    let (mut passed, mut failed, mut xfailed, mut xpassed, mut skipped) = (0, 0, 0, 0, 0);
    let words = report
        .results
        .iter()
        .filter(|result| result.fails_by_words_only())
        .count();
    for result in &report.results {
        if result.skipped.is_some() {
            print_case_result(&mut out, result);
            skipped += 1;
        } else {
            match result.report.status {
                Status::Pass => passed += 1,
                Status::Fail => failed += 1,
                Status::ExpectedFailure => xfailed += 1,
                Status::UnexpectedPass => xpassed += 1,
            }
        }
    }
    let _ = writeln!(
        out,
        "\n{passed}/{} passed, {failed} failed ({words} of them only for lines our log never has), {xfailed} xfail, {xpassed} xpass, {skipped} skipped ({:.1}s)",
        report.results.len(),
        report.wall_seconds,
    );
    Ok(if report.is_good() { 0 } else { 1 })
}

fn print_case_result(out: &mut dyn Write, result: &CaseRunResult) {
    if let Some(reason) = &result.skipped {
        let _ = writeln!(out, "SKIP  {} ({reason})", result.name);
        return;
    }
    let label = match result.report.status {
        Status::Pass => "PASS ",
        Status::Fail if result.fails_by_words_only() => "WORDS",
        Status::Fail => "FAIL ",
        Status::ExpectedFailure => "XFAIL",
        Status::UnexpectedPass => "XPASS",
    };
    let _ = writeln!(
        out,
        "{label} {} ({:.1}s) — {}",
        result.name, result.wall_seconds, result.description
    );
    for pattern in &result.empty_checks {
        let _ = writeln!(
            out,
            "      [log_lacks] says nothing, as our log never has it: {pattern}"
        );
    }
    if matches!(result.report.status, Status::Fail | Status::UnexpectedPass) {
        for finding in &result.report.findings {
            if !finding.passed {
                let _ = writeln!(out, "      [{}] {}", finding.check, finding.detail);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_cases_at_once_as_there_is_room_for() {
        assert_eq!(jobs_for(0, 24), 1);
        assert_eq!(jobs_for(5 << 30, 24), 3);
        assert_eq!(jobs_for(64 << 30, 24), MOST_JOBS);
        assert_eq!(jobs_for(64 << 30, 4), 2);
        assert_eq!(jobs_for(64 << 30, 1), 1);
    }

    #[test]
    fn snapshot_at_spec_parses() {
        let (secs, path) = parse_snapshot_at("30.5=out/first.snapshot").unwrap();
        assert_eq!(secs, 30.5);
        assert_eq!(path, PathBuf::from("out/first.snapshot"));
        assert!(parse_snapshot_at("notanumber=a").is_err());
        assert!(parse_snapshot_at("-1=a").is_err());
        assert!(parse_snapshot_at("10=").is_err());
        assert!(parse_snapshot_at("10").is_err());
    }
}
