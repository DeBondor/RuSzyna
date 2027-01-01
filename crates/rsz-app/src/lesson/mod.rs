// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivinglesson.h, application/drivinglesson.cpp
//! A lesson of driving in the cab: one thing to do at a time, its control marked, the next one once it is done.
//!
//! It is a file beside the scenery, `name.lesson.json` for `name.scn`; without it nothing of this is there. What is here knows
//! neither the simulation nor the screen: `world::running::lesson` asks the train, and the panel of the steps shows it.

pub mod glide;

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_launcher_core::text::Message;
use serde_json::{Map, Value};

/// What tells that a step is done.
#[derive(Clone, Debug, PartialEq)]
pub enum Condition {
    /// A step of the driver, by the name it has in the original, with its number.
    Hint(String, f32),
    /// A measured value within a range, both ends of it in.
    Measure {
        /// Its name.
        name: String,
        /// The least.
        least: Option<f32>,
        /// The most.
        most: Option<f32>,
    },
}

/// The words in some languages, by their codes.
pub type Texts = BTreeMap<String, String>;

/// One thing to do.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// What to do.
    pub texts: Texts,
    /// The command whose key is shown. May be empty.
    pub command: String,
    /// The control it is about, by its key in the file of the vehicle (`battery_sw:`). May be empty.
    pub control: String,
    /// The submodels to be marked instead of that of the control, as the handle of a valve.
    pub parts: Vec<String>,
    /// A flap over it, marked until it is open.
    pub cover: String,
    /// From where the control is seen: the way of the eye to the right, up and ahead, metres.
    pub view: Option<DVec3>,
    /// When it is done.
    pub done: Condition,
    /// Once done it stays so, whatever becomes of its condition.
    pub once: bool,
}

/// A lesson.
#[derive(Clone, Debug, PartialEq)]
pub struct Lesson {
    /// What to do, in its order.
    pub steps: Vec<Step>,
    /// What is told at its end. A command in braces stands for its key.
    pub ending: Texts,
}

/// The file of the lesson of a scenery.
pub fn file_name(scenery: &str) -> String {
    let folder = scenery.rfind(['/', '\\']).map_or(0, |at| at + 1);
    let name = match scenery[folder..].rfind('.') {
        Some(dot) => &scenery[..folder + dot],
        None => scenery,
    };
    format!("{name}.lesson.json")
}

/// The text without comments, which JSON has none of. What stands in quotes stays.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['"', '/']) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let length = if from.starts_with("//") {
            from.find('\n').unwrap_or(from.len())
        } else if from.starts_with("/*") {
            out.push(' ');
            from.find("*/").map_or(from.len(), |end| end + 2)
        } else {
            let mut length = 1;
            if let Some(quoted) = from.strip_prefix('"') {
                let mut escaped = false;
                let end = quoted.find(|letter| {
                    let ends = letter == '"' && !escaped;
                    escaped = letter == '\\' && !escaped;
                    ends
                });
                length = end.map_or(from.len(), |end| end + 2);
            }
            out.push_str(&from[..length]);
            length
        };
        rest = &from[length..];
    }
    out + rest
}

fn texts(value: &Value) -> Result<Texts, String> {
    let Value::Object(all) = value else {
        return Err("a text needs its languages".to_owned());
    };
    let text = |(language, text): (&String, &Value)| match text {
        Value::String(text) => Ok((language.clone(), text.clone())),
        other => Err(format!("{other} is no text")),
    };
    all.iter().map(text).collect()
}

/// A value of a step, or what it is without one.
fn optional<T: serde::de::DeserializeOwned + Default>(
    of: &Map<String, Value>,
    key: &str,
) -> Result<T, String> {
    of.get(key).map_or_else(
        || Ok(T::default()),
        |value| T::deserialize(value).map_err(|error| format!("\"{key}\": {error}")),
    )
}

fn step(entry: &Value) -> Result<Step, String> {
    let known = entry
        .as_object()
        .and_then(|entry| Some((entry, entry.get("text")?)));
    let Some((entry, text)) = known.filter(|(_, text)| text.as_object().is_some_and(|all| !all.is_empty()))
    else {
        return Err("no text".to_owned());
    };
    let view: Option<Vec<f64>> = optional(entry, "view")?;
    let view = match view.as_deref() {
        None => None,
        Some([right, up, ahead]) => Some(DVec3::new(*right, *up, *ahead)),
        Some(_) => return Err("\"view\" needs three numbers".to_owned()),
    };
    let done: Map<String, Value> = optional(entry, "done")?;
    let (hint, name): (String, String) = (optional(&done, "hint")?, optional(&done, "measure")?);
    let (least, most): (Option<f32>, Option<f32>) = (optional(&done, "min")?, optional(&done, "max")?);
    let done = match (hint.is_empty(), name.is_empty()) {
        (false, true) => Condition::Hint(hint, optional(&done, "parameter")?),
        (true, false) if least.is_none() && most.is_none() => {
            return Err("\"measure\" needs \"min\" or \"max\"".to_owned());
        }
        (true, false) => Condition::Measure { name, least, most },
        _ => return Err("\"done\" needs either \"hint\" or \"measure\"".to_owned()),
    };
    Ok(Step {
        texts: texts(text)?,
        command: optional(entry, "command")?,
        control: optional(entry, "control")?,
        parts: optional(entry, "parts")?,
        cover: optional(entry, "cover")?,
        view,
        done,
        once: optional(entry, "once")?,
    })
}

