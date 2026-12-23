// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.cpp (deserialize*), utilities/utilities.cpp
//! The definition of a sound, as the vehicle and scenery files give it.

use crate::placement::{Placement, Proofing, amplitude_of};
use crate::tokens::{TextTokens, TokenSource, capture_block, leading_number, numbered_key};
use rsz_core::Rng;
use rsz_core::glam::DVec3;

/// Separators of the values of a sound.
const VALUE: &str = "\n\r\t ,;";
/// Separators of the keys, and of the values given as a list in brackets.
const LIST: &str = "\n\r\t  ,;[]";
/// Separators of the old one line form, as the parser has them by default.
const PLAIN: &str = "\n\r\t ;";
/// Deepest set within a set, and the most names and chunks one definition may hold.
const MAX_DEPTH: usize = 16;
const MAX_NAMES: usize = 4096;

/// A sound file by its name, or a set in brackets one of which is drawn when the sound is made.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// This very file.
    One(String),
    /// One of these, drawn by lot.
    Any(Vec<Choice>),
}

impl Choice {
    /// The name drawn; a set within a set counts as one entry.
    pub fn pick(&self, rng: &mut Rng) -> &str {
        match self {
            Choice::One(name) => name,
            Choice::Any(choices) if choices.is_empty() => "",
            Choice::Any(choices) => {
                let index = (rng.unit() * choices.len() as f64) as usize;
                choices[index.min(choices.len() - 1)].pick(rng)
            }
        }
    }

    /// Every file name which may be drawn, the `begin|main|end` ones split up.
    pub fn names(&self) -> Vec<&str> {
        match self {
            Choice::One(name) => name.split('|').filter(|n| !n.is_empty()).collect(),
            Choice::Any(choices) => choices.iter().flat_map(Choice::names).collect(),
        }
    }
}

/// `factor` and `offset` the simulation turns a quantity (a speed, a pressure) into a volume or a pitch with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Formula {
    /// What the quantity is multiplied by.
    pub factor: f32,
    /// What is added then.
    pub offset: f32,
}

impl Default for Formula {
    fn default() -> Self {
        Self {
            factor: 1.0,
            offset: 0.0,
        }
    }
}

impl Formula {
    /// `offset + factor * value`.
    pub fn at(self, value: f32) -> f32 {
        self.offset + self.factor * value
    }
}

/// One sample of a sound made of many, chosen by the running parameter of the sound (such as the engine speed).
#[derive(Clone, Debug, PartialEq)]
pub struct ChunkDef {
    /// The parameter the chunk is for.
    pub threshold: i32,
    /// The sample of the chunk.
    pub file: Choice,
    /// The pitch recorded; the pitch played slides between those of the neighbours.
    pub pitch: f32,
}

/// The old one line form: how many files it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LegacyKind {
    /// One file, the main sample.
    #[default]
    Single,
    /// Begin, main and end.
    Multipart,
}

/// The old one line form: which numbers follow the files, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct LegacyNumbers {
    /// The range, metres.
    pub range: bool,
    /// The factor and the offset of the volume.
    pub amplitude: bool,
    /// The factor and the offset of the pitch.
    pub frequency: bool,
}

/// How a definition is to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The files of the old form.
    pub kind: LegacyKind,
    /// The numbers of the old form.
    pub numbers: LegacyNumbers,
    /// The least end of the range of the last chunk: 100 for a parameter given in percent.
    pub chunk_range: i32,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            kind: LegacyKind::Single,
            numbers: LegacyNumbers::default(),
            chunk_range: 100,
        }
    }
}

