// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.cpp
//! What a sound source plays: which samples are started, how many of each are active, and the crossing over between
//! the samples of a table.

use rsz_core::Rng;
use rsz_core::glam::DVec3;

use crate::bank::{SampleId, SoundBank};
use crate::definition::{Choice, SoundDef};
use crate::placement::{Placement, Proofing};

/// How a source is told to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Play {
    /// The main sample repeats until the source is stopped.
    pub looping: bool,
    /// No second copy starts while one plays.
    pub exclusive: bool,
    /// Started by an event of the scenery: [`crate::Audio::play_event`] starts it again once the listener is near.
    pub event: bool,
}

impl Play {
    /// Once; again on top of itself if it still plays.
    pub const ONCE: Self = Self {
        looping: false,
        exclusive: false,
        event: false,
    };
    /// Once, unless it still plays.
    pub const EXCLUSIVE: Self = Self {
        exclusive: true,
        ..Self::ONCE
    };
    /// Until stopped.
    pub const LOOPING: Self = Self {
        looping: true,
        ..Self::ONCE
    };

    /// Whether at most one copy of a sample plays.
    fn single(self) -> bool {
        self.looping || self.exclusive
    }
}

/// A place in the definition of a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Begin,
    Main,
    End,
    Chunk(usize),
}

/// The samples of an emitter, one played after another: the opening bookend followed by the sound itself, or one alone.
pub(crate) type Sequence = [Option<Part>; 2];

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Slot {
    pub sample: Option<SampleId>,
    /// Emitters playing the sample.
    pub playing: u32,
}

/// A sample of a table and the range of the parameter it covers: it rises from `fade_in` to `threshold`, and ends at
/// `fade_out`, having fallen from where the next one begins to rise.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Chunk {
    pub slot: Slot,
    pub threshold: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub pitch: f32,
}

/// A definition being played: the sound itself or its inside variant.
#[derive(Clone, Debug)]
pub(crate) struct Definition {
    pub begin: Slot,
    pub main: Slot,
    pub end: Slot,
    pub chunks: Vec<Chunk>,
    /// The main sample was given as a set: all recordings of it which were found. Empty where there is nothing to draw from.
    pub recordings: Vec<SampleId>,
    pub crossfade: i32,
    pub offset: Option<DVec3>,
    pub placement: Option<Placement>,
    pub range: Option<f32>,
    pub proofing: Option<Proofing>,
    /// The pitch this source is shifted by for its life.
    pub variation: Option<f32>,
    pub start: Option<f32>,
    pub flags: Play,
    /// The active emitters are to end.
    pub stop: bool,
    /// The next start is preceded by the opening bookend.
    pub play_beginning: bool,
    /// Whether it is the one the listener is to hear, of a sound and its inside variant, and since when.
    pub chosen: bool,
    pub switched: f64,
}

/// A time long before the first sound.
pub(crate) const LONG_AGO: f64 = -1.0e9;

/// The shift of the pitch drawn from a spread of the given width.
fn draw_variation(width: f32, rng: &mut Rng) -> f32 {
    let half = f64::from(width) * 0.5;
    if half > 0.0 {
        rng.range(1.0 - half, 1.0 + half) as f32
    } else {
        1.0
    }
}

/// The spread of the pitch of the sources which don't give their own.
pub(crate) fn default_variation(rng: &mut Rng) -> f32 {
    draw_variation(0.05, rng)
}

/// Whether a new playing draws its recording from the set anew (`sound_recordings::drawn_anew`). A loop keeps the one drawn when the sound
/// was made, as an engine or a compressor would change its voice at work, and so does a sound with an opening bookend, which goes over
/// into the main one. In the reference every playing gets the one of the load; eu07/maszyna#1403 changed that.
fn drawn_anew(count: usize, looping: bool, has_beginning: bool) -> bool {
    count > 1 && !looping && !has_beginning
}

/// The place in a set of so many recordings for a number drawn from 0 to 1, whose upper end can come up as well.
fn place_of(count: usize, drawn: f64) -> usize {
    ((drawn * count as f64) as usize).min(count.saturating_sub(1))
}

