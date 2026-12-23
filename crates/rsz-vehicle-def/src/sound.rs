// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.cpp, audio/soundvariants.cpp, utilities/datanumber.h
//! The definition of a sound, as the `.mmd` files give it: a block in braces, or names and numbers in one line.
//!
//! The fields are those of the definition in `rsz-audio`, with the defaults of the device of the vehicle filled in.

use rsz_text::{Breaks, Case, Message, RandomSource, Reader, Severity, leading_f64, leading_i64};
use serde::{Deserialize, Serialize};

use crate::macros::{Words, data, words};

/// How deep sets in brackets may be nested, and how many names and chunks a sound may have.
const MAX_DEPTH: usize = 16;
const MAX_NAMES: usize = 4096;

words! {
    /// Where in the vehicle a sound comes from, which decides what muffles it.
    pub enum Placement {
        /// As loud inside as outside.
        General "general",
        /// Inside of the cabs.
        Internal "internal",
        /// In the engine compartment.
        Engine "engine",
        /// Outside.
        External "external",
        /// Muffled only by its own soundproofing.
        Custom "custom",
    }
}

/// A name, or a set in brackets one of which is drawn for each vehicle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Choice {
    /// Always this one.
    One(String),
    /// One of these, each as likely as the others; a set among them counts as one.
    Any(Vec<Choice>),
}

impl Choice {
    /// All the names which may be drawn.
    pub fn names(&self) -> Vec<&str> {
        match self {
            Self::One(name) => vec![name],
            Self::Any(choices) => choices.iter().flat_map(Self::names).collect(),
        }
    }

    /// The name drawn. `None` for an empty set.
    pub fn pick(&self, random: &mut dyn RandomSource) -> Option<&str> {
        match self {
            Self::One(name) => Some(name),
            Self::Any(choices) => {
                let index = if choices.len() > 1 {
                    random.below(choices.len())
                } else {
                    0
                };
                choices.get(index)?.pick(random)
            }
        }
    }

    /// The next name or set, in lower case and with `/` between the folders. `None` at the end of the text.
    pub(crate) fn read(reader: &mut Reader, breaks: &Breaks) -> Option<Self> {
        let mut left = MAX_NAMES;
        let name = name(reader, breaks)?;
        Some(if name == "[" {
            Self::set(reader, breaks, 0, &mut left)
        } else {
            Self::One(name)
        })
    }

    fn set(reader: &mut Reader, breaks: &Breaks, depth: usize, left: &mut usize) -> Self {
        let mut choices = Vec::new();
        loop {
            match name(reader, breaks) {
                None => {
                    reader.report(Severity::Error, "the set of names has no closing `]`");
                    break;
                }
                Some(name) if name == "]" => break,
                Some(name) if name == "[" && depth < MAX_DEPTH => {
                    choices.push(Self::set(reader, breaks, depth + 1, left))
                }
                Some(name) => {
                    if *left > 0 {
                        *left -= 1;
                        choices.push(Self::One(name));
                        if *left == 0 {
                            reader.report(
                                Severity::Error,
                                format!("the set has more than {MAX_NAMES} names; the rest is left out"),
                            );
                        }
                    }
                }
            }
        }
        Self::Any(choices)
    }
}

fn name(reader: &mut Reader, breaks: &Breaks) -> Option<String> {
    reader
        .token_with(breaks, Case::Lower)
        .map(|token| token.text.replace('\\', "/"))
}

data! {
    /// What a quantity (a speed, a pressure) is turned into a volume or a pitch with: `offset + factor * quantity`.
    pub struct Formula {
        /// What the quantity is multiplied by.
        pub factor: f32 = 1.0,
        /// What is added.
        pub offset: f32,
    }

    /// One recording of a sound made of many, for a value of the parameter the device of the vehicle gives.
    pub struct SoundChunk {
        /// The value of the parameter it is for.
        pub threshold: i32,
        /// Its file.
        pub file: Choice = Choice::Any(Vec::new()),
        /// The pitch it is recorded at.
        pub pitch: f32 = 1.0,
    }

    /// A sound.
    pub struct SoundDef {
        /// `begin|main|end` in one, in place of the three which follow.
        pub set: Option<Choice>,
        /// The recording it begins with.
        pub begin: Option<Choice>,
        /// The recording which is played or repeated.
        pub main: Option<Choice>,
        /// The recording it ends with.
        pub end: Option<Choice>,
        /// The recordings by the value of a parameter, in its order.
        pub chunks: Vec<SoundChunk>,
        /// The part of the range of a chunk in which it goes over to the next one [%].
        pub crossfade: i32,
        /// The least end of the range of the last chunk.
        pub chunk_range: i32 = 100,
        /// Where it comes from. Nothing only in `inside`, where it is that of the sound around.
        pub placement: Option<Placement>,
        /// How far it is heard [m]; -1 everywhere, less than that: in that distance, but at the place of the listener. Nothing
        /// only in `inside`.
        pub range: Option<f32>,
        /// Its place in the vehicle [m]: to the left, up, forward. Nothing: that of the device.
        pub offset: Option<[f32; 3]>,
        /// How much of the amplitude the walls let through to a listener in the rear cab, the engine compartment, the front cab,
        /// at the window, at a camera which follows the vehicle and at a free one; -1 where it isn't set. Nothing: as the
        /// vehicle has for the placement.
        pub soundproofing: Option<[f32; 6]>,
        /// The width of the random spread of the pitch, 0 to 1. Nothing: a spread of 5%.
        pub pitch_variation: Option<f32>,
        /// Where in the recording it starts, 0 to 1.
        pub start_offset: Option<f32>,
        /// The volume.
        pub amplitude: Formula,
        /// The pitch.
        pub frequency: Formula,
        /// What a listener shut in the same vehicle hears in place of this sound.
        pub inside: Option<Box<SoundDef>>,
    }
}

