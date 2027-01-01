// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp
//! What a scenery sets for the whole world: the time, the fog, the sky, the cameras.

use rsz_core::glam::{DVec3, Vec3};
use rsz_text::{Case, Message, Severity, leading_f64, leading_i64};
use serde::{Deserialize, Serialize};

use crate::Name;
use crate::input::{Input, some_name};

/// The cameras a scenery can set.
pub const CAMERAS: usize = 10;

/// `atmo ... endatmo`: the fog and the clouds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Atmosphere {
    /// The range of the fog is drawn between these two, metres, and is then 10 to 25 000.
    pub fog: [f64; 2],
    /// The clouds: 0 clear, 1 overcast, more for rain up to 2. Negative: drawn between 0 and the number without its sign.
    pub overcast: Option<f32>,
}

impl Atmosphere {
    pub(crate) fn read(input: &mut Input<'_>) -> Self {
        // the words are the colour of the sky, the fog, the colour of the fog, the clouds; the colours have no meaning now
        let words = input.words_until("endatmo", Case::Lower);
        let number = |index: usize, what: &str| {
            let word: &String = words.get(index)?;
            let number = leading_f64(word).map(|(number, _)| number);
            if number.is_none() {
                let message = Message::new(
                    "text.not-a-value",
                    "expected {expected} for {what}, found \"{found}\"",
                )
                .with("expected", "a number")
                .with("what", what)
                .with("found", crate::input::shown(word));
                input.reader.tell(Severity::Error, message);
            }
            number
        };
        let fog = [3, 4].map(|index| number(index, "the fog of atmo").unwrap_or_default());
        Self {
            fog,
            overcast: number(8, "the overcast of atmo").map(|overcast| overcast as f32),
        }
    }
}

/// The time of the day a scenery starts at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Time {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
}

impl Time {
    /// `hour:minute`. Seconds after them are passed over.
    pub fn from_text(text: &str) -> Option<Self> {
        let mut parts = text
            .split(':')
            .map(|part| leading_i64(part).map(|(number, _)| number));
        let hour = parts.next()??;
        let minute = parts.next().flatten().unwrap_or(0);
        Some(Self {
            hour: u8::try_from(hour).ok().filter(|hour| *hour < 24)?,
            minute: u8::try_from(minute).ok().filter(|minute| *minute < 60)?,
        })
    }

    /// Reads `time h:m ... endtime`; the sunrise and the sunset which older sceneries give have no meaning.
    pub(crate) fn read(input: &mut Input<'_>) -> Option<Self> {
        input.next();
        let time = Self::from_text(&input.word);
        if time.is_none() {
            let found = crate::input::shown(&input.word);
            input.error(format!("expected the time as hour:minute, found \"{found}\""));
        }
        if !input.is("endtime") {
            input.skip_past("endtime");
        }
        time
    }
}

/// A place the free camera can jump to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    /// Which one, 0 to 9.
    pub index: usize,
    /// In the world. No `origin` moves it.
    pub position: DVec3,
    /// Degrees about the axes.
    pub angles: Vec3,
}

impl Camera {
    /// `last` is the index of the camera set last.
    pub(crate) fn read(last: &mut Option<usize>, input: &mut Input<'_>) -> Option<Self> {
        let words = input.words_until("endcamera", Case::Lower);
        let number = |index: usize| {
            let word: Option<&String> = words.get(index);
            word.and_then(|word| leading_f64(word))
                .map_or(0.0, |(number, _)| number)
        };
        let given = words
            .get(6)
            .map(|word| leading_i64(word).map_or(0, |(index, _)| index))
            .and_then(|index| usize::try_from(index).ok());
        let index = given.unwrap_or_else(|| last.map_or(0, |last| last + 1));
        if index >= CAMERAS {
            input.reader.report(
                Severity::Warning,
                format!("a scenery can set {CAMERAS} cameras, this one is left out"),
            );
            return None;
        }
        *last = Some(index);
        Some(Self {
            index,
            position: DVec3::new(number(0), number(1), number(2)),
            angles: DVec3::new(number(3), number(4), number(5)).as_vec3(),
        })
    }
}

/// `sky <model> endsky`: the name of the model of the sky; nothing for `none`.
pub(crate) fn read_sky(input: &mut Input<'_>) -> Option<Name> {
    let start = input.location();
    let sky = input.file_name("the model of the sky", Case::Lower);
    if &*sky == "endsky" {
        return None;
    }
    if sky.is_empty() {
        input.missing_end(start, "endsky");
    }
    input.skip_past("endsky");
    some_name(sky)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let time = |text| Time::from_text(text).map(|time| (time.hour, time.minute));
        assert_eq!(time("12:05"), Some((12, 5)));
        assert_eq!(time("7:30:59"), Some((7, 30)));
        assert_eq!(time("5"), Some((5, 0)));
        assert_eq!(time("24:00"), None);
        assert_eq!(time("-1:10"), None);
        assert_eq!(time("noon"), None);
    }
}