/// A sound as defined. What is None was not given; the maker of the source has its own default for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundDef {
    /// `begin|main|end` in one, which the three below take precedence over.
    pub set: Option<Choice>,
    /// The opening sample.
    pub begin: Option<Choice>,
    /// The main sample, the one looped.
    pub main: Option<Choice>,
    /// The closing sample.
    pub end: Option<Choice>,
    /// Sorted by the threshold.
    pub chunks: Vec<ChunkDef>,
    /// Percent of the range of a chunk in which it crosses over to its neighbour.
    pub crossfade: i32,
    /// The least end of the range of the last chunk.
    pub chunk_range: i32,
    /// Where in the vehicle the sound comes from.
    pub placement: Option<Placement>,
    /// Metres; -1 is heard everywhere, less than -1 is heard within that range, at the listener.
    pub range: Option<f32>,
    /// Place in the vehicle (or in the world), metres.
    pub offset: Option<DVec3>,
    /// The soundproofing of this sound alone, as amplitude factors; -1 where the data leaves it undefined.
    pub soundproofing: Option<Proofing>,
    /// Width of the random spread of the pitch, 0-1.
    pub pitch_variation: Option<f32>,
    /// Where in the sample the sound starts, 0-1.
    pub start_offset: Option<f32>,
    /// From the quantity to the volume.
    pub amplitude: Formula,
    /// From the quantity to the pitch.
    pub frequency: Formula,
    /// Heard in place of this one by a listener shut in the vehicle carrying the sound.
    pub inside: Option<Box<SoundDef>>,
}

impl SoundDef {
    /// A sound of a single file.
    pub fn single(file: &str) -> Self {
        Self {
            main: Some(Choice::One(file.to_owned())),
            ..Self::empty(100)
        }
    }

    fn empty(chunk_range: i32) -> Self {
        Self {
            chunk_range,
            ..Self::default()
        }
    }

    /// Reads a definition from a text of its own; see [`SoundDef::read`].
    pub fn parse(name: &str, text: &str, reading: Reading, warnings: &mut Vec<String>) -> Self {
        Self::read(&mut TextTokens::new(name, text), reading, warnings)
    }

    /// Reads a definition: a block in braces, or the old form of file names and numbers in one line. What can't be
    /// used is left out with a warning, the rest is kept, as the game always did.
    pub fn read(input: &mut dyn TokenSource, reading: Reading, warnings: &mut Vec<String>) -> Self {
        Reader {
            input,
            warnings,
            names: 0,
        }
        .definition(reading, false)
    }

    /// Whether nothing is to be heard: bookends alone don't count.
    pub fn is_empty(&self) -> bool {
        self.main.is_none() && self.set.is_none() && self.chunks.is_empty()
    }

    /// Every file name the sound and its inside variant may use.
    pub fn files(&self) -> Vec<&str> {
        let own = [&self.set, &self.begin, &self.main, &self.end];
        let mut names: Vec<_> = own.into_iter().flatten().flat_map(Choice::names).collect();
        names.extend(self.chunks.iter().flat_map(|c| c.file.names()));
        if let Some(inside) = &self.inside {
            names.extend(inside.files());
        }
        names
    }
}

/// A name as [`SoundDef::read`] takes it, in quotes where it has to be.
fn written(name: &str) -> String {
    if name.chars().all(|c| c.is_alphanumeric() || "._/|-".contains(c)) && !name.contains("//") {
        return name.to_owned();
    }
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // the way to write no name at all
            Choice::One(name) if name.is_empty() => f.write_str("[ ]"),
            Choice::One(name) => f.write_str(&written(name)),
            Choice::Any(choices) => {
                f.write_str("[ ")?;
                for choice in choices {
                    write!(f, "{choice} ")?;
                }
                f.write_str("]")
            }
        }
    }
}

