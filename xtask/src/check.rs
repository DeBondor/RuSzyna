// SPDX-License-Identifier: MPL-2.0
//! `check` and `test`: the same steps on a developer's computer and in CI.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::licenses;
use crate::workspace::{Result, Workspace};

#[derive(clap::Args)]
pub struct CheckArgs {
    /// Only these crates instead of all of them.
    #[arg(short, long, value_name = "CRATE")]
    package: Vec<String>,
    /// Only the workspace of the launcher, which takes long to build and is left out otherwise.
    #[arg(long, conflicts_with = "package")]
    launcher: bool,
    /// Fail when Cargo.lock would have to change, as CI does.
    #[arg(long)]
    locked: bool,
}

#[derive(clap::Args)]
pub struct TestArgs {
    /// The crate, or nothing for all of them.
    pub package: Option<String>,
    /// Also the tests on the real installation, which RSZ_MASZYNA_DIR points to.
    #[arg(long)]
    pub real: bool,
    /// Passed to the test program: a part of the names of the tests to run, `--nocapture` and so on.
    #[arg(last = true)]
    pub rest: Vec<String>,
}

/// How many tests ended in which way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tally {
    passed: u64,
    failed: u64,
    ignored: u64,
    failures: Vec<String>,
}

impl Tally {
    /// Takes in a line printed by a test program.
    fn read(&mut self, line: &str) {
        if let Some(counts) = line.strip_prefix("test result: ") {
            // "ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s"
            let counts = counts.split_once(". ").map_or(counts, |(_, rest)| rest);
            for part in counts.split("; ") {
                let Some((number, what)) = part.trim().split_once(' ') else {
                    continue;
                };
                let Ok(number) = number.parse::<u64>() else {
                    continue;
                };
                match what {
                    "passed" => self.passed += number,
                    "failed" => self.failed += number,
                    "ignored" => self.ignored += number,
                    _ => {}
                }
            }
        } else if let Some(name) = line
            .strip_prefix("test ")
            .and_then(|l| l.strip_suffix(" ... FAILED"))
        {
            self.failures.push(name.to_owned());
        }
    }

    fn summary(&self) -> String {
        format!(
            "{} passed, {} failed, {} ignored",
            self.passed, self.failed, self.ignored
        )
    }
}

/// How a step went.
struct Outcome {
    name: &'static str,
    ok: bool,
    detail: String,
    time: Duration,
}

/// Runs a step under a headline. An error is a failure of this step, and the others still run.
fn step(name: &'static str, work: impl FnOnce() -> Result<(bool, String)>) -> Outcome {
    println!("\n==> {name}");
    let start = Instant::now();
    let (ok, detail) = work().unwrap_or_else(|e| {
        eprintln!("error: {e}");
        (false, e)
    });
    Outcome {
        name,
        ok,
        detail,
        time: start.elapsed(),
    }
}

/// The table at the end, where somebody looks first.
fn report(outcomes: &[Outcome]) -> String {
    let mut text = String::from("\n==> summary\n");
    for o in outcomes {
        let state = if o.ok { "ok    " } else { "FAILED" };
        let line = format!(
            "{state}  {:<9} {:>6.1} s  {}",
            o.name,
            o.time.as_secs_f64(),
            o.detail
        );
        text.push_str(line.trim_end());
        text.push('\n');
    }
    text
}

fn succeeds(command: &mut Command) -> Result<bool> {
    command
        .status()
        .map(|s| s.success())
        .map_err(|e| format!("cannot run cargo: {e}"))
}

/// Runs tests, shows what they print and counts them.
fn run_tests(command: &mut Command) -> Result<(bool, Tally)> {
    let mut child = command
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    let mut tally = Tally::default();
    if let Some(stdout) = child.stdout.take() {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        let mut screen = std::io::stdout().lock();
        // by bytes: a test may print something that is not UTF-8
        while reader
            .read_until(b'\n', &mut line)
            .map_err(|e| format!("cannot read from cargo: {e}"))?
            > 0
        {
            // a closed screen (`| head`) must not stop the tests
            let _ = screen.write_all(&line);
            tally.read(String::from_utf8_lossy(&line).trim_end());
            line.clear();
        }
    }
    let status = child.wait().map_err(|e| format!("cargo: {e}"))?;
    Ok((status.success(), tally))
}

fn tests_step(command: &mut Command) -> Result<(bool, String)> {
    let (ok, tally) = run_tests(command)?;
    for name in &tally.failures {
        println!("failed: {name}");
    }
    let detail = if !ok && tally.failed == 0 {
        format!("did not build, or a test program crashed; {}", tally.summary())
    } else {
        tally.summary()
    };
    Ok((ok, detail))
}

/// The release build of the launcher.
pub fn launcher(workspace: &Workspace) -> Result<bool> {
    succeeds(
        workspace
            .launcher()?
            .cargo()
            .args(["build", "--release", "-p", "rsz-launcher"]),
    )
}