impl Definition {
    /// The definition with its samples drawn from the sets and asked for from the bank.
    pub fn new(def: &SoundDef, folder: Option<&str>, bank: &mut SoundBank, rng: &mut Rng) -> Self {
        let mut names = [const { String::new() }; 3];
        if let Some(set) = &def.set {
            let set = set.pick(rng).to_owned();
            for (name, part) in names.iter_mut().zip(set.split('|').filter(|p| !p.is_empty())) {
                *name = part.to_owned();
            }
        }
        for (name, choice) in names.iter_mut().zip([&def.begin, &def.main, &def.end]) {
            if let Some(choice) = choice {
                *name = choice.pick(rng).to_owned();
            }
        }
        let [begin, main, end] = names.map(|name| bank.fetch(&name, folder));
        // the recordings of a set belong to the main sample alone; the three parts of a `soundset:` stay together as drawn
        let mut recordings = Vec::new();
        if let Some(Choice::Any(choices)) = &def.main {
            let found = choices
                .iter()
                .filter_map(|choice| bank.fetch(choice.pick(rng), folder));
            recordings.extend(found);
        }
        // a file which isn't there would silence the sound it is drawn for
        let main = main.or_else(|| recordings.first().copied());
        if recordings.len() < 2 {
            recordings.clear();
        }
        // the same sample given as all the parts is a sound of one part
        let bookend = |sample: Option<SampleId>| sample.filter(|s| Some(*s) != main);
        let mut fetch = |choice: &Choice| bank.fetch(choice.pick(rng), folder);
        let chunks = def
            .chunks
            .iter()
            .map(|chunk| Chunk {
                slot: Slot {
                    sample: fetch(&chunk.file),
                    playing: 0,
                },
                threshold: chunk.threshold as f32,
                fade_in: 0.0,
                fade_out: 0.0,
                pitch: chunk.pitch,
            })
            .collect();
        let slot = |sample| Slot { sample, playing: 0 };
        let mut made = Self {
            begin: slot(bookend(begin)),
            main: slot(main),
            end: slot(bookend(end)),
            chunks,
            recordings,
            crossfade: def.crossfade,
            offset: def.offset,
            placement: def.placement,
            range: def.range,
            proofing: def.soundproofing,
            variation: def.pitch_variation.map(|width| draw_variation(width, rng)),
            start: def.start_offset,
            flags: Play::ONCE,
            stop: false,
            play_beginning: true,
            chosen: true,
            switched: LONG_AGO,
        };
        made.lay_out(def.chunk_range as f32);
        made
    }

    /// A definition of one sample, or of none for a sound which comes as it's made.
    pub fn of_sample(sample: Option<SampleId>) -> Self {
        Self {
            begin: Slot::default(),
            main: Slot { sample, playing: 0 },
            end: Slot::default(),
            chunks: Vec::new(),
            recordings: Vec::new(),
            crossfade: 0,
            offset: None,
            placement: None,
            range: None,
            proofing: None,
            variation: None,
            start: None,
            flags: Play::ONCE,
            stop: false,
            play_beginning: true,
            chosen: true,
            switched: LONG_AGO,
        }
    }

    /// The ranges of the chunks, which are sorted by the threshold.
    fn lay_out(&mut self, chunk_range: f32) {
        let share = self.crossfade as f32 / 100.0;
        for index in 0..self.chunks.len() {
            let threshold = self.chunks[index].threshold;
            let previous = index.checked_sub(1).map(|i| self.chunks[i].threshold);
            let next = self.chunks.get(index + 1).map(|c| c.threshold);
            let chunk = &mut self.chunks[index];
            chunk.fade_in = match previous {
                Some(previous) => threshold - share * (threshold - previous),
                None => threshold.max(0.0),
            };
            chunk.fade_out = next.unwrap_or(chunk_range.max(threshold));
        }
    }

    /// The same definition for another source: nothing of it plays yet. `chosen` for all but the inside variants.
    pub fn fresh(&self, chosen: bool) -> Self {
        let mut copy = Self {
            flags: Play::ONCE,
            stop: false,
            play_beginning: true,
            chosen,
            switched: LONG_AGO,
            ..self.clone()
        };
        for slot in [&mut copy.begin, &mut copy.main, &mut copy.end] {
            slot.playing = 0;
        }
        for chunk in &mut copy.chunks {
            chunk.slot.playing = 0;
        }
        copy
    }

    /// Whether nothing is to be heard; bookends alone don't count.
    pub fn is_empty(&self) -> bool {
        self.main.sample.is_none() && self.chunks.iter().all(|c| c.slot.sample.is_none())
    }

    /// Whether it plays a table of samples chosen by the parameter.
    pub fn is_combined(&self) -> bool {
        self.main.sample.is_none() && !self.chunks.is_empty()
    }

    /// Whether it plays; a closing bookend doesn't count.
    pub fn is_playing(&self) -> bool {
        self.begin.playing > 0 || self.main.playing > 0 || self.chunks.iter().any(|c| c.slot.playing > 0)
    }

