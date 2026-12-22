// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_etcs.cpp, tests/unit/steps.h
//! What the tests of the ETCS on board share: a passenger train, a run of it, a balise group of level 1.
#![allow(dead_code, reason = "each test crate uses a part of it")]

use rsz_core::End;
use rsz_protection::etcs::*;
use rsz_protection::{AtpDemand, AtpInputs};

/// The comparison of doctest::Approx, with its own default tolerance.
pub fn near(value: f64, expected: f64) -> bool {
    near_within(value, expected, f64::from(f32::EPSILON) * 100.0)
}

/// The comparison of doctest::Approx with the tolerance given.
pub fn near_within(value: f64, expected: f64, epsilon: f64) -> bool {
    (value - expected).abs() < epsilon * (1.0 + value.abs().max(expected.abs()))
}

#[track_caller]
pub fn assert_near(value: f64, expected: f64) {
    assert!(near(value, expected), "{value} is not {expected}");
}

#[track_caller]
pub fn assert_near_within(value: f64, expected: f64, epsilon: f64) {
    assert!(
        near_within(value, expected, epsilon),
        "{value} is not {expected} within {epsilon}"
    );
}

pub fn passenger_train() -> TrainData {
    TrainData {
        category: TrainCategory::Passenger2,
        length: 300.0,
        brake_percentage: 100.0,
        max_speed: 160.0,
        ..TrainData::default()
    }
}

pub fn config() -> EtcsConfig {
    EtcsConfig {
        level1: true,
        level2: true,
        national_system: true,
        max_speed: 160.0,
        ..EtcsConfig::default()
    }
}

pub fn steps_of(seconds: f64, step: f64) -> usize {
    let mut steps = 0;
    let mut elapsed = 0.0;
    while elapsed < seconds {
        elapsed += step;
        steps += 1;
    }
    steps
}

/// The onboard unit and what is around it as it runs.
pub struct Run {
    pub unit: EtcsOnboard,
    pub brake_pipe: f64,
    pub person_driving: bool,
    pub cab: Option<End>,
    pub last: AtpDemand,
}

impl Run {
    /// A unit a person drives from the front cab, powered off.
    pub fn new(config: EtcsConfig) -> Self {
        Self {
            unit: EtcsOnboard::new(config),
            brake_pipe: 5.0,
            person_driving: true,
            cab: Some(End::Front),
            last: AtpDemand::default(),
        }
    }

    /// A unit with its mission started in the level, nobody at its DMI.
    pub fn started(config: EtcsConfig, level: EtcsLevel) -> Self {
        let mut run = Self::new(config);
        run.person_driving = false;
        run.unit.start_directly(level, passenger_train());
        run
    }

    /// Runs for `seconds` at `speed` \[km/h\], backwards a negative one.
    pub fn run(&mut self, seconds: f64, speed: f64) {
        self.run_by(seconds, speed, 0.1);
    }

    pub fn run_by(&mut self, seconds: f64, speed: f64, step: f64) {
        for _ in 0..steps_of(seconds, step) {
            let inputs = AtpInputs {
                velocity: speed.abs(),
                powered: true,
                cab: self.cab,
                moved: speed / 3.6 * step,
                brake_pipe: self.brake_pipe,
                person_driving: self.person_driving,
            };
            self.last = self.unit.update(&inputs, step);
        }
    }

    pub fn says(&self, code: &str) -> bool {
        self.unit
            .display()
            .messages
            .iter()
            .any(|message| message.code == code)
    }
}

pub fn authority(length: f64, release_speed: f64) -> MovementAuthority {
    MovementAuthority {
        end_of_authority: length,
        release_speed,
        ..MovementAuthority::default()
    }
}

/// A balise group of level 1 at a signal: the authority `length` ahead, the line speed `speed` up to it.
pub fn balise(length: f64, speed: f64) -> EtcsMessage {
    EtcsMessage {
        authority: Some(authority(length, 15.0)),
        speed_profile: vec![SpeedStep { start: 0.0, speed }],
        ..EtcsMessage::default()
    }
}

/// The message the track side of MaSzyna makes for the group of a signal at stop `end` ahead of the head, on a line of
/// 120 km/h.
pub fn signal_at_stop(end: f64) -> EtcsMessage {
    EtcsMessage {
        authority: Some(MovementAuthority {
            danger_point: 50.0,
            ..authority(end, values::RELEASE_SPEED)
        }),
        stop_if_in_staff_responsible: true,
        ..balise(end, 120.0)
    }
}
