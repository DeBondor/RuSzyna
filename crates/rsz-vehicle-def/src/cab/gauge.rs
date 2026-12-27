// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Gauge.cpp, vehicle/Button.cpp, vehicle/gaugescale.h, vehicle/gaugeduplicates.h, vehicle/universaldrag.h
//! How a control, an indicator or a lamp of a cab is given: its submodel, how it moves with its value, how it sounds.

use std::collections::BTreeMap;

use rsz_text::{Breaks, Case, Message, Reader, Severity};

use crate::macros::{Words, data, words};
use crate::mmd::walk::{number, value, value_cased};
use crate::sound::{self, Form, KeyNumber, Placement, SoundDef, numbered_key};

/// How far the sounds of a cab are heard [m].
pub(crate) const CONTROL_RANGE: f32 = 7.5;

/// More points or sounds than any control has.
const MAX_POINTS: usize = 1000;

words! {
    /// How the submodel moves with the value.
    pub enum Motion {
        /// It doesn't.
        None,
        /// It turns, a whole turn for 1.
        Rotate "rot" "rotvar",
        /// It moves [m].
        Move "mov" "movvar",
        /// It turns with the two submodels after it, each by the same angle.
        Wiper "wip",
        /// It shows the digits of the value.
        Digits "dgt",
        /// It turns where it is, square to the panel it is on, a whole turn for 1 and clockwise for less than 0. No file has a word for it: it
        /// is for knobs of a model which its definition doesn't know, whose submodels have no axis to be turned about.
        Knob,
    }

    /// How a control works.
    pub enum ControlType {
        /// It stays where it is put.
        Toggle "toggle",
        /// It springs back.
        Push "push" "impulse" "return",
        /// It springs back, and works only after it was held for a while.
        PushDelayed "delayed",
        /// It springs back to its middle from two sides.
        PushToggle "pushtoggle",
    }

    /// Which way the mouse is moved to open a control which can be left anywhere between its ends.
    pub enum Drag {
        /// It isn't dragged.
        None "none" "no" "false" "0",
        /// Up.
        Up "up" "yes" "true" "1",
        /// Down.
        Down "down",
        /// To the left.
        Left "left",
        /// To the right.
        Right "right",
    }
}

data! {
    /// A control or an indicator. It shows `value * scale + offset`: in turns when it turns, in metres when it moves.
    pub struct Gauge {
        /// The submodel, or one with `_off` after the name; one with `_on` shows the switched state, if there is such.
        pub submodel: String,
        /// How it moves.
        pub motion: Motion,
        /// The scale, at the value 0 when there is an end of the scale.
        pub scale: f32 = 1.0,
        /// What it shows for 0.
        pub offset: f32,
        /// How slowly it goes to its value.
        pub friction: f32,
        /// The highest value and the scale there, for a scale which changes in between.
        pub end: Option<(f32, f32)>,
        /// What it shows for some values, sorted by them, in place of the scale and the offset. In between it is interpolated.
        /// Two points of the same value make a step.
        pub scale_table: Vec<(f32, f32)>,
        /// How it works; nothing if the file doesn't say it, for then the controls each have their own way.
        pub control_type: Option<ControlType>,
        /// How the mouse drags it.
        pub drag: Drag,
        /// It is another submodel of the control defined before it, and doesn't take its place. Its sounds don't count.
        pub is_duplicate: bool,
        /// The sound of a rise.
        pub sound_increase: Option<SoundDef>,
        /// The sound of a fall.
        pub sound_decrease: Option<SoundDef>,
        /// The sound of switching on.
        pub sound_on: Option<SoundDef>,
        /// The sound of switching off.
        pub sound_off: Option<SoundDef>,
        /// The sounds of reaching values, before those of a rise and a fall.
        pub sound_values: BTreeMap<i32, SoundDef>,
    }

    /// A lamp: a submodel for each state, one with `_on` after the name and one with `_off`.
    pub struct Button {
        /// What the names of the submodels begin with.
        pub submodel: String,
        /// The sound of switching on.
        pub sound_on: Option<SoundDef>,
        /// The sound of switching off.
        pub sound_off: Option<SoundDef>,
    }
}

/// The separators of the keys of a block.
const KEYS: Breaks = Breaks::COMMAS;