impl SoundDef {
    /// A sound of one recording.
    pub fn single(file: &str) -> Self {
        Self {
            main: Some(Choice::One(file.to_owned())),
            ..Self::default()
        }
    }

    /// There is nothing to hear; what it begins and ends with doesn't count.
    pub fn is_empty(&self) -> bool {
        self.main.is_none() && self.set.is_none() && self.chunks.is_empty()
    }

    /// It has a recording to begin or to end with.
    pub fn has_bookends(&self) -> bool {
        self.begin.is_some() || self.end.is_some() || self.set.is_some()
    }

    /// The names of all the files it may play.
    pub fn files(&self) -> Vec<&str> {
        let whole = [&self.begin, &self.main, &self.end]
            .into_iter()
            .flatten()
            .flat_map(Choice::names);
        let sets = self
            .set
            .iter()
            .flat_map(Choice::names)
            .flat_map(|set| set.split('|'))
            .filter(|name| !name.is_empty());
        let chunks = self.chunks.iter().flat_map(|chunk| chunk.file.names());
        let inside = self.inside.iter().flat_map(|inside| inside.files());
        whole.chain(sets).chain(chunks).chain(inside).collect()
    }
}

/// How a sound of a device is given when it isn't a block: which names and numbers stand in the line, in this order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Form {
    /// The recordings to begin, to repeat and to end with, and not just one.
    pub multipart: bool,
    pub range: bool,
    pub amplitude: bool,
    pub frequency: bool,
}

/// Reads a sound over what `sound` has as the defaults of the device.
pub(crate) fn read(reader: &mut Reader, form: Form, mut sound: SoundDef) -> SoundDef {
    let Some(first) = Choice::read(reader, &Breaks::COMMAS) else {
        reader.report(Severity::Error, "expected a sound, but the text ends here");
        return sound;
    };
    if first == Choice::One("{".to_owned()) {
        block(reader, &mut sound, false);
    } else {
        line(reader, form, first, &mut sound);
    }
    // the same recording as all the three parts
    for part in [&mut sound.begin, &mut sound.end] {
        if part.is_some() && *part == sound.main {
            *part = None;
        }
    }
    if let Some(inside) = &sound.inside
        && inside.chunks.is_empty() != sound.chunks.is_empty()
    {
        // the device drives the two kinds differently
        let kind = |sound: &SoundDef| {
            if sound.chunks.is_empty() {
                "a single recording"
            } else {
                "a table of recordings"
            }
        };
        reader.report(
            Severity::Error,
            format!(
                "`inside:` is {} and the sound around it {}; `inside:` is left out",
                kind(inside),
                kind(&sound)
            ),
        );
        sound.inside = None;
    }
    sound
}

/// Names and numbers in one line. Numbers which aren't there leave the defaults.
fn line(reader: &mut Reader, form: Form, first: Choice, sound: &mut SoundDef) {
    if form.multipart {
        sound.begin = Some(first);
        sound.main = Choice::read(reader, &Breaks::COMMAS);
        sound.end = Choice::read(reader, &Breaks::COMMAS);
    } else {
        sound.main = Some(first);
    }
    // a word in place of a number is 0, as in the original
    if form.range && reader.peek().is_some() {
        sound.range = Some(reader.read("the range of the sound").unwrap_or_default());
    }
    for (wanted, formula, name) in [
        (form.amplitude, &mut sound.amplitude, "the volume"),
        (form.frequency, &mut sound.frequency, "the pitch"),
    ] {
        if wanted && reader.peek().is_some() {
            formula.factor = reader.read(&format!("the factor of {name}")).unwrap_or_default();
            formula.offset = reader.read(&format!("the offset of {name}")).unwrap_or_default();
        }
    }
}

