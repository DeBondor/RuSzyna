// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/aipower.h, vehicle/aipower.cpp
//! A driver who stands with his pantographs up and no voltage: past the end of the wire, or under a dead one. Nobody can start such
//! a vehicle. He tells of it once, [`crate::told::Told::PowerStall`], and goes on trying: towed back under the wire, or with the
//! power switched on, the vehicle starts after all.

use serde::{Deserialize, Serialize};

/// How long he stands so before he tells of it \[s\]: the pantographs need a while to rise, and the voltage to come.
pub const REPORT_DELAY: f64 = 30.0;

/// What he knows of the power of his vehicle (`state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Situation {
    /// It takes its power from a wire.
    pub collector: bool,
    /// The voltage it needs is there, at its pantographs or from the rest of the train.
    pub power: bool,
    /// It stands.
    pub standing: bool,
    /// A pantograph is up, with the air to hold it.
    pub pantographs_up: bool,
    /// One which is up has a wire over it.
    pub wire: bool,
}

/// What is wrong (`stall`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stall {
    /// Nothing.
    None,
    /// There is no voltage, but nothing to tell yet: the vehicle moves, or its pantographs aren't up.
    Waiting,
    /// There is no wire over the pantographs.
    NoWire,
    /// There is a wire, but a dead one.
    NoVoltage,
}

/// What is wrong now.
pub fn check(now: &Situation) -> Stall {
    if !now.collector || now.power {
        Stall::None
    } else if !now.standing || !now.pantographs_up {
        Stall::Waiting
    } else if now.wire {
        Stall::NoVoltage
    } else {
        Stall::NoWire
    }
}

/// What he told (`reporter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reporter {
    /// Since when he stands so \[s\].
    pub since: Option<f64>,
    /// He has told of it.
    pub reported: bool,
}

impl Reporter {
    /// A look at the vehicle at a time \[s\]: what to tell now, if anything. Only the voltage ends it; moving, or the pantographs
    /// going down, begins the count anew.
    pub fn update(&mut self, stall: Stall, now: f64) -> Option<Stall> {
        match stall {
            Stall::None => {
                *self = Self::default();
                None
            }
            Stall::Waiting => {
                self.since = None;
                None
            }
            Stall::NoWire | Stall::NoVoltage => {
                let since = *self.since.get_or_insert(now);
                if self.reported || now - since < REPORT_DELAY {
                    return None;
                }
                self.reported = true;
                Some(stall)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_ai_power.cpp`, but for the text of the report, which is for who gets it.

    use super::*;

    const PAST_THE_WIRE: Situation = Situation {
        collector: true,
        power: false,
        standing: true,
        pantographs_up: true,
        wire: false,
    };

    #[test]
    fn what_is_wrong() {
        let with = |change: fn(&mut Situation)| {
            let mut now = PAST_THE_WIRE;
            change(&mut now);
            check(&now)
        };
        assert_eq!(check(&PAST_THE_WIRE), Stall::NoWire);
        assert_eq!(with(|now| now.wire = true), Stall::NoVoltage);
        assert_eq!(with(|now| now.power = true), Stall::None);
        assert_eq!(with(|now| now.collector = false), Stall::None);
        assert_eq!(with(|now| now.standing = false), Stall::Waiting);
        assert_eq!(with(|now| now.pantographs_up = false), Stall::Waiting);
    }

    #[test]
    fn it_is_told_once_after_a_while() {
        let mut reporter = Reporter::default();
        assert_eq!(reporter.update(Stall::NoWire, 100.0), None);
        assert_eq!(reporter.update(Stall::NoWire, 100.0 + REPORT_DELAY - 0.5), None);
        assert_eq!(
            reporter.update(Stall::NoWire, 100.0 + REPORT_DELAY),
            Some(Stall::NoWire)
        );
        assert_eq!(reporter.update(Stall::NoWire, 100.0 + REPORT_DELAY + 1.0), None);
        assert_eq!(reporter.update(Stall::NoWire, 1000.0), None);
    }

    #[test]
    fn the_voltage_ends_it_and_the_next_one_is_told_again() {
        let mut reporter = Reporter::default();
        reporter.update(Stall::NoWire, 0.0);
        assert!(reporter.update(Stall::NoWire, REPORT_DELAY).is_some());
        assert_eq!(reporter.update(Stall::None, 100.0), None);
        assert_eq!(reporter.update(Stall::NoVoltage, 200.0), None);
        assert_eq!(
            reporter.update(Stall::NoVoltage, 200.0 + REPORT_DELAY),
            Some(Stall::NoVoltage)
        );
    }

    #[test]
    fn moving_begins_the_count_anew_but_doesnt_end_what_was_told() {
        let mut reporter = Reporter::default();
        reporter.update(Stall::NoWire, 0.0);
        assert_eq!(reporter.update(Stall::Waiting, 20.0), None);
        assert_eq!(reporter.update(Stall::NoWire, 25.0), None);
        assert_eq!(reporter.update(Stall::NoWire, 25.0 + REPORT_DELAY - 1.0), None);
        assert!(reporter.update(Stall::NoWire, 25.0 + REPORT_DELAY).is_some());
        assert_eq!(reporter.update(Stall::Waiting, 100.0), None);
        assert_eq!(reporter.update(Stall::NoWire, 110.0), None);
        assert_eq!(reporter.update(Stall::NoWire, 110.0 + 2.0 * REPORT_DELAY), None);
    }
}