/// The steps for the workspace of the launcher, which has no crates of the engine as members.
fn check_launcher(workspace: &Workspace, locked: bool) -> Result<bool> {
    let launcher = workspace.launcher()?;
    let locked = locked.then_some("--locked");
    let outcomes = [
        step("fmt", || {
            let mut command = launcher.cargo();
            // `--all` would also take the crates of the engine
            let own = [
                "fmt",
                "-p",
                "rsz-launcher",
                "-p",
                "rsz-launcher-tools",
                "--",
                "--check",
            ];
            let ok = succeeds(command.args(own))?;
            let fix = "`cargo fmt -p rsz-launcher -p rsz-launcher-tools` in launcher puts it right";
            Ok((ok, if ok { "" } else { fix }.into()))
        }),
        step("clippy", || {
            let mut command = launcher.cargo();
            command
                .args(["clippy", "--workspace", "--all-targets"])
                .args(locked);
            Ok((succeeds(command.args(["--", "-D", "warnings"]))?, String::new()))
        }),
        step("test", || {
            let mut command = launcher.cargo();
            tests_step(
                command
                    .args(["test", "--workspace", "--no-fail-fast"])
                    .args(locked),
            )
        }),
    ];
    print!("{}", report(&outcomes));
    Ok(outcomes.iter().all(|o| o.ok))
}

/// All the steps, each of them even when an earlier one failed.
pub fn check(workspace: &Workspace, args: &CheckArgs) -> Result<bool> {
    if args.launcher {
        return check_launcher(workspace, args.locked);
    }
    let mut chosen = Vec::new();
    if !args.package.is_empty() {
        let metadata = workspace.metadata(false)?;
        for name in &args.package {
            chosen.extend(["-p".to_owned(), metadata.member(name)?.name.clone()]);
        }
    }
    let all = |flag: &str| {
        if chosen.is_empty() {
            vec![flag.to_owned()]
        } else {
            chosen.clone()
        }
    };
    let locked = args.locked.then_some("--locked");

    let outcomes = [
        step("fmt", || {
            let ok = succeeds(
                workspace
                    .cargo()
                    .arg("fmt")
                    .args(all("--all"))
                    .args(["--", "--check"]),
            )?;
            Ok((ok, if ok { "" } else { "`cargo fmt --all` puts it right" }.into()))
        }),
        step("licenses", || {
            let report = licenses::scan(workspace)?;
            print!("{}", report.text());
            Ok((report.errors.is_empty(), report.summary()))
        }),
        step("clippy", || {
            let mut command = workspace.cargo();
            command
                .arg("clippy")
                .args(all("--workspace"))
                .arg("--all-targets")
                .args(locked);
            let ok = succeeds(command.args(["--", "-D", "warnings"]))?;
            Ok((ok, String::new()))
        }),
        step("test", || {
            let mut command = workspace.cargo();
            command
                .arg("test")
                .args(all("--workspace"))
                .arg("--no-fail-fast")
                .args(locked);
            tests_step(&mut command)
        }),
    ];
    print!("{}", report(&outcomes));
    Ok(outcomes.iter().all(|o| o.ok))
}

/// The tests of one crate, or of all.
pub fn test(workspace: &Workspace, args: &TestArgs) -> Result<bool> {
    let mut command = workspace.cargo();
    command.arg("test").arg("--no-fail-fast");
    match &args.package {
        Some(name) => command.args(["-p", &workspace.metadata(false)?.member(name)?.name]),
        None => command.arg("--workspace"),
    };
    command.arg("--");
    if args.real {
        if std::env::var_os("RSZ_MASZYNA_DIR").is_none() {
            // they pass without it, which would look like a result
            return Err("--real needs RSZ_MASZYNA_DIR, the folder of an installed MaSzyna".into());
        }
        command.arg("--include-ignored");
    }
    command.args(&args.rest);
    let outcome = step("test", || tests_step(&mut command));
    print!("{}", report(std::slice::from_ref(&outcome)));
    Ok(outcome.ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_add_up_over_test_programs() {
        let mut tally = Tally::default();
        for line in [
            "running 3 tests",
            "test wheels::turn ... ok",
            "test wheels::stop ... FAILED",
            "test real ... ignored, needs a MaSzyna installation",
            "test result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.02s",
            "test result: ok. 40 passed; 0 failed; 2 ignored; 7 measured; 9 filtered out; finished in 0.02s",
        ] {
            tally.read(line);
        }
        let expected = Tally {
            passed: 41,
            failed: 1,
            ignored: 3,
            failures: vec!["wheels::stop".into()],
        };
        assert_eq!(tally, expected);
    }

    #[test]
    fn what_a_test_prints_is_not_a_result() {
        let mut tally = Tally::default();
        for line in [
            "test result: ",
            "test result: ok. many passed",
            "12 passed; 3 failed",
            "latest ... FAILED",
            "",
        ] {
            tally.read(line);
        }
        assert_eq!(tally, Tally::default());
    }

    #[test]
    fn a_step_that_cannot_run_is_a_failure() {
        let outcomes = [
            step("fmt", || Ok((true, String::new()))),
            step("clippy", || Err("no cargo".into())),
        ];
        assert!(outcomes[0].ok && !outcomes[1].ok);
        let text = report(&outcomes);
        assert!(text.contains("ok      fmt"), "{text}");
        assert!(
            text.contains("FAILED  clippy") && text.contains("no cargo"),
            "{text}"
        );
    }
}