/// The keys up to the closing brace.
fn block(reader: &mut Reader, sound: &mut SoundDef, is_inside: bool) {
    let start = reader.place();
    // blocks within `inside:` belong to it, whatever they are
    let mut open = 0_usize;
    loop {
        let Some(key) = reader
            .token_with(&Breaks::VECTORS, Case::Lower)
            .map(|token| token.text.to_owned())
        else {
            // told where it begins, for at the end of the text nobody would look for the brace
            let english = "the sound which begins here has no `}` after it, so it takes the rest of the text";
            reader.tell_at(
                &start,
                Severity::Error,
                Message::new("vehicle.sound-open", english),
            );
            break;
        };
        match key.as_str() {
            "}" if open == 0 => break,
            "}" => open -= 1,
            "{" if is_inside => open += 1,
            _ => entry(reader, sound, &key, is_inside),
        }
    }
    sound.chunks.sort_by_key(|chunk| chunk.threshold);
}

fn entry(reader: &mut Reader, sound: &mut SoundDef, key: &str, is_inside: bool) {
    let names = &Breaks::COMMAS;
    match key {
        "soundmain:" => sound.main = Choice::read(reader, names),
        "soundbegin:" => sound.begin = Choice::read(reader, names),
        "soundend:" => sound.end = Choice::read(reader, names),
        "soundset:" => {
            sound.set = Choice::read(reader, names);
            (sound.begin, sound.main, sound.end) = (None, None, None);
        }
        "soundproofing:" => sound.soundproofing = Some(soundproofing(reader)),
        "inside:" => inside(reader, sound, is_inside),
        "pitchvariation:" => sound.pitch_variation = Some(share(reader, "the spread of the pitch")),
        "startoffset:" => sound.start_offset = Some(share(reader, "the start in the recording")),
        "crossfade:" => {
            sound.crossfade = reader
                .read_with::<i32>(names, "the crossfade")
                .unwrap_or_default()
                .clamp(0, 100);
        }
        "placement:" => {
            let name = reader
                .token_with(names, Case::Lower)
                .map(|token| token.text.to_owned())
                .unwrap_or_default();
            match Placement::from_word(&name) {
                Some(placement) => sound.placement = Some(placement),
                None => {
                    // the original goes on without a word
                    let english =
                        "placement: {found}: expected internal, engine, external, custom or general";
                    let message = Message::new("vehicle.sound-placement", english).with("found", name);
                    reader.tell(Severity::Warning, message);
                }
            }
        }
        "offset:" => {
            let point = [(); 3].map(|()| reader.read_with::<f32>(&Breaks::VECTORS, "the place of the sound"));
            sound.offset = Some(point.map(Option::unwrap_or_default));
        }
        "frequencyfactor:" => number(reader, key, &mut sound.frequency.factor),
        "frequencyoffset:" => number(reader, key, &mut sound.frequency.offset),
        "amplitudefactor:" => number(reader, key, &mut sound.amplitude.factor),
        "amplitudeoffset:" => number(reader, key, &mut sound.amplitude.offset),
        "range:" => {
            sound.range = Some(
                reader
                    .read_with(names, "the range of the sound")
                    .unwrap_or_default(),
            );
        }
        _ => numbered(reader, sound, key),
    }
}

/// `soundN:` and `pitchN:`, and the keys nobody knows.
fn numbered(reader: &mut Reader, sound: &mut SoundDef, key: &str) {
    let is_sound = key.starts_with("sound");
    let threshold = numbered_key(key);
    if !(is_sound || key.starts_with("pitch")) || threshold == KeyNumber::None {
        // its value is read as the next key
        if key.ends_with(':') {
            let message =
                Message::new("vehicle.sound-unknown-key", "`{key}` is unknown in a sound").with("key", key);
            reader.tell(Severity::Warning, message);
        }
        return;
    }
    if threshold == KeyNumber::Bad {
        reader.report(
            Severity::Error,
            format!("`{key}` has no number to read; it is left out"),
        );
    }
    if is_sound {
        let file = Choice::read(reader, &Breaks::COMMAS);
        let (KeyNumber::Number(threshold), Some(file)) = (threshold, file) else {
            return;
        };
        if sound.chunks.len() < MAX_NAMES {
            sound.chunks.push(SoundChunk {
                threshold,
                file,
                pitch: 1.0,
            });
        } else {
            reader.report(
                Severity::Error,
                format!("the sound has more than {MAX_NAMES} recordings"),
            );
        }
        return;
    }
    let pitch: f32 = reader
        .read_with(&Breaks::COMMAS, "the pitch of a recording")
        .unwrap_or_default();
    let KeyNumber::Number(threshold) = threshold else {
        return;
    };
    match sound.chunks.iter_mut().find(|chunk| chunk.threshold == threshold) {
        Some(chunk) => chunk.pitch = if pitch > 0.0 { pitch } else { 1.0 },
        None => {
            let english = "`{key}` has no `{sound}` before it; it is left out";
            let message = Message::new("vehicle.pitch-alone", english)
                .with("key", key)
                .with("sound", format_args!("sound{threshold}:"));
            reader.tell(Severity::Warning, message);
        }
    }
}

