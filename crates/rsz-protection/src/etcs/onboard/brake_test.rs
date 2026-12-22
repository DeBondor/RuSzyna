// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.cpp
//! The test of the emergency brake of the ETCS: two applications through its two valves, then the traction cut off.

use serde::{Deserialize, Serialize};

use super::super::display::BrakeTest;
use super::super::types::EtcsMode;
use super::EtcsOnboard;
use crate::atp::AtpInputs;

/// \[bar\] the brake pipe falls below at an application of the brake test.
const TEST_PIPE_DROP: f64 = 3.0;
/// \[bar\] the brake pipe is charged again above.
const TEST_PIPE_CHARGED: f64 = 4.6;
/// \[s\] for an application to vent the pipe.
const TEST_APPLY_TIME: f64 = 10.0;
/// \[s\] for the driver to charge the pipe again.
const TEST_CHARGE_TIME: f64 = 120.0;
/// \[s\] the traction cut off is tried for.
const TEST_TRACTION_TIME: f64 = 1.0;
/// \[km/h\] a train moving faster aborts the brake test.
const TEST_SPEED: f64 = 0.5;

/// The steps of the brake test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum TestPhase {
    #[default]
    Idle,
    FirstApplication,
    FirstRelease,
    SecondApplication,
    SecondRelease,
    Traction,
}

impl TestPhase {
    pub(super) fn applies(self) -> bool {
        matches!(self, Self::FirstApplication | Self::SecondApplication)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct TestState {
    pub(super) result: BrakeTest,
    pub(super) phase: TestPhase,
    pub(super) timer: f64,
    pub(super) first_passed: bool,
    pub(super) second_passed: bool,
}

impl EtcsOnboard {
    pub(super) fn request_brake_test(&mut self) {
        // at a standstill, in a mode which doesn't move the train by itself
        let refused = matches!(
            self.mode,
            EtcsMode::NoPower
                | EtcsMode::Shunting
                | EtcsMode::Trip
                | EtcsMode::NonLeading
                | EtcsMode::Isolation
                | EtcsMode::SystemFailure
        );
        if refused || !self.standing() || self.test.phase != TestPhase::Idle {
            self.say("brake_test_refused");
            return;
        }
        self.test = TestState {
            result: BrakeTest::Running,
            phase: TestPhase::FirstApplication,
            ..TestState::default()
        };
        self.say("brake_test_running");
    }

    pub(super) fn run_brake_test(&mut self, inputs: &AtpInputs, dt: f64) {
        if self.test.phase == TestPhase::Idle {
            return;
        }
        if inputs.velocity > TEST_SPEED {
            self.end_brake_test(BrakeTest::Aborted, "brake_test_aborted");
            return;
        }
        self.test.timer += dt;
        match self.test.phase {
            TestPhase::Idle => {}
            phase @ (TestPhase::FirstApplication | TestPhase::SecondApplication) => {
                // a valve which vented the pipe in time passed; the driver charges the pipe again with the brake valve
                let vented = inputs.brake_pipe < TEST_PIPE_DROP;
                if !vented && self.test.timer <= TEST_APPLY_TIME {
                    return;
                }
                if phase == TestPhase::FirstApplication {
                    self.test.first_passed = vented;
                    self.test.phase = TestPhase::FirstRelease;
                } else {
                    self.test.second_passed = vented;
                    self.test.phase = TestPhase::SecondRelease;
                }
                self.test.timer = 0.0;
                self.say_important("brake_test_charge");
            }
            phase @ (TestPhase::FirstRelease | TestPhase::SecondRelease) => {
                if inputs.brake_pipe >= TEST_PIPE_CHARGED {
                    self.unsay("brake_test_charge");
                    self.test.phase = if phase == TestPhase::FirstRelease {
                        TestPhase::SecondApplication
                    } else {
                        TestPhase::Traction
                    };
                    self.test.timer = 0.0;
                } else if self.test.timer > TEST_CHARGE_TIME {
                    self.end_brake_test(BrakeTest::Aborted, "brake_test_not_charged");
                }
            }
            TestPhase::Traction => {
                if self.test.timer < TEST_TRACTION_TIME {
                    return;
                }
                match (self.test.first_passed, self.test.second_passed) {
                    (true, true) => self.end_brake_test(BrakeTest::Passed, "brake_test_passed"),
                    (false, false) => self.end_brake_test(BrakeTest::Failed, "brake_test_failed"),
                    _ => self.end_brake_test(BrakeTest::PartlyFailed, "brake_test_partly_failed"),
                }
            }
        }
    }

    fn end_brake_test(&mut self, result: BrakeTest, code: &str) {
        self.test.phase = TestPhase::Idle;
        self.test.result = result;
        self.unsay("brake_test_running");
        self.unsay("brake_test_charge");
        if result == BrakeTest::Passed {
            self.unsay("brake_test_due");
            self.say(code);
        } else {
            self.say_important(code);
        }
    }
}
