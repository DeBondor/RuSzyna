// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationtestrules.cpp, simulation/simulationtest.cpp
//! When a test run ends, and how.

use rsz_dynamics::derailment::Notice;
use serde::{Deserialize, Serialize};

use super::TestSettings;

/// The memory cell a scenery writes its result to. It has to be there before the scenery is read, with -1 in its first number,
/// so that a cell nobody wrote to says nothing.
pub const RESULT_CELL: &str = "__test.result";

/// How long the tested trains have to stand before a pass is granted \[s\].
const SETTLE: f64 = 1.0;

/// How a run ended. The codes are public: scripts read them. They keep clear of those a process gets when something ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TestResult {
    /// The scenery wrote 1 and the tested trains came to rest.
    Pass,
    /// It wrote 0.
    Fail,
    /// A train passed a signal at stop.
    SignalPassedAtDanger,
    /// The time was up.
    Timeout,
    /// The tested trains stood too long without a result.
    Standstill,
    /// The run couldn't begin, or broke down.
    Error,
    /// A tested train derailed.
    Derailment,
}

impl TestResult {
    /// All of them.
    pub const ALL: [Self; 7] = [
        Self::Pass,
        Self::Fail,
        Self::SignalPassedAtDanger,
        Self::Timeout,
        Self::Standstill,
        Self::Error,
        Self::Derailment,
    ];

    /// The number the process ends with.
    pub fn exit_code(self) -> i32 {
        match self {
            Self::Pass => 0,
            Self::Fail => 10,
            Self::SignalPassedAtDanger => 11,
            Self::Timeout => 12,
            Self::Standstill => 13,
            Self::Error => 14,
            Self::Derailment => 15,
        }
    }

    /// The result of the number a process ended with.
    pub fn from_exit_code(code: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|result| result.exit_code() == code)
    }

    /// Its name, as the last line of a run has it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::SignalPassedAtDanger => "signal passed at danger",
            Self::Timeout => "timeout",
            Self::Standstill => "standstill",
            Self::Error => "error",
            Self::Derailment => "derailment",
        }
    }
}

/// How a run ended, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// How.
    pub result: TestResult,
    /// Why.
    pub reason: String,
}

impl Verdict {
    fn new(result: TestResult, reason: impl Into<String>) -> Self {
        Self {
            result,
            reason: reason.into(),
        }
    }
}

/// What a frame brought.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame<'a> {
    /// The time of the simulation it took \[s\].
    pub delta: f64,
    /// The first number of the cell [`RESULT_CELL`], if there is one.
    pub reported: Option<f64>,
    /// Its text.
    pub reason: &'a str,
    /// Every vehicle of the tested trains stands: slower than 0.01 m/s.
    pub at_rest: bool,
}

/// Follows a run and ends it. The first end is the one which counts.
#[derive(Clone, Debug, Default)]
pub struct Judge {
    /// The simulation has gone on for so long \[s\].
    time: f64,
    resting: f64,
    pass_requested: bool,
    /// Derailments of the tested trains which didn't end the run, the first one in words.
    derailments: u32,
    first_derailment: String,
    verdict: Option<Verdict>,
}

impl Judge {
    /// A run which has just begun.
    pub fn new() -> Self {
        Self::default()
    }

    /// A run which begins now, with the scenery loaded: without vehicles, or without one of those to be tested, it ends at once.
    pub fn begin(settings: &TestSettings, vehicles: usize, has_vehicle: impl Fn(&str) -> bool) -> Self {
        let mut judge = Self::new();
        if vehicles == 0 {
            judge.end(Verdict::new(TestResult::Error, "the scenery has no vehicles"));
        } else if let Some(name) = settings.vehicles.iter().find(|name| !has_vehicle(name)) {
            let reason = format!("the scenery has no vehicle {name} (test.vehicle)");
            judge.end(Verdict::new(TestResult::Error, reason));
        }
        judge
    }

    /// The time of the simulation since the beginning \[s\].
    pub fn time(&self) -> f64 {
        self.time
    }

    /// The scenery asked for a pass, which waits for the trains to stop.
    pub fn pass_requested(&self) -> bool {
        self.pass_requested
    }

    /// How the run ended, once it has.
    pub fn verdict(&self) -> Option<&Verdict> {
        self.verdict.as_ref()
    }

    /// Ends the run, for a reason of the caller's. Returns false if it had ended already.
    pub fn end(&mut self, verdict: Verdict) -> bool {
        let first = self.verdict.is_none();
        if first {
            self.verdict = Some(verdict);
        }
        first
    }