fn inside(reader: &mut Reader, sound: &mut SoundDef, is_inside: bool) {
    if reader
        .token_with(&Breaks::COMMAS, Case::Lower)
        .is_none_or(|token| token.text != "{")
    {
        reader.report(Severity::Error, "expected `{` after `inside:`; it is left out");
        return;
    }
    if is_inside {
        // what is in it isn't read, or a file could nest them without an end
        skip_block(reader);
        reader.report(Severity::Error, "`inside:` within another one is left out");
        return;
    }
    let mut inner = SoundDef {
        chunk_range: sound.chunk_range,
        ..SoundDef::default()
    };
    block(reader, &mut inner, true);
    let fault = if sound.inside.is_some() {
        "there is more than one `inside:`; the first one counts"
    } else if inner.is_empty() {
        "`inside:` has no sound; it is left out"
    } else {
        sound.inside = Some(Box::new(inner));
        return;
    };
    reader.report(Severity::Error, fault);
}

/// Everything up to the brace which closes the block.
fn skip_block(reader: &mut Reader) {
    let mut open = 1_usize;
    while let Some(token) = reader.token_with(&Breaks::VECTORS, Case::Lower) {
        match token.text {
            "{" => open += 1,
            "}" => open -= 1,
            _ => {}
        }
        if open == 0 {
            return;
        }
    }
}

/// The shares of the power of a sound the walls let through, as factors of its amplitude.
pub(crate) fn soundproofing(reader: &mut Reader) -> [f32; 6] {
    [(); 6].map(|()| {
        let share = reader
            .read_with(&Breaks::VECTORS, "a share of the soundproofing")
            .unwrap_or_default();
        amplitude_of(share).unwrap_or(-1.0)
    })
}

/// The factor of the amplitude for a share of the power; nothing for -1, which leaves what there is.
#[allow(clippy::float_cmp)] // it is written as -1
pub(crate) fn amplitude_of(share: f32) -> Option<f32> {
    (share != -1.0).then(|| share.clamp(0.0, 1.0).sqrt())
}

fn share(reader: &mut Reader, what: &str) -> f32 {
    reader
        .read_with::<f32>(&Breaks::COMMAS, what)
        .unwrap_or_default()
        .clamp(0.0, 1.0)
}

fn number(reader: &mut Reader, key: &str, target: &mut f32) {
    *target = reader
        .read_with(&Breaks::COMMAS, key.trim_end_matches(':'))
        .unwrap_or_default();
}

/// The number in a key such as `sound12:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyNumber {
    /// The key has no digits and no minus.
    None,
    /// It has, but they make no number, as in `sound-:`.
    Bad,
    Number(i32),
}

/// The digits and minuses from the first of them on, read up to where they stop being a number.
pub(crate) fn numbered_key(key: &str) -> KeyNumber {
    let is_part = |letter: char| letter.is_ascii_digit() || letter == '-';
    let Some(start) = key.find(is_part) else {
        return KeyNumber::None;
    };
    let rest = key.get(start..).unwrap_or_default();
    let run = rest
        .get(..rest.find(|letter| !is_part(letter)).unwrap_or(rest.len()))
        .unwrap_or_default();
    match leading_i64(run).and_then(|(number, _)| i32::try_from(number).ok()) {
        Some(number) => KeyNumber::Number(number),
        None => KeyNumber::Bad,
    }
}

/// The number a text begins with, 0 with a fault if it begins with none.
pub(crate) fn number_of(text: &str, what: &str, reader: &Reader) -> f64 {
    leading_f64(text).map_or_else(
        || {
            let message = Message::new(
                "vehicle.no-number",
                "expected {what}, found `{found}`; taken as 0",
            )
            .with("what", what)
            .with("found", text);
            reader.tell(Severity::Warning, message);
            0.0
        },
        |(number, _)| number,
    )
}

#[cfg(test)]
#[path = "sound_tests.rs"]
mod tests;
