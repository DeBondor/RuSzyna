// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp, world/deer.h
//! Deer and wild boars which stand on the line and flee from trains.
//!
//! The host has a [`Keeper`]: it puts the animals before the trains, frightens them and says what it decided as [`Change`]s.
//! Everybody else has a [`Herds`] which takes them. Where every animal is at a moment follows from these few numbers alone, so
//! nothing is sent while they run, and all see the same to the last bit.

mod boar;
mod deer;
mod host;
mod spawn;
mod state;
#[cfg(test)]
mod tests;

pub use host::{Around, Keeper, KeeperState, Settings};
pub use spawn::Refusal;
pub use state::{
    Alarm, Animals, BOARS, BoarState, Change, DeerState, Heading, HerdState, Moment, Route, Snapshot, Spot,
    VeerState,
};

pub(crate) use boar::gait as boar_gait;
pub(crate) use deer::gait as deer_gait;

use boar::Herd;
use rsz_core::glam::DVec3;
use rsz_core::math;
use state::{alarm_is_sound, veer_is_sound};

use crate::stance::{Clip, Instance, Kind, Stance, yaw_of};

/// The most places with animals at a time.
pub const MOST_HERDS: usize = 64;
/// The most an animal leans with the ground, degrees.
const MOST_LEAN: f64 = 30.0;
/// It follows the slope this fast, a share of the difference a second.
const LEAN_RATE: f64 = 8.0;

/// An animal at a moment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown {
    pub(crate) position: DVec3,
    pub(crate) heading: DVec3,
    /// Up the slope, degrees.
    pub(crate) pitch: f64,
    pub(crate) clip: Clip,
    pub(crate) variant: u8,
    pub(crate) seconds: f64,
}

/// The lean `elapsed` seconds after it was 0, following `slope` at `LEAN_RATE`. The original does it step by step in each frame;
/// this is the same out of the slopes of the last moments, so it is the same at any frame rate and for who came later.
fn lean(elapsed: f64, slope: impl Fn(f64) -> f64) -> f64 {
    const SAMPLES: u32 = 16;
    /// What was longer ago than this doesn't matter, seconds.
    const MEMORY: f64 = 0.72;
    let step = elapsed.clamp(0.0, MEMORY) / f64::from(SAMPLES);
    let fade = math::exp(-LEAN_RATE * step);
    let (mut share, mut sum) = (1.0, 0.0);
    for i in 0..SAMPLES {
        let next = share * fade;
        sum += (share - next) * slope(elapsed - (f64::from(i) + 0.5) * step);
        share = next;
    }
    sum
}

#[derive(Clone, Debug)]
enum Place {
    Deer(DeerState),
    Boars(Box<Herd>),
}

/// All the animals at the line, the same at the host and at every player.
#[derive(Clone, Debug, Default)]
pub struct Herds {
    places: Vec<(u32, Place)>,
}

impl Herds {
    pub fn new() -> Self {
        Self {
            places: Vec::with_capacity(MOST_HERDS),
        }
    }

    /// Takes something the host decided. What makes no sense (an unknown number, a second alarm, numbers out of their bounds) is
    /// left out, and `false` says so.
    pub fn apply(&mut self, change: &Change) -> bool {
        match change {
            Change::Put { id, animals } => self.put(*id, animals.clone()),
            Change::DeerAlarm { id, alarm } => match self.find(*id) {
                Some(Place::Deer(deer)) if deer.alarm.is_none() && alarm_is_sound(alarm) => {
                    deer.alarm = Some(*alarm);
                    true
                }
                _ => false,
            },
            Change::HerdAlarm { id, alarms } => match self.find(*id) {
                Some(Place::Boars(herd))
                    if alarms.iter().all(alarm_is_sound)
                        && herd.state.boars.iter().all(|boar| boar.alarm.is_none()) =>
                {
                    for (boar, alarm) in herd.state.boars.iter_mut().zip(alarms) {
                        boar.alarm = Some(*alarm);
                    }
                    true
                }
                _ => false,
            },
            Change::Veer { id, boar, veer } => {
                let index = usize::from(*boar);
                match self.find(*id) {
                    Some(Place::Boars(herd))
                        if herd
                            .state
                            .boars
                            .get(index)
                            .is_some_and(|boar| boar.veer.is_none() && veer_is_sound(veer, boar)) =>
                    {
                        herd.state.boars[index].veer = Some(veer.clone());
                        herd.work_out(index);
                        true
                    }
                    _ => false,
                }
            }
            Change::BoarGone { id, boar } => match self.find(*id) {
                Some(Place::Boars(herd)) => herd
                    .state
                    .boars
                    .get_mut(usize::from(*boar))
                    .map(|boar| boar.gone = true)
                    .is_some(),
                _ => false,
            },
            Change::Gone { id } => {
                let before = self.places.len();
                self.places.retain(|(other, _)| other != id);
                self.places.len() != before
            }
        }
    }

    fn put(&mut self, id: u32, animals: Animals) -> bool {
        if self.places.len() >= MOST_HERDS || self.find(id).is_some() || !animals.is_sound() {
            return false;
        }
        let place = match animals {
            Animals::Deer(deer) => Place::Deer(deer),
            Animals::Boars(herd) => Place::Boars(Box::new(Herd::new(*herd))),
        };
        self.places.push((id, place));
        true
    }

    fn find(&mut self, id: u32) -> Option<&mut Place> {
        self.places
            .iter_mut()
            .find(|(other, _)| *other == id)
            .map(|(_, place)| place)
    }

    /// Everything there is now, for who joins or for a saved game.
    pub fn save(&self) -> Snapshot {
        let state = |(id, place): &(u32, Place)| {
            let animals = match place {
                Place::Deer(deer) => Animals::Deer(*deer),
                Place::Boars(herd) => Animals::Boars(Box::new(herd.state.clone())),
            };
            (*id, animals)
        };
        Snapshot(self.places.iter().map(state).collect())
    }

    /// Puts everything as it was saved. Returns how many of the places made no sense and were left out.
    pub fn restore(&mut self, snapshot: &Snapshot) -> usize {
        self.places.clear();
        let sound = snapshot
            .0
            .iter()
            .filter(|(id, animals)| self.put(*id, animals.clone()))
            .count();
        snapshot.0.len() - sound
    }

    /// How many animals there are.
    pub fn count(&self) -> usize {
        self.places
            .iter()
            .map(|(_, place)| match place {
                Place::Deer(_) => 1,
                Place::Boars(herd) => herd.state.boars.iter().filter(|boar| !boar.gone).count(),
            })
            .sum()
    }

    /// Adds the animals as they are at the moment `now` of the clock of the session, seconds.
    pub fn show(&self, now: f64, out: &mut Vec<Instance>) {
        let mut add = |kind, shown: Shown| {
            out.push(Instance {
                kind,
                position: shown.position,
                yaw: yaw_of(shown.heading),
                pitch: shown.pitch.to_radians(),
                roll: 0.0,
                scale: 1.0,
                stance: Stance::Clip {
                    clip: shown.clip,
                    variant: shown.variant,
                    seconds: shown.seconds as f32,
                },
            });
        };
        for (_, place) in &self.places {
            match place {
                Place::Deer(deer) => add(Kind::Deer, deer.shown(now)),
                Place::Boars(herd) => {
                    for boar in (0..BOARS).filter_map(|boar| herd.shown(boar, now)) {
                        add(Kind::Boar, boar);
                    }
                }
            }
        }
    }
}