/// Writes the definition as the block [`SoundDef::read`] takes. [`SoundDef::chunk_range`] and
/// [`Placement::ExternalAmbient`] have no place in it: these come from whoever owns the sound.
impl std::fmt::Display for SoundDef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("{ ")?;
        for (key, choice) in [
            // first, since it takes the place of the others
            ("soundset", &self.set),
            ("soundbegin", &self.begin),
            ("soundmain", &self.main),
            ("soundend", &self.end),
        ] {
            if let Some(choice) = choice {
                write!(f, "{key}: {choice} ")?;
            }
        }
        for ChunkDef {
            threshold,
            file,
            pitch,
        } in &self.chunks
        {
            write!(f, "sound{threshold}: {file} pitch{threshold}: {pitch} ")?;
        }
        if self.crossfade != 0 {
            write!(f, "crossfade: {} ", self.crossfade)?;
        }
        let placement = self.placement.and_then(|placement| match placement {
            Placement::Internal => Some("internal"),
            Placement::Engine => Some("engine"),
            Placement::External => Some("external"),
            Placement::Custom => Some("custom"),
            Placement::General => Some("general"),
            Placement::ExternalAmbient => None,
        });
        if let Some(placement) = placement {
            write!(f, "placement: {placement} ")?;
        }
        if let Some(DVec3 { x, y, z }) = self.offset {
            write!(f, "offset: [ {x} {y} {z} ] ")?;
        }
        if let Some(factors) = &self.soundproofing {
            f.write_str("soundproofing: [ ")?;
            for factor in factors {
                // the text has shares of the power
                let power = if *factor < 0.0 { -1.0 } else { factor * factor };
                write!(f, "{power} ")?;
            }
            f.write_str("] ")?;
        }
        for (key, value) in [
            ("range", self.range),
            ("pitchvariation", self.pitch_variation),
            ("startoffset", self.start_offset),
        ] {
            if let Some(value) = value {
                write!(f, "{key}: {value} ")?;
            }
        }
        for (name, formula) in [("amplitude", self.amplitude), ("frequency", self.frequency)] {
            if formula != Formula::default() {
                let Formula { factor, offset } = formula;
                write!(f, "{name}factor: {factor} {name}offset: {offset} ")?;
            }
        }
        if let Some(inside) = &self.inside {
            write!(f, "inside: {inside} ")?;
        }
        f.write_str("}")
    }
}

struct Reader<'a> {
    input: &'a mut dyn TokenSource,
    warnings: &'a mut Vec<String>,
    names: usize,
}

