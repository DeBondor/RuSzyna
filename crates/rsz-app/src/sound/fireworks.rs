// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/fireworks.cpp (loadSounds, recordings, hear)
//! The bangs of the fireworks, by the recordings of the installation in `sounds/fireworks`: `launch_1` to `launch_8`, `burst_1` and so on,
//! `crackle_1`, `distant_1`, as many as there are. Without them the fireworks are silent.

use rsz_audio::{Audio, Placement, Play, SoundDef, SourceId, SourceSetup};
use rsz_core::Rng;

use crate::fireworks::{Bang, Heard};

/// How far a burst and a shell going up are heard, metres.
const BURST_RANGE: f32 = 4000.0;
const LAUNCH_RANGE: f32 = 900.0;
/// More at a time are lost among the others.
const VOICES: usize = 32;
const MOST_RECORDINGS: usize = 8;

/// The recordings there are, by what they are of.
struct Recordings([Vec<String>; 4]);

impl Recordings {
    fn find(mut is_there: impl FnMut(&str) -> bool) -> Self {
        Self(["launch", "burst", "crackle", "distant"].map(|kind| {
            let names = (1..=MOST_RECORDINGS).map(|number| format!("fireworks/{kind}_{number}"));
            names.filter(|name| is_there(name)).collect()
        }))
    }

    /// Those of a bang, or those nearest to it where there are none of it.
    fn of(&self, bang: Bang) -> &[String] {
        let [launch, burst, crackle, distant] = &self.0;
        let own = match bang {
            Bang::Launch => return launch,
            Bang::Burst => burst,
            Bang::Crackle => crackle,
            Bang::Distant => distant,
        };
        if own.is_empty() { burst } else { own }
    }
}

/// The sounds of the fireworks.
pub(super) struct Bangs {
    /// Looked for with the first bang.
    recordings: Option<Recordings>,
    playing: Vec<SourceId>,
    rng: Rng,
}

impl Default for Bangs {
    fn default() -> Self {
        Self {
            recordings: None,
            playing: Vec::new(),
            rng: Rng::named(0, "sounds of fireworks"),
        }
    }
}

impl Bangs {
    /// Plays what has come to the ears.
    pub fn play(&mut self, audio: &mut Audio, all: &[Heard]) {
        if all.is_empty() && self.playing.is_empty() {
            return;
        }
        self.playing.retain(|source| {
            let plays = audio.is_playing(*source);
            if !plays {
                audio.remove(*source);
            }
            plays
        });
        for heard in all {
            let recordings = self
                .recordings
                .get_or_insert_with(|| Recordings::find(|name| audio.bank().find_file(name, None).is_some()));
            let names = recordings.of(heard.bang);
            let chosen = (self.rng.unit() * names.len() as f64) as usize;
            let Some(name) = names.get(chosen).filter(|_| self.playing.len() < VOICES) else {
                continue;
            };
            let range = if heard.bang == Bang::Launch {
                LAUNCH_RANGE
            } else {
                BURST_RANGE
            };
            let setup = SourceSetup {
                placement: Placement::External,
                ..SourceSetup::at(heard.place, range)
            };
            let source = audio.add(&SoundDef::single(name.as_str()), setup);
            audio.set_pitch(source, self.rng.range(0.92, 1.08) as f32);
            audio.play(source, Play::ONCE);
            self.playing.push(source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_no_recording_sounds_as_what_is_nearest_to_it() {
        let there = [
            "fireworks/burst_1",
            "fireworks/burst_3",
            "fireworks/distant_8",
            "fireworks/distant_9",
        ];
        let found = Recordings::find(|name| there.contains(&name));
        assert_eq!(found.of(Bang::Burst), ["fireworks/burst_1", "fireworks/burst_3"]);
        assert_eq!(found.of(Bang::Crackle), found.of(Bang::Burst));
        assert_eq!(found.of(Bang::Distant), ["fireworks/distant_8"]);
        assert!(
            found.of(Bang::Launch).is_empty(),
            "a burst isn't heard as a shell goes up"
        );
    }
}
