// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsconditions.h,
// physics/etcs/etcsconditions.cpp
//! The track conditions the ETCS on board was told of (SUBSET-026 3.12.1, 5.18): what of them lies ahead, what is
//! announced, in force or ending, and what the train is to do.
//!
//! The track sends where a condition starts and how long it is; the place it is announced at is worked out on board from the
//! speed and the time the action takes. A condition is in force from its start under the head of the train until the rear
//! leaves its end; an end to act on (raise the pantograph, the end of a neutral section) is shown for 5 s after.

use serde::{Deserialize, Serialize};

use super::types::{TrackCondition, TrackConditionKind};
use TrackConditionKind::*;

/// \[s\] an end to act on is shown for after the rear left it (A.3.1).
const END_SHOWN: f64 = 5.0;
/// \[m\] beyond the distance the action takes at the speed.
const ANNOUNCEMENT_MARGIN: f64 = 10.0;
/// The most conditions kept, the nearest: MaSzyna has no bound, and a scenery stays far below it.
const MOST_KEPT: usize = 1000;

/// How a track condition stands to the train. The order is that of the numbers of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConditionPhase {
    /// Further than its announcement: in the planning area only.
    #[default]
    Ahead,
    /// The train is to act before its start.
    Announced,
    /// The train is in it, from its head to its rear.
    InForce,
    /// The rear left it: the end to act on.
    Ending,
}

/// A track condition as the display shows it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConditionState {
    /// Its start \[m\] from the head of the train, 0 once the head is in.
    pub condition: TrackCondition,
    /// How it stands to the train.
    pub phase: ConditionPhase,
}

/// What the conditions ask of the train at the moment, for its interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConditionOrders {
    /// A neutral section: the main circuit breaker open.
    pub main_switch_off: bool,
    /// A powerless section: the pantographs down.
    pub lower_pantographs: bool,
    /// The horn sounded.
    pub sound_horn: bool,
    /// The air conditioning closed.
    pub air_tight: bool,
    /// No regenerative brake.
    pub regenerative_brake_off: bool,
    /// No eddy current brake.
    pub eddy_current_brake_off: bool,
    /// No magnetic shoe brake.
    pub magnetic_shoe_brake_off: bool,
}

/// The place of the train the conditions are worked out for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainPlace {
    /// \[m\] on the odometer.
    pub front: f64,
    /// \[m\]
    pub length: f64,
    /// \[km/h\]
    pub speed: f64,
    /// \[s\]
    pub clock: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Stored {
    /// The start on the odometer.
    condition: TrackCondition,
    phase: ConditionPhase,
    /// \[s\] of the clock, the rear left it.
    ended_at: Option<f64>,
}

/// The conditions the train knows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackConditions {
    conditions: Vec<Stored>,
    front: f64,
    traction_in_force: Option<i32>,
}

/// The packets the conditions come in: those of one packet replace each other.
const PACKETS: [u8; 5] = [39, 40, 67, 68, 69];

/// \[s\] the train takes to do what the condition asks before its start: the announcement comes that much ahead.
fn action_time(kind: TrackConditionKind) -> f64 {
    match kind {
        LowerPantograph => 8.0,
        // the reaction of the driver
        SoundHorn => 4.0,
        NonStoppingArea | TunnelStoppingArea | TractionSystem => 10.0,
        RadioHole | BigMetalMasses | CurrentLimit | StationPlatform => 0.0,
        MainSwitchOff | AirTightness | RegenerativeBrakeOff | EddyCurrentBrakeOff | MagneticShoeBrakeOff => {
            6.0
        }
    }
}

/// The conditions whose end the train acts on.
fn has_ending(kind: TrackConditionKind) -> bool {
    matches!(
        kind,
        LowerPantograph | MainSwitchOff | AirTightness | TractionSystem
    )
}

fn packet_of(kind: TrackConditionKind) -> u8 {
    match kind {
        TractionSystem => 39,
        CurrentLimit => 40,
        BigMetalMasses => 67,
        StationPlatform => 69,
        _ => 68,
    }
}

impl TrackConditionKind {
    /// The conditions the display shows: not the platforms, the current and the big metal masses, which concern only the
    /// train.
    pub fn is_shown(self) -> bool {
        !matches!(self, StationPlatform | CurrentLimit | BigMetalMasses)
    }
}

