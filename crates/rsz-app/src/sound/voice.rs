// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.h (m_amplitudefactor, m_frequencyfactor and what the rules ask of a source)
//! A sound of a vehicle or of a cab as its rules work it: a source with its formulas, and whether it goes on now.

use rsz_audio::{Audio, Choice, ChunkDef, Formula, Placement, Play, SoundDef, SourceId, SourceSetup};
use rsz_core::glam::DVec3;
use rsz_vehicle_def::sound::{self as def, Placement as At};

fn choice(own: &def::Choice) -> Choice {
    match own {
        def::Choice::One(name) => Choice::One(name.clone()),
        def::Choice::Any(all) => Choice::Any(all.iter().map(choice).collect()),
    }
}

fn formula(own: &def::Formula) -> Formula {
    Formula {
        factor: own.factor,
        offset: own.offset,
    }
}

/// A sound of a vehicle, as the mixer takes it.
pub fn definition(own: &def::SoundDef) -> SoundDef {
    SoundDef {
        set: own.set.as_ref().map(choice),
        begin: own.begin.as_ref().map(choice),
        main: own.main.as_ref().map(choice),
        end: own.end.as_ref().map(choice),
        chunks: own
            .chunks
            .iter()
            .map(|chunk| ChunkDef {
                threshold: chunk.threshold,
                file: choice(&chunk.file),
                pitch: chunk.pitch,
            })
            .collect(),
        crossfade: own.crossfade,
        chunk_range: own.chunk_range,
        placement: own.placement.map(|placement| match placement {
            At::General => Placement::General,
            At::Internal => Placement::Internal,
            At::Engine => Placement::Engine,
            At::External => Placement::External,
            At::Custom => Placement::Custom,
        }),
        range: own.range,
        // where it is, whoever makes the source says: a device may be there more than once
        offset: None,
        soundproofing: own.soundproofing,
        pitch_variation: own.pitch_variation,
        start_offset: own.start_offset,
        amplitude: formula(&own.amplitude),
        frequency: formula(&own.frequency),
        inside: own.inside.as_ref().map(|inside| {
            let mut own = definition(inside);
            own.offset = inside.offset.map(|place| DVec3::from(place.map(f64::from)));
            Box::new(own)
        }),
    }
}

/// How far off a sound is begun, metres: beyond that there is no use in having it.
pub fn reach(range: f32) -> f64 {
    if range == -1.0 {
        return f64::INFINITY;
    }
    f64::from((range * 5.0).abs()).min(crate::world::running::noises::EARSHOT)
}

/// A source with what its rules go by.
#[derive(Clone, Debug)]
pub struct Voice {
    /// The source.
    pub id: SourceId,
    /// From a quantity to the volume.
    pub amplitude: Formula,
    /// From a quantity to the pitch.
    pub frequency: Formula,
    /// It has a table of recordings, which the pitch chooses from.
    pub is_combined: bool,
    /// It has recordings to begin and to end with.
    pub has_bookends: bool,
    /// It has a recording to end with.
    pub has_end: bool,
    /// Where it is along the vehicle, metres ahead of its middle.
    pub along: f64,
    /// The volume and the pitch it was given last.
    pub level: [f32; 2],
    /// It was begun and not ended yet, whether it is heard or not.
    pub is_on: bool,
}

impl Voice {
    /// Makes the source. Nothing for a sound without any file.
    pub fn new(audio: &mut Audio, own: &def::SoundDef, setup: SourceSetup) -> Option<Self> {
        Self::of_definition(audio, &definition(own), setup)
    }

    /// The same of a definition the mixer takes.
    pub fn of_definition(audio: &mut Audio, own: &SoundDef, setup: SourceSetup) -> Option<Self> {
        let along = setup.offset.z;
        let id = audio.add(own, setup);
        if audio.is_empty(id) {
            audio.remove(id);
            return None;
        }
        Some(Self {
            id,
            amplitude: own.amplitude,
            frequency: own.frequency,
            is_combined: audio.is_combined(id),
            has_bookends: audio.has_bookends(id),
            has_end: audio.has_end(id),
            along,
            level: [1.0, 1.0],
            is_on: false,
        })
    }

    /// The volume by the formula of the sound.
    pub fn gain_at(&self, quantity: f64) -> f64 {
        f64::from(self.amplitude.offset) + f64::from(self.amplitude.factor) * quantity
    }

    /// The pitch by the formula of the sound.
    pub fn pitch_at(&self, quantity: f64) -> f64 {
        f64::from(self.frequency.offset) + f64::from(self.frequency.factor) * quantity
    }

    /// Gives it a volume and a pitch.
    pub fn set(&mut self, audio: &mut Audio, gain: f64, pitch: f64) {
        self.set_gain(audio, gain);
        self.set_pitch(audio, pitch);
    }

    /// Gives it a volume.
    pub fn set_gain(&mut self, audio: &mut Audio, gain: f64) {
        self.level[0] = (gain as f32).clamp(0.0, 2.0);
        audio.set_gain(self.id, self.level[0]);
    }

    /// Gives it a pitch.
    pub fn set_pitch(&mut self, audio: &mut Audio, pitch: f64) {
        self.level[1] = pitch as f32;
        audio.set_pitch(self.id, self.level[1]);
    }

    /// The volume it has.
    pub fn gain(&self) -> f64 {
        f64::from(self.level[0])
    }

    /// It goes on for now.
    pub fn hold(&mut self, audio: &mut Audio) {
        self.is_on = true;
        audio.play(self.id, Play::LOOPING);
    }

    /// It sounds once, on top of itself if it still does.
    pub fn once(&mut self, audio: &mut Audio) {
        self.is_on = true;
        audio.play(self.id, Play::ONCE);
    }

    /// It sounds once, unless it still does.
    pub fn exclusive(&mut self, audio: &mut Audio) {
        self.is_on = true;
        audio.play(self.id, Play::EXCLUSIVE);
    }

    /// It ends, with its last recording.
    pub fn stop(&mut self, audio: &mut Audio) {
        self.end(audio, false);
    }

    /// It ends; `skip` leaves its last recording out.
    pub fn end(&mut self, audio: &mut Audio, skip: bool) {
        if std::mem::take(&mut self.is_on) {
            audio.stop(self.id, skip);
        }
    }

    /// It goes on, or ends.
    pub fn hold_if(&mut self, audio: &mut Audio, goes_on: bool) {
        if goes_on {
            self.hold(audio);
        } else {
            self.stop(audio);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_of_a_vehicle_keeps_all_it_has() {
        let mut own = def::SoundDef {
            main: Some(def::Choice::Any(vec![
                def::Choice::One("a".into()),
                def::Choice::One("b".into()),
            ])),
            range: Some(50.0),
            placement: Some(At::Engine),
            offset: Some([1.0, 2.0, 3.0]),
            soundproofing: Some([0.5; 6]),
            ..def::SoundDef::default()
        };
        own.amplitude.factor = 0.25;
        own.inside = Some(Box::new(def::SoundDef::single("inside")));
        let made = definition(&own);
        assert_eq!(made.files(), ["a", "b", "inside"]);
        assert_eq!(made.placement, Some(Placement::Engine));
        assert_eq!((made.range, made.offset), (Some(50.0), None));
        assert_eq!(made.soundproofing, Some([0.5; 6]));
        assert_eq!(made.amplitude.at(2.0), 0.5);
        assert_eq!((reach(50.0), reach(-10.0), reach(1000.0)), (250.0, 50.0, 2750.0));
    }
}