fn block_key(reader: &mut Reader) -> Option<String> {
    let key = reader
        .token_with(&KEYS, Case::Lower)
        .map(|token| token.text.to_owned());
    if key.is_none() {
        reader.report(
            Severity::Error,
            "expected `}` at the end of the control, but the text ends here",
        );
    }
    key.filter(|key| key != "}")
}

fn block_value(reader: &mut Reader) -> String {
    reader
        .token_with(&KEYS, Case::Lower)
        .map(|token| token.text.to_owned())
        .unwrap_or_default()
}

fn control_sound(reader: &mut Reader) -> SoundDef {
    let device = SoundDef {
        placement: Some(Placement::Internal),
        range: Some(CONTROL_RANGE),
        ..SoundDef::default()
    };
    sound::read(reader, Form::default(), device)
}

impl Gauge {
    /// Reads a definition: a line or a block. What the scale gives is for `multiplier` units of the value.
    pub(super) fn read(reader: &mut Reader, multiplier: f32) -> Self {
        let mut gauge = Self::default();
        let name = value(reader, "the submodel of the control");
        if name == "{" {
            gauge.submodel = value_cased(reader, "the submodel of the control");
            gauge.motion(reader, multiplier);
            gauge.block(reader, multiplier);
        } else {
            gauge.submodel = name;
            gauge.motion(reader, multiplier);
        }
        gauge
    }

    fn motion(&mut self, reader: &mut Reader, multiplier: f32) {
        let name = value(reader, "how the control moves");
        self.motion = Motion::from_word(&name).unwrap_or_else(|| {
            let fault = format!("expected how the control moves, rot, rotvar, mov, movvar, wip or dgt, found `{name}`; it stays still");
            reader.report(Severity::Warning, fault);
            Motion::None
        });
        self.scale = number::<f32>(reader, "the scale of the control") * multiplier;
        self.offset = number(reader, "the offset of the control");
        self.friction = number(reader, "the friction of the control");
        if name == "rotvar" || name == "movvar" {
            let end = number(reader, "the highest value of the control");
            self.end = Some((
                end,
                number::<f32>(reader, "the scale at the highest value") * multiplier,
            ));
        }
    }

    fn block(&mut self, reader: &mut Reader, multiplier: f32) {
        let mut soundproofing = None;
        while let Some(key) = block_key(reader) {
            match key.as_str() {
                "duplicate:" => {
                    self.is_duplicate = matches!(block_value(reader).as_str(), "yes" | "true" | "1")
                }
                "type:" => {
                    let name = block_value(reader);
                    self.control_type = Some(ControlType::from_word(&name).unwrap_or_else(|| {
                        reader.report(
                            Severity::Warning,
                            format!("type: {name}: unknown, so the control stays where it is put"),
                        );
                        ControlType::Toggle
                    }));
                }
                "soundproofing:" => {
                    // unlike that of a sound, these are the factors of the amplitude and not of the power
                    let share = "a share of the soundproofing";
                    let factors =
                        [(); 6].map(|()| reader.read_with(&Breaks::VECTORS, share).unwrap_or_default());
                    soundproofing = Some(factors);
                }
                "drag:" => {
                    let name = block_value(reader);
                    self.drag = Drag::from_word(&name).unwrap_or_else(|| {
                        let fault = format!("drag: {name}: expected up, down, left, right, yes or no");
                        reader.report(Severity::Error, fault);
                        Drag::None
                    });
                }
                "scaletable:" => {
                    let (table, is_block_open) = scale_table(reader);
                    if table.len() >= 2 {
                        self.scale_table = table
                            .into_iter()
                            .map(|(value, shown)| (value / multiplier, shown))
                            .collect();
                        self.scale_table.sort_by(|one, other| one.0.total_cmp(&other.0));
                    }
                    if !is_block_open {
                        break;
                    }
                }
                "soundinc:" => self.sound_increase = Some(control_sound(reader)),
                "sounddec:" => self.sound_decrease = Some(control_sound(reader)),
                "soundon:" => self.sound_on = Some(control_sound(reader)),
                "soundoff:" => self.sound_off = Some(control_sound(reader)),
                _ => self.value_sound(reader, &key),
            }
        }
        let Some(soundproofing) = soundproofing else {
            return;
        };
        let Self {
            sound_increase,
            sound_decrease,
            sound_on,
            sound_off,
            sound_values,
            ..
        } = self;
        let switched = [sound_increase, sound_decrease, sound_on, sound_off]
            .into_iter()
            .flatten();
        for sound in switched.chain(sound_values.values_mut()) {
            sound.soundproofing.get_or_insert(soundproofing);
        }
    }