impl TrackConditions {
    /// The conditions of a message, their starts from the head of the train at `base` on the odometer. The conditions of the
    /// track (packet 68) replace those stored from the start of the first given on; a change of the traction system or of the
    /// current replaces those of its kind.
    pub fn take(&mut self, given: &[TrackCondition], base: f64) {
        for packet in PACKETS {
            let Some(mut first) = given
                .iter()
                .filter(|condition| packet_of(condition.kind) == packet)
                .map(|condition| base + condition.start)
                .reduce(f64::min)
            else {
                continue;
            };
            // a change of the traction system or of the current replaces all of its kind ahead
            if packet == 39 || packet == 40 {
                first = first.min(self.front);
            }
            self.conditions.retain(|stored| {
                packet_of(stored.condition.kind) != packet || stored.condition.start < first
            });
        }
        self.conditions.extend(given.iter().map(|condition| Stored {
            condition: TrackCondition {
                start: base + condition.start,
                ..*condition
            },
            phase: ConditionPhase::Ahead,
            ended_at: None,
        }));
        // + 0.0: the two zeros are the same place, which their total order would part
        self.conditions
            .sort_by(|a, b| (a.condition.start + 0.0).total_cmp(&(b.condition.start + 0.0)));
        self.conditions.truncate(MOST_KEPT);
    }

    /// All of them forgotten.
    pub fn clear(&mut self) {
        self.conditions.clear();
    }

    /// The train moved on: the phases of the conditions, those left behind forgotten.
    pub fn update(&mut self, place: &TrainPlace) {
        self.front = place.front;
        for stored in &mut self.conditions {
            if let Some(system) = stored.update(place) {
                self.traction_in_force = Some(system);
            }
        }
        self.conditions.retain(|stored| match stored.ended_at {
            Some(ended_at) => has_ending(stored.condition.kind) && place.clock - ended_at <= END_SHOWN,
            None => true,
        });
    }

    /// What the conditions announced or in force ask for.
    pub fn orders(&self) -> ConditionOrders {
        let mut orders = ConditionOrders::default();
        for stored in &self.conditions {
            if !matches!(stored.phase, ConditionPhase::Announced | ConditionPhase::InForce) {
                continue;
            }
            match stored.condition.kind {
                MainSwitchOff => orders.main_switch_off = true,
                LowerPantograph => orders.lower_pantographs = true,
                SoundHorn => orders.sound_horn = true,
                AirTightness => orders.air_tight = true,
                RegenerativeBrakeOff => orders.regenerative_brake_off = true,
                EddyCurrentBrakeOff => orders.eddy_current_brake_off = true,
                MagneticShoeBrakeOff => orders.magnetic_shoe_brake_off = true,
                _ => {}
            }
        }
        orders
    }

    /// The train is in a radio hole: no message of the radio block centre reaches it (3.12.1.3).
    pub fn in_radio_hole(&self) -> bool {
        self.conditions
            .iter()
            .any(|stored| stored.condition.kind == RadioHole && stored.phase == ConditionPhase::InForce)
    }

    /// The conditions the display shows, as the last update left them, from the nearest on; within `reach` \[m\] ahead of the
    /// head.
    pub fn states(&self, reach: f64) -> Vec<ConditionState> {
        self.conditions
            .iter()
            .filter(|stored| stored.condition.kind.is_shown())
            .filter_map(|stored| {
                let distance = stored.condition.start - self.front;
                if stored.phase == ConditionPhase::Ahead && distance > reach {
                    return None;
                }
                Some(ConditionState {
                    condition: TrackCondition {
                        start: distance.max(0.0),
                        ..stored.condition
                    },
                    phase: stored.phase,
                })
            })
            .collect()
    }

    /// The traction system in force from the last change the head passed.
    pub fn traction_system(&self) -> Option<i32> {
        self.traction_in_force
    }
}