impl Reader<'_> {
    fn warn(&mut self, text: &str) {
        if self.warnings.len() < MAX_NAMES {
            self.warnings.push(format!("{}: {text}", self.input.place()));
        }
    }

    fn definition(&mut self, reading: Reading, variant: bool) -> SoundDef {
        let mut def = SoundDef::empty(reading.chunk_range);
        let Some(first) = self.input.next_token(true, VALUE) else {
            self.warn("expected a sound, the text ends here");
            return def;
        };
        if first == "{" {
            while self.entry(&mut def, reading, variant) {}
            def.chunks.sort_by_key(|chunk| chunk.threshold);
        } else {
            self.legacy(&mut def, first, reading);
        }
        def
    }

    fn legacy(&mut self, def: &mut SoundDef, first: String, reading: Reading) {
        def.main = self.choice_from(first, 0);
        if reading.kind == LegacyKind::Multipart {
            def.begin = def.main.take();
            def.main = self.choice();
            def.end = self.choice();
        }
        if reading.numbers.range {
            def.range = self.number(PLAIN, "the range");
        }
        for (wanted, formula) in [
            (reading.numbers.amplitude, &mut def.amplitude),
            (reading.numbers.frequency, &mut def.frequency),
        ] {
            if wanted {
                let factor = self.number(PLAIN, "a factor");
                let offset = self.number(PLAIN, "an offset");
                // the pair counts only when whole
                if let (Some(factor), Some(offset)) = (factor, offset) {
                    *formula = Formula { factor, offset };
                }
            }
        }
    }

    /// A key and its value. False at the end of the block.
    fn entry(&mut self, def: &mut SoundDef, reading: Reading, variant: bool) -> bool {
        let Some(key) = self.input.next_token(true, LIST) else {
            self.warn("expected \"}\" at the end of a sound, the text ends here");
            return false;
        };
        match key.as_str() {
            "}" => return false,
            "soundmain:" => def.main = self.choice(),
            "soundbegin:" => def.begin = self.choice(),
            "soundend:" => def.end = self.choice(),
            "soundset:" => {
                def.set = self.choice();
                (def.begin, def.main, def.end) = (None, None, None);
            }
            "soundproofing:" => def.soundproofing = self.soundproofing(),
            "inside:" => self.inside(def, reading, variant),
            "pitchvariation:" => def.pitch_variation = self.share("the pitch variation"),
            "startoffset:" => def.start_offset = self.share("the start offset"),
            "crossfade:" => {
                if let Some(value) = self.number(VALUE, "the crossfade") {
                    def.crossfade = (value as i32).clamp(0, 100);
                }
            }
            "placement:" => self.placement(def),
            "offset:" => {
                let values: [Option<f32>; 3] =
                    std::array::from_fn(|_| self.number(LIST, "a coordinate of the offset"));
                let [x, y, z] = values.map(|v| f64::from(v.unwrap_or(0.0)));
                def.offset = Some(DVec3::new(x, y, z));
            }
            "frequencyfactor:" => self.set(&mut def.frequency.factor),
            "frequencyoffset:" => self.set(&mut def.frequency.offset),
            "amplitudefactor:" => self.set(&mut def.amplitude.factor),
            "amplitudeoffset:" => self.set(&mut def.amplitude.offset),
            "range:" => def.range = self.number(VALUE, "the range").or(def.range),
            _ if key.starts_with("sound") => self.chunk(def, &key),
            _ if key.starts_with("pitch") => self.chunk_pitch(def, &key),
            // unknown keys were always passed over in silence, and the content is full of them
            _ => {}
        }
        true
    }

    fn set(&mut self, value: &mut f32) {
        if let Some(number) = self.number(VALUE, "a value") {
            *value = number;
        }
    }

    fn share(&mut self, what: &str) -> Option<f32> {
        Some(self.number(VALUE, what).unwrap_or(0.0).clamp(0.0, 1.0))
    }

    fn number(&mut self, breaks: &str, what: &str) -> Option<f32> {
        let token = self.input.next_token(false, breaks);
        let number = token.as_deref().and_then(leading_number);
        if number.is_none() {
            let found = token.map_or_else(|| "the end of the text".into(), |t| format!("\"{t}\""));
            self.warn(&format!("expected a number for {what}, found {found}"));
        }
        number
    }

    fn soundproofing(&mut self) -> Option<Proofing> {
        let mut values = [0.0; 6];
        for value in &mut values {
            let power = self.number(LIST, "the soundproofing").unwrap_or(0.0);
            *value = if power == -1.0 { -1.0 } else { amplitude_of(power) };
        }
        Some(values)
    }

    fn placement(&mut self, def: &mut SoundDef) {
        let value = self.input.next_token(true, VALUE).unwrap_or_default();
        def.placement = match value.as_str() {
            "internal" => Some(Placement::Internal),
            "engine" => Some(Placement::Engine),
            "external" => Some(Placement::External),
            "custom" => Some(Placement::Custom),
            "general" => Some(Placement::General),
            _ => {
                self.warn(&format!(
                    "expected internal, engine, external, custom or general as the placement, found \"{value}\""
                ));
                return;
            }
        };
    }

    fn threshold(&mut self, key: &str) -> Option<i32> {
        let number = numbered_key(key).flatten();
        if number.is_none() {
            self.warn(&format!(
                "the key \"{key}\" has no number to read, the entry is left out"
            ));
        }
        number
    }

    fn chunk(&mut self, def: &mut SoundDef, key: &str) {
        if numbered_key(key).is_none() {
            return;
        }
        let threshold = self.threshold(key);
        let file = self.choice();
        if let (Some(threshold), true) = (threshold, def.chunks.len() < MAX_NAMES) {
            // a chunk without a file keeps its place in the table, silent
            def.chunks.push(ChunkDef {
                threshold,
                file: file.unwrap_or(Choice::One(String::new())),
                pitch: 1.0,
            });
        }
    }

    fn chunk_pitch(&mut self, def: &mut SoundDef, key: &str) {
        if numbered_key(key).is_none() {
            return;
        }
        let threshold = self.threshold(key);
        let pitch = self.number(VALUE, "the pitch").unwrap_or(0.0);
        // only the chunks given before their pitch take it, as the content was tuned with
        let chunk = def
            .chunks
            .iter_mut()
            .find(|chunk| Some(chunk.threshold) == threshold);
        if let Some(chunk) = chunk {
            chunk.pitch = if pitch > 0.0 { pitch } else { 1.0 };
        }
    }

    fn inside(&mut self, def: &mut SoundDef, reading: Reading, variant: bool) {
        let Some(block) = capture_block(self.input) else {
            self.warn("the inside variant isn't a { } block, ignored");
            return;
        };
        if variant {
            self.warn("an inside variant inside of an inside variant, ignored");
            return;
        }
        if def.inside.is_some() {
            self.warn("more than one inside variant, the first one kept");
            return;
        }
        let place = self.input.place();
        let inside = Reader {
            input: &mut TextTokens::new(&place, &block),
            warnings: self.warnings,
            names: self.names,
        }
        .definition(
            Reading {
                chunk_range: reading.chunk_range,
                ..Reading::default()
            },
            true,
        );
        if inside.is_empty() {
            self.warn("an inside variant without a sound, ignored");
            return;
        }
        def.inside = Some(Box::new(inside));
    }

    fn choice(&mut self) -> Option<Choice> {
        let token = self.input.next_token(true, VALUE)?;
        self.choice_from(token, 0)
    }

    fn choice_from(&mut self, token: String, depth: usize) -> Option<Choice> {
        if token != "[" {
            return Some(Choice::One(token.replace('\\', "/")));
        }
        let mut choices = Vec::new();
        loop {
            let Some(token) = self.input.next_token(true, VALUE) else {
                self.warn("expected \"]\" at the end of a set, the text ends here");
                break;
            };
            if token == "]" {
                break;
            }
            self.names += 1;
            if depth >= MAX_DEPTH || self.names > MAX_NAMES {
                if self.names <= MAX_NAMES + 1 {
                    self.warn("too many or too deeply nested names in a set, the rest is left out");
                }
                continue;
            }
            choices.extend(self.choice_from(token, depth + 1));
        }
        (!choices.is_empty()).then_some(Choice::Any(choices))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rsz_core::Rng;

    fn read(text: &str) -> (SoundDef, Vec<String>) {
        let mut warnings = Vec::new();
        let def = SoundDef::parse("test.mmd", text, Reading::default(), &mut warnings);
        (def, warnings)
    }

    fn one(name: &str) -> Option<Choice> {
        Some(Choice::One(name.into()))
    }

    #[test]
    fn a_block_with_everything() {
        let (def, warnings) = read(
            "{ soundbegin: On.wav soundmain: [ a\\x.wav, b.ogg ] soundend: off.wav placement: engine range: 120 \
             offset: [ 1.0, 2.5, -3 ] soundproofing: [ 0.25 1 0 -1 4 0.01 ] pitchvariation: 0.1 startoffset: 2 \
             amplitudefactor: 0.5 amplitudeoffset: 0.1 frequencyfactor: 2 frequencyoffset: 0.3 unknown: 3 }",
        );
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(
            (def.begin.clone(), def.end.clone()),
            (one("on.wav"), one("off.wav"))
        );
        assert_eq!(def.main.as_ref().unwrap().names(), ["a/x.wav", "b.ogg"]);
        assert_eq!(def.placement, Some(Placement::Engine));
        assert_eq!(def.range, Some(120.0));
        assert_eq!(def.offset, Some(DVec3::new(1.0, 2.5, -3.0)));
        assert_eq!(def.soundproofing, Some([0.5, 1.0, 0.0, -1.0, 1.0, 0.1]));
        assert_eq!((def.pitch_variation, def.start_offset), (Some(0.1), Some(1.0)));
        assert_eq!(def.amplitude.at(2.0), 1.1);
        assert_eq!(def.frequency.at(1.0), 2.3);
    }

    #[test]
    fn chunks_are_sorted_and_take_the_pitch_given_after_them() {
        let (def, warnings) = read(
            "{ sound100: c.wav pitch0: 3 sound0: a.wav sound50: b.wav pitch50: 1.5 pitch100: -2 crossfade: 250 sound-: x.wav }",
        );
        let chunks: Vec<_> = def.chunks.iter().map(|c| (c.threshold, c.pitch)).collect();
        assert_eq!(chunks, [(0, 1.0), (50, 1.5), (100, 1.0)]);
        assert_eq!(def.crossfade, 100);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("test.mmd (line 1)") && warnings[0].contains("sound-:"));
    }

    #[test]
    fn a_soundset_is_split_and_later_keys_win() {
        let (def, _) = read("{ soundset: [ a|b|c d|e|f ] soundend: g.wav }");
        assert_eq!(def.files(), ["a", "b", "c", "d", "e", "f", "g.wav"]);
        let (def, _) = read("{ soundmain: x.wav soundset: a|b|c }");
        assert_eq!((def.main, def.set), (None, one("a|b|c")));
    }

    #[test]
    fn the_old_form() {
        let reading = Reading {
            kind: LegacyKind::Multipart,
            numbers: LegacyNumbers {
                range: true,
                amplitude: true,
                frequency: false,
            },
            ..Reading::default()
        };
        let mut tokens = TextTokens::new("t", "a.wav b.wav c.wav 200 0.5 0.1 next");
        let mut warnings = Vec::new();
        let def = SoundDef::read(&mut tokens, reading, &mut warnings);
        assert_eq!(
            (def.begin, def.main, def.end),
            (one("a.wav"), one("b.wav"), one("c.wav"))
        );
        assert_eq!(def.range, Some(200.0));
        assert_eq!(
            def.amplitude,
            Formula {
                factor: 0.5,
                offset: 0.1
            }
        );
        assert_eq!(tokens.next_token(true, " ").as_deref(), Some("next"));
        let (def, _) = read("[ a.wav b.wav ]");
        assert_eq!(def.files(), ["a.wav", "b.wav"]);
    }

    #[test]
    fn inside_variants() {
        let (def, w) = read("{ soundmain: out.wav inside: { soundmain: cab.wav range: 9 } range: 50 }");
        assert!(w.is_empty());
        assert_eq!(def.range, Some(50.0));
        let inside = def.inside.unwrap();
        assert_eq!((inside.main, inside.range), (one("cab.wav"), Some(9.0)));
        for (text, expected) in [
            ("{ soundmain: a inside: b }", "isn't a { } block"),
            ("{ soundmain: a inside: { range: 5 } }", "without a sound"),
            (
                "{ inside: { soundmain: a inside: { soundmain: b } } }",
                "inside of an inside",
            ),
            (
                "{ inside: { soundmain: a } inside: { soundmain: b } }",
                "more than one",
            ),
        ] {
            let (_, w) = read(text);
            assert!(w.iter().any(|w| w.contains(expected)), "{text}: {w:?}");
        }
    }

    #[test]
    fn sets_are_drawn_from_evenly_and_nested_ones_as_one() {
        let (def, _) = read("[ a [ b c ] ]");
        let choice = def.main.unwrap();
        let mut rng = Rng::named(1, "sets");
        let a = (0..4000).filter(|_| choice.pick(&mut rng) == "a").count();
        assert!((1850..2150).contains(&a), "{a}");
    }

    #[test]
    fn a_definition_is_written_and_read_again() {
        for text in [
            "{ soundbegin: on.wav soundmain: [ a/x.wav [ b.ogg \"with a space.ogg\" ] ] soundend: off.wav placement: engine \
             range: 120 offset: [ 1.5, 2.5, -3 ] soundproofing: [ 0.25 1 0 -1 4 0 ] pitchvariation: 0.1 startoffset: 1 \
             amplitudefactor: 0.5 amplitudeoffset: 0.1 frequencyfactor: 2 inside: { soundmain: cab.wav range: 9 } }",
            "{ soundset: [ a|b|c d|e|f ] soundend: g.wav range: -1 }",
            "{ sound-5: a.wav pitch-5: 0.7 sound50: [ ] sound100: \"x // y{\" crossfade: 25 }",
            "{ }",
        ] {
            let (def, warnings) = read(text);
            assert!(warnings.is_empty(), "{warnings:?}");
            let written = def.to_string();
            assert_eq!(read(&written), (def, vec![]), "{written}");
        }
    }

    #[test]
    fn a_deep_or_cut_off_text_is_no_trouble() {
        let (_, w) = read(&"[ ".repeat(100_000));
        assert!(!w.is_empty() && w.len() < 10_000);
        let (_, w) = read("{ soundmain:");
        assert!(!w.is_empty());
        let (def, w) = read("");
        assert!(def.is_empty() && w.len() == 1);
    }

    proptest! {
        #[test]
        fn garbage_never_panics(text in r#"([a-z0-9:.|\-]{0,8}|sound[0-9-]{0,12}:|pitch[0-9-]{0,4}:|inside:|soundset:|crossfade:|offset:|[{}\[\]"\\/*,; \n])*"#) {
            let _ = read(&text);
            let _ = read(&format!("{{ {text}"));
        }

        #[test]
        fn any_text_never_panics(text in ".*") {
            let _ = read(&text);
        }
    }
}