    /// `soundN:`, whose first definition counts.
    fn value_sound(&mut self, reader: &mut Reader, key: &str) {
        match numbered_key(key) {
            KeyNumber::Number(number) if key.starts_with("sound") => {
                let sound = control_sound(reader);
                if self.sound_values.len() < MAX_POINTS {
                    self.sound_values.entry(number).or_insert(sound);
                }
            }
            KeyNumber::Bad if key.starts_with("sound") => {
                control_sound(reader);
                reader.report(
                    Severity::Error,
                    format!("`{key}` has no number to read; it is left out"),
                );
            }
            // what follows is taken for keys too
            _ if key.ends_with(':') => {
                let message = Message::new("vehicle.control-unknown-key", "`{key}` is unknown in a control")
                    .with("key", key);
                reader.tell(Severity::Warning, message);
            }
            _ => {}
        }
    }

    /// What it shows for the value, in turns or metres: by the table if it has one, else by the scale.
    pub fn shown(&self, value: f32) -> f32 {
        if let Some(shown) = interpolate(&self.scale_table, value) {
            return shown;
        }
        let scale = match self.end {
            Some((end, end_scale)) => {
                let share = if end == 0.0 {
                    f32::from(value > 0.0)
                } else {
                    (value / end).clamp(0.0, 1.0)
                };
                self.scale + (end_scale - self.scale) * share
            }
            None => self.scale,
        };
        value * scale + self.offset
    }
}

/// What a scale table shows for the value; past its ends, what it shows at them.
fn interpolate(points: &[(f32, f32)], value: f32) -> Option<f32> {
    let (first, last) = (points.first()?, points.last()?);
    let above = points.partition_point(|point| point.0 <= value);
    let (Some(from), Some(to)) = (
        above.checked_sub(1).and_then(|index| points.get(index)),
        points.get(above),
    ) else {
        return Some(if above == 0 { first.1 } else { last.1 });
    };
    let share = (value - from.0) / (to.0 - from.0);
    Some(from.1 + share * (to.1 - from.1))
}

/// The pairs of `[ value shown, value shown, ... ]`, whose brackets may touch the numbers. Tells also whether the block goes on:
/// a `}` in place of the `]` ends it.
fn scale_table(reader: &mut Reader) -> (Vec<(f32, f32)>, bool) {
    let mut numbers: Vec<f32> = Vec::new();
    let mut is_malformed = false;
    let mut is_block_open = true;
    loop {
        let token = block_value(reader);
        if token.is_empty() || token == "}" {
            is_malformed = true;
            is_block_open = token != "}";
            break;
        }
        let text: String = token
            .chars()
            .filter(|letter| !matches!(letter, '[' | ']'))
            .collect();
        match text
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite() && !text.starts_with('+'))
        {
            Some(number) if numbers.len() < 2 * MAX_POINTS => numbers.push(number),
            None if text.is_empty() => {}
            _ => is_malformed = true,
        }
        if token.ends_with(']') {
            break;
        }
    }
    let table: Vec<_> = numbers
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[value, shown]| (*value, *shown))
        .collect();
    if is_malformed || !numbers.len().is_multiple_of(2) || table.len() < 2 {
        let fault =
            "malformed scaletable, it needs [ value shown, value shown, ... ] with at least two pairs";
        reader.report(Severity::Error, fault);
    }
    (table, is_block_open)
}

impl Button {
    /// Reads a definition: a name or a block.
    pub(super) fn read(reader: &mut Reader) -> Self {
        let mut button = Self::default();
        let name = value(reader, "the submodel of the lamp");
        if name != "{" {
            button.submodel = name;
            return button;
        }
        button.submodel = value_cased(reader, "the submodel of the lamp");
        while let Some(key) = block_key(reader) {
            match key.as_str() {
                "soundinc:" => button.sound_on = Some(control_sound(reader)),
                "sounddec:" => button.sound_off = Some(control_sound(reader)),
                _ if key.ends_with(':') => {
                    reader.report(Severity::Warning, format!("`{key}` is unknown in a lamp"))
                }
                _ => {}
            }
        }
        button
    }
}