/// Reads a lesson. The fault tells its author what is wrong, the step by its number from 1.
pub fn parse(text: &str) -> Result<Lesson, String> {
    // a mark of the encoding, which some editors leave at the start, is no part of it
    let text = without_comments(text.trim_start_matches('\u{feff}'));
    let file: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let steps = file.get("steps").and_then(Value::as_array);
    let Some(steps) = steps.filter(|steps| !steps.is_empty()) else {
        return Err("no steps".to_owned());
    };
    let numbered = steps.iter().enumerate();
    let steps = numbered.map(|(at, entry)| step(entry).map_err(|why| format!("step {}: {why}", at + 1)));
    Ok(Lesson {
        steps: steps.collect::<Result<_, _>>()?,
        ending: file.get("end").map_or_else(|| Ok(Texts::new()), texts)?,
    })
}

/// The words in both languages of the game: English ones where a language has none, and any where there are no English ones.
pub fn message(texts: &Texts) -> Message {
    let of = |language: &str| {
        let found = texts.get(language).or_else(|| texts.get("en"));
        found
            .or_else(|| texts.values().next())
            .cloned()
            .unwrap_or_default()
    };
    Message {
        key: String::new(),
        pl: of("pl"),
        en: of("en"),
    }
}

/// The text with the names in braces replaced by what `key` tells for them.
pub fn with_keys(text: &str, mut key: impl FnMut(&str) -> String) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(open) = rest.find('{') {
        let Some(length) = rest[open..].find('}') else {
            break;
        };
        out.push_str(&rest[..open]);
        out.push_str(&key(&rest[open + 1..open + length]));
        rest = &rest[open + length + 1..];
    }
    out + rest
}

/// Goes through the steps: past those which are done already, and back to one which came undone.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    once: Vec<bool>,
    /// Those of a single time which were done.
    kept: Vec<bool>,
    current: usize,
    settles: f64,
    tick: f64,
    is_started: bool,
}

impl Progress {
    /// A step has to be done for so long, or undone, before the lesson goes on, seconds: what only flickers doesn't move it.
    pub const SETTLES: f64 = 0.3;
    /// The same for going back.
    pub const UNDONE: f64 = 0.8;
    /// What is done has its tick for so long, seconds.
    pub const TICKS: f64 = 0.9;

    /// `once` is for each step whether it is done for good.
    pub fn new(once: Vec<bool>) -> Self {
        Self {
            kept: vec![false; once.len()],
            once,
            ..Self::default()
        }
    }

    /// The step to show; the number of steps after the last one.
    pub fn current(&self) -> usize {
        self.current
    }

    /// The step shown is done, just before the next one comes.
    pub fn is_ticked(&self) -> bool {
        self.tick > 0.0
    }

    /// All is done.
    pub fn is_finished(&self) -> bool {
        self.is_started && self.current >= self.once.len() && !self.is_ticked()
    }

    fn first_open(&self, met: &[bool]) -> usize {
        let is_open = |at: &usize| !self.kept[*at] && !met.get(*at).copied().unwrap_or(false);
        (0..self.once.len()).find(is_open).unwrap_or(self.once.len())
    }

    fn move_to(&mut self, step: usize) {
        (self.current, self.settles) = (step, 0.0);
        for (kept, once) in self.kept.iter_mut().zip(&self.once).take(step) {
            *kept |= once;
        }
    }

    /// Goes on by `dt` seconds. `met` is for each step whether its condition holds.
    pub fn update(&mut self, met: &[bool], dt: f64) {
        if self.is_finished() {
            return;
        }
        let target = self.first_open(met);
        if !self.is_started {
            self.is_started = true;
            self.move_to(target);
        } else if self.is_ticked() {
            self.tick -= dt;
            if !self.is_ticked() {
                // it may have come undone meanwhile: the lesson stays at it then
                self.move_to(target);
            }
        } else if target == self.current {
            self.settles = 0.0;
        } else {
            self.settles += dt;
            if target < self.current && self.settles >= Self::UNDONE {
                self.move_to(target);
            } else if target > self.current && self.settles >= Self::SETTLES {
                (self.settles, self.tick) = (0.0, Self::TICKS);
            }
        }
    }
}

#[cfg(test)]
mod tests;