impl Stored {
    /// Gives the traction system in force, of a change of it the head passed.
    fn update(&mut self, place: &TrainPlace) -> Option<i32> {
        let kind = self.condition.kind;
        let start = self.condition.start;
        let end = start + self.condition.length;
        if place.front < start {
            let time = action_time(kind);
            let lead = if time > 0.0 {
                place.speed / 3.6 * time + ANNOUNCEMENT_MARGIN
            } else {
                0.0
            };
            self.phase = if start - place.front <= lead {
                ConditionPhase::Announced
            } else {
                ConditionPhase::Ahead
            };
            return None;
        }
        let traction = (kind == TractionSystem).then_some(self.condition.value);
        // the horn is asked for until the head leaves the area, the others until the rear does
        let left = if kind == SoundHorn {
            place.front > end
        } else {
            place.front - place.length > end
        };
        if left {
            self.ended_at.get_or_insert(place.clock);
            self.phase = ConditionPhase::Ending;
        } else {
            self.phase = ConditionPhase::InForce;
        }
        traction
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn condition(kind: TrackConditionKind, start: f64, length: f64, value: i32) -> TrackCondition {
        TrackCondition {
            kind,
            start,
            length,
            value,
        }
    }

    #[test]
    fn announced_in_force_ending_and_forgotten_as_the_train_runs_over_it() {
        let mut conditions = TrackConditions::default();
        conditions.take(&[condition(MainSwitchOff, 500.0, 100.0, 0)], 0.0);
        let mut place = TrainPlace {
            front: 0.0,
            length: 200.0,
            speed: 100.0,
            clock: 0.0,
        };
        let mut phase_at = |conditions: &mut TrackConditions, front, clock| {
            place.front = front;
            place.clock = clock;
            conditions.update(&place);
            conditions.states(4000.0).first().map(|state| state.phase)
        };
        // at 100 km/h opening the main switch takes 6 s: the announcement 177 m before the start
        assert_eq!(phase_at(&mut conditions, 0.0, 0.0), Some(ConditionPhase::Ahead));
        assert!(!conditions.orders().main_switch_off);
        assert_eq!(
            phase_at(&mut conditions, 400.0, 1.0),
            Some(ConditionPhase::Announced)
        );
        assert!(conditions.orders().main_switch_off);
        assert_eq!(
            phase_at(&mut conditions, 550.0, 2.0),
            Some(ConditionPhase::InForce)
        );
        // in force until the rear leaves it
        assert_eq!(
            phase_at(&mut conditions, 790.0, 3.0),
            Some(ConditionPhase::InForce)
        );
        assert_eq!(
            phase_at(&mut conditions, 810.0, 4.0),
            Some(ConditionPhase::Ending)
        );
        assert!(!conditions.orders().main_switch_off);
        assert_eq!(phase_at(&mut conditions, 900.0, 10.0), None);

        // those of a group replace the ones the train has from the start of the first on; a change of the traction system
        // stays
        conditions.take(
            &[
                condition(SoundHorn, 1500.0, 20.0, 0),
                condition(TractionSystem, 2000.0, 0.0, 3),
            ],
            900.0,
        );
        conditions.take(&[condition(LowerPantograph, 300.0, 50.0, 0)], 900.0);
        let states = conditions.states(4000.0);
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].condition.kind, LowerPantograph);
        assert!((states[0].condition.start - 300.0).abs() < 1e-9);
        assert_eq!(states[1].condition.kind, TractionSystem);
        assert_eq!(conditions.traction_system(), None);
        place.front = 2950.0;
        conditions.update(&place);
        assert_eq!(conditions.traction_system(), Some(3));
    }

    #[test]
    fn a_new_traction_system_replaces_the_changes_ahead() {
        let mut conditions = TrackConditions::default();
        conditions.take(
            &[
                condition(TractionSystem, 400.0, 0.0, 3),
                condition(StationPlatform, 100.0, 50.0, 1),
            ],
            0.0,
        );
        conditions.take(&[condition(TractionSystem, 900.0, 0.0, 1)], 0.0);
        let states = conditions.states(4000.0);
        // the platform is known but not shown
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].condition.value, 1);
        assert_eq!(conditions.conditions.len(), 2);
    }

    #[test]
    fn the_horn_is_asked_for_until_the_head_leaves() {
        let mut conditions = TrackConditions::default();
        conditions.take(&[condition(SoundHorn, 100.0, 20.0, 0)], 0.0);
        let mut place = TrainPlace {
            front: 110.0,
            length: 200.0,
            speed: 36.0,
            clock: 0.0,
        };
        conditions.update(&place);
        assert!(conditions.orders().sound_horn);
        place.front = 121.0;
        conditions.update(&place);
        assert!(conditions.states(4000.0).is_empty());
    }
}