    pub fn slot(&self, part: Part) -> &Slot {
        match part {
            Part::Begin => &self.begin,
            Part::Main => &self.main,
            Part::End => &self.end,
            Part::Chunk(index) => &self.chunks[index].slot,
        }
    }

    fn slot_mut(&mut self, part: Part) -> &mut Slot {
        match part {
            Part::Begin => &mut self.begin,
            Part::Main => &mut self.main,
            Part::End => &mut self.end,
            Part::Chunk(index) => &mut self.chunks[index].slot,
        }
    }

    /// Counts an emitter which takes up the part. True for the first one.
    pub fn take(&mut self, part: Part) -> bool {
        let slot = self.slot_mut(part);
        slot.playing += 1;
        slot.playing == 1
    }

    /// Counts off an emitter done with the part.
    pub fn give_back(&mut self, part: Part) {
        let slot = self.slot_mut(part);
        slot.playing = slot.playing.saturating_sub(1);
    }

    /// The sequences to start now, `point` being the parameter of a table.
    pub fn start(&mut self, point: f32, rng: &mut Rng) -> Vec<Sequence> {
        if self.main.sample.is_some() {
            let started = self.start_basic();
            let has_beginning = self.begin.sample.is_some();
            if started.is_some() && drawn_anew(self.recordings.len(), self.flags.looping, has_beginning) {
                let drawn = place_of(self.recordings.len(), rng.unit());
                self.main.sample = self.recordings.get(drawn).copied().or(self.main.sample);
            }
            started.into_iter().collect()
        } else {
            self.start_combined(point)
        }
    }

    fn start_basic(&mut self) -> Option<Sequence> {
        let begin = self.begin.sample.is_some();
        if self.is_playing() {
            // sounds of one part may play on top of themselves
            return (!self.flags.single() && !begin).then_some([Some(Part::Main), None]);
        }
        if self.play_beginning && begin {
            self.play_beginning = false;
            return Some([Some(Part::Begin), Some(Part::Main)]);
        }
        Some([Some(Part::Main), None])
    }

    fn start_combined(&mut self, point: f32) -> Vec<Sequence> {
        let mut started = Vec::new();
        for index in 0..self.chunks.len() {
            let chunk = &self.chunks[index];
            if point < chunk.fade_in {
                break;
            }
            let active = self.flags.single() && chunk.slot.playing > 0;
            if point >= chunk.fade_out || chunk.slot.sample.is_none() || active {
                continue;
            }
            let part = Part::Chunk(index);
            if index > 0 || self.begin.sample.is_none() {
                started.push([Some(part), None]);
            } else if self.begin.playing == 0 {
                // while the bookend plays the chunk is already waiting behind it
                if self.play_beginning {
                    self.play_beginning = false;
                    started.push([Some(Part::Begin), Some(part)]);
                } else {
                    started.push([Some(part), None]);
                }
            }
        }
        started
    }

    /// Ends what plays; returns the closing bookend to start, if there is one and it isn't to be skipped.
    pub fn stop(&mut self, skip_end: bool) -> Option<Sequence> {
        // stopped by the simulation, so the next time the sound begins anew
        self.play_beginning = true;
        self.flags = Play::ONCE;
        if !self.is_playing() {
            return None;
        }
        self.stop = true;
        // one more may play on top of one still sounding
        let end = !skip_end && self.end.sample.is_some() && self.end.playing < 2;
        end.then_some([Some(Part::End), None])
    }

    /// Whether the chunk still covers the parameter.
    pub fn covers(&self, index: usize, point: f32) -> bool {
        let chunk = &self.chunks[index];
        !self.flags.single() || (chunk.fade_in..chunk.fade_out).contains(&point)
    }

    /// The volume and the pitch of a part at the given parameter, for a source of the given pitch.
    pub fn blend(&self, part: Part, point: f32, pitch: f32) -> (f32, f32) {
        if self.main.sample.is_some() || self.chunks.is_empty() {
            return (1.0, pitch);
        }
        match part {
            Part::Chunk(index) => (self.fade(index, point), self.slide(index, point)),
            _ => (1.0, 1.0),
        }
    }