    /// Takes a frame in. The settings may have changed since the last one: a scenery can do that.
    pub fn frame(&mut self, frame: &Frame<'_>, settings: &TestSettings) -> Option<&Verdict> {
        if self.verdict.is_none() {
            self.verdict = self.evaluate(frame, settings);
        }
        self.verdict()
    }

    fn evaluate(&mut self, frame: &Frame<'_>, settings: &TestSettings) -> Option<Verdict> {
        self.time += frame.delta;
        let said = if frame.reason.is_empty() {
            String::new()
        } else {
            format!(" ({})", frame.reason)
        };
        // a scenery writes whole numbers; the margin only keeps a stray fraction out
        let holds = |expected: f64| {
            frame
                .reported
                .is_some_and(|value| (value - expected).abs() < 1e-6)
        };
        if holds(0.0) {
            return Some(Verdict::new(
                TestResult::Fail,
                format!("{RESULT_CELL} set to 0{said}"),
            ));
        }
        if holds(1.0) {
            if !settings.no_movement_before_pass {
                return Some(Verdict::new(
                    TestResult::Pass,
                    format!("{RESULT_CELL} set to 1{said}"),
                ));
            }
            self.pass_requested = true;
        }
        self.resting = if frame.at_rest {
            self.resting + frame.delta
        } else {
            0.0
        };
        if self.pass_requested && self.resting >= SETTLE {
            let reason = format!("{RESULT_CELL} set to 1 and the tested trains stopped");
            return Some(Verdict::new(TestResult::Pass, reason));
        }
        if settings.standstill > 0.0 && self.resting >= settings.standstill {
            let result = if settings.pass_on_standstill {
                TestResult::Pass
            } else {
                TestResult::Standstill
            };
            let reason = format!("the tested trains stood still for {:.0} s", settings.standstill);
            return Some(Verdict::new(result, reason));
        }
        if settings.timeout > 0.0 && self.time >= settings.timeout {
            let reason = format!("no result after {:.0} s", settings.timeout);
            return Some(Verdict::new(TestResult::Timeout, reason));
        }
        None
    }

    /// A vehicle derailed. Only one of the tested trains counts: it ends the run if the settings want it, else the verdict tells
    /// of it.
    pub fn derailed(&mut self, notice: &Notice, tested: bool, settings: &TestSettings) -> Option<&Verdict> {
        if tested && self.verdict.is_none() {
            if settings.fail_on_derailment {
                self.verdict = Some(Verdict::new(TestResult::Derailment, notice.describe()));
            } else {
                if self.derailments == 0 {
                    self.first_derailment = notice.describe();
                }
                self.derailments = self.derailments.saturating_add(1);
            }
        }
        self.verdict()
    }

    /// A train, any, passed a signal at stop. Not told of the stop of an automatic block, which may be passed.
    pub fn signal_passed_at_danger(
        &mut self,
        vehicle: &str,
        signal: &str,
        settings: &TestSettings,
    ) -> Option<&Verdict> {
        if settings.fail_if_stop_overran && self.verdict.is_none() {
            let reason = format!("{vehicle} passed signal {signal} at danger");
            self.verdict = Some(Verdict::new(TestResult::SignalPassedAtDanger, reason));
        }
        self.verdict()
    }

    /// The program has run for so long in real time \[s\]. Has to be asked by a thread of its own, for the simulation may hang.
    pub fn wall_clock(&mut self, elapsed: f64, limit: f64) -> Option<&Verdict> {
        if limit > 0.0 && elapsed >= limit {
            let reason = format!("still running after {limit:.0} s of real time (test.wall_timeout)");
            self.end(Verdict::new(TestResult::Timeout, reason));
        }
        self.verdict()
    }

    /// The number the process ends with: that of an error while the run hasn't ended.
    pub fn exit_code(&self) -> i32 {
        self.verdict
            .as_ref()
            .map_or(TestResult::Error, |verdict| verdict.result)
            .exit_code()
    }

    /// The last line of a run, on the standard output and in the log. Programs read it.
    pub fn line(&self) -> Option<String> {
        let Verdict { result, reason } = self.verdict.as_ref()?;
        let derailed = match (result, self.derailments) {
            (TestResult::Derailment, _) | (_, 0) => String::new(),
            (_, 1) => format!(" [derailed: {}]", self.first_derailment),
            (_, count) => format!(" [derailed: {}, and {} more]", self.first_derailment, count - 1),
        };
        Some(format!(
            "test: {} (exit code {}) after {:.1} s of simulation time: {reason}{derailed}",
            result.name(),
            result.exit_code(),
            self.time
        ))
    }
}
