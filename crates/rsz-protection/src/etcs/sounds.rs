// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/sounds.cpp (TTrain::updateEtcsSounds)
//! When the sounds of the ETCS display go off.

use serde::{Deserialize, Serialize};

use super::curves::{Monitoring, SupervisionStatus};
use super::onboard::EtcsOnboard;

/// What is to sound now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtcsSoundEvents {
    /// S_info, once.
    pub information: bool,
    /// S1, once.
    pub overspeed: bool,
    /// S2, as long as it is set.
    pub warning: bool,
}

/// What of a unit its sounds follow from, small enough to be told to other machines all the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtcsCalls {
    /// [`EtcsOnboard::information_sound`], its last four bits: it goes round, and only its change matters.
    pub information: u8,
    /// The speed is over the permitted one braking to a target.
    pub overspeed: bool,
    /// The warning status lasts.
    pub warning: bool,
}

impl EtcsCalls {
    /// The bits of the count.
    const COUNT: i32 = 0b1111;
    /// The most [`EtcsCalls::bits`] can be.
    pub const MOST: i32 = 0b11_1111;

    /// Of a unit. Nothing calls where there is none.
    pub fn of(etcs: &EtcsOnboard) -> Self {
        if !etcs.is_equipped() {
            return Self::default();
        }
        // S1 as the speed goes over the permitted one braking to a target, not over the ceiling speed (ERA_ERTMS_015560 14.3.2)
        let supervision = etcs.supervision();
        Self {
            information: (etcs.information_sound() & Self::COUNT) as u8,
            overspeed: supervision.status >= SupervisionStatus::Overspeed
                && supervision.monitoring == Monitoring::Target,
            // S2 as long as the warning status lasts (14.3.3)
            warning: supervision.status == SupervisionStatus::Warning,
        }
    }

    /// As one number.
    pub fn bits(self) -> i32 {
        i32::from(self.information) & Self::COUNT
            | i32::from(self.overspeed) << 4
            | i32::from(self.warning) << 5
    }

    /// Of such a number.
    pub fn of_bits(bits: i32) -> Self {
        Self {
            information: (bits & Self::COUNT) as u8,
            overspeed: bits & 1 << 4 != 0,
            warning: bits & 1 << 5 != 0,
        }
    }
}

/// Turns the state of the unit into the moments its sounds go off at. One for each listener: what was already heard is kept
/// here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtcsSounds {
    information: Option<u8>,
    overspeed: bool,
}

impl EtcsSounds {
    /// To be called once a frame; `powered`: the low voltage is there, without it nothing sounds.
    pub fn update(&mut self, etcs: &EtcsOnboard, powered: bool) -> EtcsSoundEvents {
        if !etcs.is_equipped() {
            return EtcsSoundEvents::default();
        }
        self.follow(EtcsCalls::of(etcs), powered)
    }

    /// The same of a unit which works on another machine, by what that one tells.
    pub fn follow(&mut self, calls: EtcsCalls, powered: bool) -> EtcsSoundEvents {
        if !powered {
            return EtcsSoundEvents::default();
        }
        // S_info once for each new message or refused request
        let count = calls.information;
        let information = self.information.replace(count).is_some_and(|last| last != count);
        let overspeed = calls.overspeed && !self.overspeed;
        self.overspeed = calls.overspeed;
        EtcsSoundEvents {
            information,
            overspeed,
            warning: calls.warning,
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::End;

    use super::*;
    use crate::atp::AtpInputs;
    use crate::etcs::{EtcsConfig, EtcsLevel, EtcsMessage, MovementAuthority, SpeedStep, TrainData};

    #[test]
    fn each_sound_goes_off_as_its_reason_comes() {
        let mut unit = EtcsOnboard::new(EtcsConfig {
            level1: true,
            ..EtcsConfig::default()
        });
        let train = TrainData {
            length: 300.0,
            brake_percentage: 100.0,
            max_speed: 160.0,
            ..TrainData::default()
        };
        unit.start_directly(EtcsLevel::Level1, train);
        let mut sounds = EtcsSounds::default();
        // the same unit heard on another machine, which knows only the numbers it is told
        let mut told = EtcsSounds::default();
        // what was told before the listener came isn't heard
        assert_eq!(sounds.update(&unit, true), EtcsSoundEvents::default());
        unit.read(&EtcsMessage {
            authority: Some(MovementAuthority {
                end_of_authority: 3000.0,
                ..MovementAuthority::default()
            }),
            speed_profile: vec![SpeedStep {
                start: 0.0,
                speed: 100.0,
            }],
            ..EtcsMessage::default()
        });
        assert_eq!(sounds.update(&unit, false), EtcsSoundEvents::default());
        assert!(sounds.update(&unit, true).information);
        assert!(!sounds.update(&unit, true).information);

        // at the ceiling speed on to the end of the authority: over it no S1, in the braking to the target S1 once, then S2
        assert_eq!(
            told.follow(EtcsCalls::of(&unit), true),
            EtcsSoundEvents::default()
        );
        let mut heard = Vec::new();
        for _ in 0..1200 {
            let inputs = AtpInputs {
                velocity: 100.0,
                powered: true,
                cab: Some(End::Front),
                moved: 100.0 / 3.6 * 0.1,
                brake_pipe: 5.0,
                person_driving: true,
            };
            unit.update(&inputs, 0.1);
            let events = sounds.update(&unit, true);
            let calls = EtcsCalls::of(&unit);
            assert_eq!(EtcsCalls::of_bits(calls.bits()), calls);
            assert_eq!(told.follow(EtcsCalls::of_bits(calls.bits()), true), events);
            if events.overspeed || events.warning {
                heard.push((events.overspeed, events.warning));
            }
            if unit.supervision().status == SupervisionStatus::Intervention {
                break;
            }
        }
        assert_eq!(heard.iter().filter(|(overspeed, _)| *overspeed).count(), 1);
        assert!(heard[0].0);
        assert!(heard.iter().any(|(_, warning)| *warning));
        assert!(!sounds.update(&unit, true).warning);
    }
}