    /// The pitch slides from that of this chunk to that of the neighbour, whose own pitch meets it from the other side.
    fn slide(&self, index: usize, point: f32) -> f32 {
        let chunk = &self.chunks[index];
        let below = point < chunk.threshold;
        let neighbour = if below {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        let Some(neighbour) = neighbour.and_then(|i| self.chunks.get(i)) else {
            return 1.0;
        };
        let way = share_of(point, chunk.threshold, neighbour.threshold);
        1.0 + (neighbour.pitch / chunk.pitch - 1.0) * way
    }

    fn fade(&self, index: usize, point: f32) -> f32 {
        let chunk = &self.chunks[index];
        if self.crossfade == 0 {
            return 1.0;
        }
        if point < chunk.threshold {
            return if index > 0 {
                rise(share_of(point, chunk.fade_in, chunk.threshold))
            } else {
                1.0
            };
        }
        match self.chunks.get(index + 1) {
            Some(next) if point > next.fade_in => rise(1.0 - share_of(point, next.fade_in, chunk.fade_out)),
            _ => 1.0,
        }
    }
}

/// How far `x` is on the way from `from` to `to`, 0-1; a way of no length is done.
fn share_of(x: f32, from: f32, to: f32) -> f32 {
    if from == to {
        return 1.0;
    }
    ((x - from) / (to - from)).clamp(0.0, 1.0)
}

/// The curve of the fades of the chunks: close to a logarithmic one, 0.70 half way.
fn rise(linear: f32) -> f32 {
    linear / (1.0 - (1.0 - linear) * 0.57)
}

/// The parameter which chooses the samples of a table, from the pitch the simulation gives the source.
pub(crate) fn combined_point(pitch: f32) -> f32 {
    // most sounds use 0-1, taken as 0-99 so that a table which ends at 100 doesn't fall silent at the very top
    if pitch <= 1.0 {
        pitch.clamp(0.0, 0.99) * 100.0
    } else {
        pitch.max(0.0) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{BankOptions, tests::MemoryFiles};
    use crate::definition::Reading;

    fn make(text: &str) -> Definition {
        let mut files = MemoryFiles::default();
        for name in ["a", "b", "c", "d", "e"] {
            files = files.with(&format!("sounds/{name}.wav"), &[1; 10], 8000);
        }
        let mut bank = SoundBank::new(files, BankOptions::default());
        let mut warnings = Vec::new();
        let def = SoundDef::parse("test", text, Reading::default(), &mut warnings);
        assert!(warnings.is_empty(), "{warnings:?}");
        Definition::new(&def, None, &mut bank, &mut Rng::named(1, "test"))
    }

    fn sequences(definition: &mut Definition, point: f32) -> Vec<Sequence> {
        let started = definition.start(point, &mut Rng::named(2, "test"));
        for sequence in &started {
            definition.take(sequence[0].unwrap());
        }
        started
    }

    const TABLE: &str = "{ sound0: a pitch0: 1 sound50: b pitch50: 1.5 sound80: c pitch80: 2 crossfade: 40 }";

    #[test]
    fn the_table_is_laid_out() {
        let table = make(TABLE);
        let ranges: Vec<_> = table.chunks.iter().map(|c| (c.fade_in, c.fade_out)).collect();
        assert_eq!(
            ranges,
            [(0.0, 50.0), (50.0 - 50.0 * 0.4, 80.0), (80.0 - 30.0 * 0.4, 100.0)]
        );
        assert!(table.is_combined() && !table.is_empty() && !table.is_playing());
        // the end of the last range is never before its threshold
        assert_eq!(make("{ sound0: a sound300: b }").chunks[1].fade_out, 300.0);
        assert_eq!(make("{ sound-20: a }").chunks[0].fade_in, 0.0);
    }

    #[test]
    fn neighbours_cross_over_with_one_pitch() {
        let table = make(TABLE);
        for step in 0..=990 {
            let point = step as f32 * 0.1;
            let mut heard = Vec::new();
            for index in 0..3 {
                let (gain, slide) = table.blend(Part::Chunk(index), point, 0.3);
                if table.chunks[index].fade_in <= point && point < table.chunks[index].fade_out {
                    heard.push((gain, slide * table.chunks[index].pitch));
                }
            }
            assert!((1..=2).contains(&heard.len()), "{point}");
            // the recorded pitches meet at the same tone
            assert!(
                heard.iter().all(|h| (h.1 - heard[0].1).abs() < 1e-3),
                "{point} {heard:?}"
            );
            let power: f32 = heard.iter().map(|h| h.0 * h.0).sum();
            assert!((0.94..=1.001).contains(&power), "{point}: {power}");
        }
        assert_eq!(table.blend(Part::Begin, 40.0, 0.3), (1.0, 1.0));
        // a table without a crossfade switches
        let table = make("{ sound0: a sound50: b }");
        assert_eq!(table.blend(Part::Chunk(0), 49.0, 1.0), (1.0, 1.0));
        assert!(
            table.covers(1, 0.0),
            "only the looped and exclusive ones end when out of range"
        );
        // two chunks at one threshold make no division by zero
        let table = make("{ sound10: a sound10: b crossfade: 100 }");
        for index in 0..2 {
            let (gain, pitch) = table.blend(Part::Chunk(index), 10.0, 1.0);
            assert!(gain.is_finite() && pitch.is_finite());
        }
    }

    #[test]
    fn a_table_plays_one_copy_of_what_is_in_range() {
        let mut table = make(TABLE);
        table.flags = Play::LOOPING;
        assert_eq!(sequences(&mut table, 10.0), [[Some(Part::Chunk(0)), None]]);
        assert_eq!(sequences(&mut table, 40.0), [[Some(Part::Chunk(1)), None]]);
        assert!(sequences(&mut table, 40.0).is_empty());
        assert!(!table.covers(0, 60.0) && table.covers(1, 60.0));
        assert_eq!(table.stop(false), None);
        assert!(table.stop);
    }

    #[test]
    fn the_first_chunk_waits_behind_the_opening_bookend() {
        let mut table = make("{ soundbegin: d sound0: a sound50: b }");
        table.flags = Play::LOOPING;
        assert_eq!(
            sequences(&mut table, 0.0),
            [[Some(Part::Begin), Some(Part::Chunk(0))]]
        );
        assert!(sequences(&mut table, 0.0).is_empty());
        table.give_back(Part::Begin);
        // the simulation hasn't stopped it, so there's no beginning
        assert_eq!(sequences(&mut table, 0.0), [[Some(Part::Chunk(0)), None]]);
    }

    #[test]
    fn bookends_and_copies_of_a_single_sound() {
        let mut sound = make("{ soundbegin: a soundmain: b soundend: c }");
        sound.flags = Play::LOOPING;
        assert_eq!(
            sequences(&mut sound, 0.0),
            [[Some(Part::Begin), Some(Part::Main)]]
        );
        assert!(sequences(&mut sound, 0.0).is_empty());
        assert_eq!(sound.stop(false), Some([Some(Part::End), None]));
        assert_eq!(sound.stop(true), None);
        assert!(sound.play_beginning);
        sound.give_back(Part::Begin);
        assert_eq!(sound.stop(false), None, "nothing plays, nothing ends");

        let mut click = make("a");
        assert_eq!(sequences(&mut click, 0.0).len(), 1);
        assert_eq!(sequences(&mut click, 0.0).len(), 1);
        click.flags = Play::EXCLUSIVE;
        assert!(sequences(&mut click, 0.0).is_empty());
        assert_eq!(click.main.playing, 2);
        assert_eq!(click.fresh(true).main.playing, 0);
        // one sample for all the parts is a sound of one part
        let same = make("{ soundset: a|a|a }");
        assert!(same.begin.sample.is_none() && same.end.sample.is_none());
        assert!(make("{ soundend: a }").is_empty());
    }

    // the cases of `tests/unit/test_sound_recordings.cpp`
    #[test]
    fn only_a_sound_played_once_draws_a_recording_for_each_playing() {
        assert!(drawn_anew(3, false, false));
        // an engine or a compressor keeps its voice
        assert!(!drawn_anew(3, true, false));
        // the opening bookend goes over into the main sound
        assert!(!drawn_anew(3, false, true));
        // nothing to draw from
        assert!(!drawn_anew(1, false, false) && !drawn_anew(0, false, false));
    }

    #[test]
    fn every_recording_of_a_set_comes_up_equally_often() {
        let mut drawn = [0; 3];
        for number in 0..300 {
            drawn[place_of(3, (f64::from(number) + 0.5) / 300.0)] += 1;
        }
        assert_eq!(drawn, [100; 3]);
        assert_eq!((place_of(3, 0.0), place_of(3, 1.0)), (0, 2));
    }

    #[test]
    fn the_parameter_of_a_table() {
        assert_eq!(combined_point(1.0), 99.0);
        assert_eq!(combined_point(-1.0), 0.0);
        assert_eq!(combined_point(0.5), 50.0);
        assert_eq!(combined_point(15.0), 1500.0);
    }

    #[test]
    fn variations_of_the_pitch() {
        let mut rng = Rng::named(3, "pitch");
        assert_eq!(draw_variation(0.0, &mut rng), 1.0);
        for _ in 0..1000 {
            assert!((0.975..=1.025).contains(&default_variation(&mut rng)));
            assert!((0.5..=1.5).contains(&draw_variation(1.0, &mut rng)));
        }
    }
}
