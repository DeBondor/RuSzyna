// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/sounds.cpp, vehicle/cab/setup.cpp (LoadMMediaFile, InitializeCab)
//! What is heard in a cab, as data: the sounds to start once, and those which go on with their volume and pitch.

use std::collections::{BTreeMap, VecDeque};

use rsz_vehicle_def::cab::CabSound;
use rsz_vehicle_def::mmd::SoundSlot;
use rsz_vehicle_def::sound::{Formula, SoundDef};
use serde::{Deserialize, Serialize};

use crate::gauge::GaugeSound;

/// More sounds than a cab ever starts between two pictures.
const MOST_CUES: usize = 256;

/// Which sound of the vehicle it is; [`crate::Cab::sound`] gives its definition and its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SoundSource {
    /// One of the cab.
    Cab(CabSound),
    /// One of a control, by its place in [`crate::Panel::gauges`].
    Gauge(usize, GaugeSound),
    /// Of a lamp, by its place in [`crate::Panel::lamps`]: lit, or put out.
    Lamp(usize, bool),
    /// One of the vehicle.
    Vehicle(SoundSlot),
}

/// A sound to be started once.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SoundCue {
    /// Which one.
    pub source: SoundSource,
    /// Not if it still plays.
    pub is_exclusive: bool,
    /// Its volume.
    pub gain: f32,
}

/// A sound which goes on.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loop {
    /// Its volume.
    pub gain: f32,
    /// Its pitch.
    pub pitch: f32,
}

/// The sounds started of late, each with a number: several may hear them, and none of them takes them from the others.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cues {
    /// How many there were in all.
    count: u64,
    /// The last of them.
    kept: VecDeque<SoundCue>,
}

impl Cues {
    /// One more. The oldest makes room for it, so who doesn't listen doesn't run out of memory.
    pub fn add(&mut self, cue: SoundCue) {
        if self.kept.len() >= MOST_CUES {
            self.kept.pop_front();
        }
        self.kept.push_back(cue);
        self.count += 1;
    }

    /// How many there were in all.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Those since there were so many, as far as they are still known.
    pub fn since(&self, count: u64) -> impl Iterator<Item = &SoundCue> {
        let new = usize::try_from(self.count.saturating_sub(count)).unwrap_or(usize::MAX);
        self.kept.iter().skip(self.kept.len().saturating_sub(new))
    }
}

/// The sounds of a cab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CabNoise {
    cues: Cues,
    loops: BTreeMap<CabSound, Loop>,
}

/// `offset + factor * quantity`
pub(crate) fn by(formula: &Formula, quantity: f64) -> f64 {
    f64::from(formula.offset) + f64::from(formula.factor) * quantity
}

/// The volume and the pitch a sound has by its definition alone.
pub(crate) fn plain(definition: &SoundDef) -> Loop {
    Loop {
        gain: by(&definition.amplitude, 1.0) as f32,
        pitch: by(&definition.frequency, 1.0) as f32,
    }
}

impl CabNoise {
    /// With those which go on, as they were remembered.
    pub(crate) fn of_loops(loops: BTreeMap<CabSound, Loop>) -> Self {
        Self {
            cues: Cues::default(),
            loops,
        }
    }

    /// Starts a sound once.
    pub(crate) fn play(&mut self, source: SoundSource) {
        self.cue(SoundCue {
            source,
            is_exclusive: false,
            gain: 1.0,
        });
    }

    /// Starts a sound once.
    pub(crate) fn cue(&mut self, cue: SoundCue) {
        self.cues.add(cue);
    }

    /// Keeps a sound going, or ends it.
    pub(crate) fn hold(&mut self, sound: CabSound, state: Option<Loop>) {
        match state {
            Some(state) => {
                self.loops.insert(sound, state);
            }
            None => {
                self.loops.remove(&sound);
            }
        }
    }

    /// One of those which go on.
    pub(crate) fn looping(&self, sound: CabSound) -> Option<Loop> {
        self.loops.get(&sound).copied()
    }

    /// The sounds which go on now; one which isn't here any more has ended.
    pub fn loops(&self) -> &BTreeMap<CabSound, Loop> {
        &self.loops
    }

    /// The sounds started of late.
    pub fn cues(&self) -> &Cues {
        &self.cues
    }

    /// Takes the sounds started of late out.
    pub fn take_cues(&mut self) -> Vec<SoundCue> {
        self.cues.kept.drain(..).collect()
    }

    /// Everything ends: the crew left.
    pub(crate) fn silence(&mut self) {
        self.loops.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_hear_the_same_cues() {
        let cue = |gain: f32| SoundCue {
            source: SoundSource::Cab(CabSound::Switch),
            is_exclusive: false,
            gain,
        };
        let mut cues = Cues::default();
        let gains = |cues: &Cues, count| cues.since(count).map(|cue| cue.gain).collect::<Vec<_>>();
        cues.add(cue(1.0));
        cues.add(cue(2.0));
        assert_eq!((gains(&cues, 0), gains(&cues, 1)), (vec![1.0, 2.0], vec![2.0]));
        assert!(gains(&cues, 2).is_empty() && gains(&cues, 9).is_empty());
        for _ in 0..1000 {
            cues.add(cue(3.0));
        }
        assert_eq!((cues.count(), gains(&cues, 2).len()), (1002, MOST_CUES));
        assert_eq!(gains(&cues, 1001), [3.0]);
    }
}
