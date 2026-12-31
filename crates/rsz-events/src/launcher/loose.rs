// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/EvLaunch.cpp
//! A launcher which is none of the scenery: one a script makes.

use rsz_core::MemCellId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Comparison, Timing, Trigger};
use serde::{Deserialize, Serialize};

use super::{Observer, count, reaches};
use crate::events::Events;

/// A launcher which sets nothing off by itself: whoever has it asks in every step whether it goes off. It goes by the rules of those of the
/// scenery, but for one without a place, which goes off wherever the players are, and without any.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LooseLauncher {
    /// Where it is, and how near one has to be, metres; negative: any distance does.
    pub place: Option<(DVec3, f64)>,
    /// The key or the radio message it waits for.
    pub trigger: Option<Trigger>,
    /// When it goes off by itself.
    pub timing: Timing,
    /// What a memory cell has to hold.
    pub condition: Option<(MemCellId, Comparison)>,
    /// A train sets it off, not the camera.
    pub by_train: bool,
    timer: f64,
}

impl LooseLauncher {
    /// One which only has a time, counted from now.
    pub fn new(timing: Timing) -> Self {
        Self {
            place: None,
            trigger: None,
            timing,
            condition: None,
            by_train: false,
            timer: 0.0,
        }
    }

    fn allows(&self, events: &Events) -> bool {
        let Some((cell, comparison)) = &self.condition else {
            return true;
        };
        let contents = events.cell(*cell);
        contents.is_none_or(|cell| comparison.holds(&cell.text, cell.values))
    }

    /// Whether it goes off in this step, by its time or by a key. To be asked once a step: it counts its time by that.
    pub fn poll(&mut self, events: &Events, observers: &[Observer]) -> bool {
        if !self.allows(events) {
            return false;
        }
        let moment = events.state().moment();
        let near: Vec<&Observer> = match self.place {
            None => observers.iter().collect(),
            Some((place, radius)) => {
                let radius = if radius > 0.0 { radius * radius } else { radius };
                let near = |observer: &&Observer| reaches(place, radius, self.by_train, observer, moment.dt);
                let near: Vec<_> = observers.iter().filter(near).collect();
                if near.is_empty() {
                    return false;
                }
                near
            }
        };
        let (timer, is_time) = count(self.timer, self.timing, &moment);
        self.timer = timer;
        is_time || near.iter().any(|observer| observer.presses(self.trigger))
    }

    /// Whether a radio message sets it off.
    pub fn hears(&self, events: &Events, message: i32, from: DVec3) -> bool {
        let reaches = self
            .place
            .is_none_or(|(place, radius)| radius < 0.0 || place.distance_squared(from) < radius * radius);
        self.trigger == Some(Trigger::Radio(message)) && reaches && self.allows(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Moment;
    use crate::testing::{Yard, start};

    fn at(x: f64) -> Observer {
        Observer {
            position: DVec3::new(x, 0.0, 0.0),
            ..Observer::default()
        }
    }

    /// In which of so many steps of half a second it goes off.
    fn went_off(launcher: &mut LooseLauncher, observers: &[Observer], steps: u32) -> Vec<u32> {
        let (mut events, mut world) = (start("time 12:00 0 0 endtime"), Yard::default());
        let polled = (1..=steps).filter(|step| {
            let moment = Moment {
                now: f64::from(*step) / 2.0,
                dt: 0.5,
                hour: 12,
                ..Moment::default()
            };
            events.begin_step(&mut world, moment);
            launcher.poll(&events, observers)
        });
        polled.collect()
    }

    #[test]
    fn a_time_goes_on_without_anybody() {
        let mut every = LooseLauncher::new(Timing::Every(2.0));
        // as one of the scenery: more than two seconds, and then from nothing
        assert_eq!(went_off(&mut every, &[], 13), [6, 12]);
        let mut at_noon = LooseLauncher::new(Timing::At { hour: 12, minute: 0 });
        assert_eq!(went_off(&mut at_noon, &[], 9), [1]);
        assert!(went_off(&mut LooseLauncher::new(Timing::Never), &[], 9).is_empty());
    }

    #[test]
    fn one_with_a_place_goes_by_who_is_near() {
        let mut near = LooseLauncher {
            place: Some((DVec3::ZERO, 50.0)),
            ..LooseLauncher::new(Timing::Once)
        };
        assert!(went_off(&mut near, &[], 3).is_empty());
        assert!(went_off(&mut near, &[at(50.0)], 3).is_empty());
        assert_eq!(went_off(&mut near, &[at(90.0), at(49.0)], 3), [1]);
        let mut key = LooseLauncher {
            trigger: Some(Trigger::Key {
                code: b'K',
                shift: false,
            }),
            ..LooseLauncher::new(Timing::Never)
        };
        let pressing = Observer {
            keys: vec![b'K'],
            ..at(0.0)
        };
        assert_eq!(went_off(&mut key, &[at(0.0), pressing], 2), [1, 2]);
    }

    #[test]
    fn one_for_the_radio_hears_its_message_within_its_radius() {
        let events = start("time 12:00 0 0 endtime");
        let mut radio = LooseLauncher {
            place: Some((DVec3::ZERO, 50.0)),
            trigger: Some(Trigger::Radio(-1)),
            ..LooseLauncher::new(Timing::Never)
        };
        let heard =
            |radio: &LooseLauncher, message, x| radio.hears(&events, message, DVec3::new(x, 0.0, 0.0));
        assert_eq!(
            [(-1, 49.0), (-1, 51.0), (-3, 0.0)].map(|(message, x)| heard(&radio, message, x)),
            [true, false, false]
        );
        radio.place = None;
        assert!(heard(&radio, -1, 1e6));
    }
}
