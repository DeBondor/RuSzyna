// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp
//! The weather section of a scenery (`weather ... endweather`), and the same entries as a text of a script or an event.
//!
//! An entry is a keyword and the words after it: `visibility 4000`, `clouds Sc BKN 600`, `metar "27010KT 9999 SCT030"`,
//! `climate storm`. An entry cut short keeps what it could read; a word nobody knows is a [`Fault`] and is passed over.

use rsz_core::Rng;

use crate::climate::{self, Kind, Stations};
use crate::clouds::{CloudLayer, Genus};
use crate::conditions::{Conditions, Place, Precipitation};
use crate::metar::{self, coverage_from_amount, words};
use crate::num::{clamp, max, min};
use crate::psychrometry;

/// The words which start an entry, in the order they are written about.
const KEYWORDS: [&str; 21] = [
    "metar",
    "visibility",
    "haze",
    "groundfog",
    "fognoise",
    "noclouds",
    "clear",
    "clouds",
    "precipitation",
    "cloudwind",
    "temperature",
    "elevation",
    "seed",
    "transition",
    "snowcover",
    "wind",
    "temperaturerange",
    "dewpoint",
    "humidity",
    "location",
    "climate",
];

/// Whether a word starts an entry.
pub fn is_keyword(word: &str) -> bool {
    KEYWORDS.iter().any(|keyword| keyword.eq_ignore_ascii_case(word))
}

/// What the entries of a section are read with: what they leave to the simulation.
pub struct Surroundings<'a> {
    /// The temperature of the air now \[degrees C\], for a humidity without a temperature.
    pub temperature: f32,
    /// The month, 1..=12, for the climate.
    pub month: u8,
    /// Where the scenery lies when no `location` entry says it, for the climate.
    pub place: Option<Place>,
    /// The climates.
    pub stations: &'a Stations,
    /// Whether a report is taken with its wind at the ground and its dew point ([`metar::read`]).
    pub full: bool,
    /// Draws the day of a climate without a seed.
    pub draws: &'a mut Rng,
}

/// What a section said besides the weather itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extras {
    /// The height of the ground the heights of the weather are counted from \[m\].
    pub elevation: Option<f32>,
    /// How long the change to this weather takes \[s\].
    pub transition: Option<f32>,
    /// The words nobody understood.
    pub faults: Vec<Fault>,
}

/// A word of a section which was passed over.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("word {}: expected {expected}, found {found:?}", .word + 1)]
pub struct Fault {
    /// Its place among the words of the section, from 0.
    pub word: usize,
    /// The word.
    pub found: String,
    /// What was expected there.
    pub expected: &'static str,
}

/// A number, the whole of a word: digits, a sign, a point, an exponent, nothing else.
fn number(word: &str) -> Option<f32> {
    let word = word.trim_ascii();
    word.bytes()
        .all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b))
        .then(|| word.parse::<f32>().ok())
        .flatten()
        .filter(|number| number.is_finite())
}

/// Reads the entries of a section into `conditions`, on top of what they hold.
pub fn read<S: AsRef<str>>(
    section: &[S],
    surroundings: &mut Surroundings,
    conditions: &mut Conditions,
) -> Extras {
    let mut reader = Reader {
        words: section,
        next: 0,
        conditions,
        surroundings,
        extras: Extras::default(),
    };
    while let Some(keyword) = reader.word() {
        reader.entry(&keyword.to_ascii_lowercase(), keyword);
    }
    let extras = reader.extras;
    conditions.normalize();
    extras
}

/// Reads a text of a script, an event or a player: the entries of a section when it starts with a keyword of one, else a
/// report. `None`, with `conditions` as they were, when it says nothing.
pub fn read_text(text: &str, surroundings: &mut Surroundings, conditions: &mut Conditions) -> Option<Extras> {
    let words: Vec<&str> = words(text).collect();
    if is_keyword(words.first()?) {
        return Some(read(&glue_reports(&words), surroundings, conditions));
    }
    metar::read(text, surroundings.full, conditions).then(Extras::default)
}

fn strip_quotes(word: &str) -> &str {
    let word = word.strip_prefix('"').unwrap_or(word);
    word.strip_suffix('"').unwrap_or(word)
}

/// The quoted report of a section given as a text is split by the reading of the text: glues it back up to the next keyword.
fn glue_reports(words: &[&str]) -> Vec<String> {
    let mut glued = Vec::with_capacity(words.len());
    let mut words = words.iter().copied().peekable();
    while let Some(word) = words.next() {
        glued.push(word.to_owned());
        if word.eq_ignore_ascii_case("metar") {
            let mut report: Vec<&str> = Vec::new();
            while let Some(group) = words.next_if(|word| !is_keyword(word)) {
                report.push(strip_quotes(group));
            }
            glued.push(report.join(" ").trim_start_matches(' ').to_owned());
        }
    }
    glued
}

struct Reader<'a, 'b, S> {
    words: &'a [S],
    next: usize,
    conditions: &'a mut Conditions,
    surroundings: &'a mut Surroundings<'b>,
    extras: Extras,
}

impl<'a, S: AsRef<str>> Reader<'a, '_, S> {
    fn peek(&self) -> Option<&'a str> {
        self.words.get(self.next).map(AsRef::as_ref)
    }

    fn word(&mut self) -> Option<&'a str> {
        let word = self.peek()?;
        self.next += 1;
        Some(word)
    }

    /// The next word when it is a number.
    fn number(&mut self) -> Option<f32> {
        let value = number(self.peek()?)?;
        self.next += 1;
        Some(value)
    }

    /// The word just read isn't one.
    fn fault(&mut self, found: &str, expected: &'static str) {
        self.extras.faults.push(Fault {
            word: self.next.saturating_sub(1),
            found: found.to_owned(),
            expected,
        });
    }

    /// Puts the next number into its place; without one the place stays as it was.
    fn number_into(&mut self, place: impl FnOnce(&mut Conditions) -> &mut f32) -> bool {
        let value = self.number();
        if let Some(value) = value {
            *place(self.conditions) = value;
        }
        value.is_some()
    }

    fn entry(&mut self, keyword: &str, written: &str) {
        match keyword {
            "metar" => {
                // a single quoted word
                if let Some(report) = self.word() {
                    metar::read(strip_quotes(report), self.surroundings.full, self.conditions);
                }
            }
            "visibility" => _ = self.number_into(|c| &mut c.visibility),
            "haze" => _ = self.number_into(|c| &mut c.haze_height),
            "groundfog" => {
                self.number_into(|c| &mut c.groundfog_thickness);
                self.number_into(|c| &mut c.groundfog_visibility);
            }
            "fognoise" => _ = self.number_into(|c| &mut c.fog_noise),
            "noclouds" | "clear" => self.conditions.clouds.clear(),
            "clouds" => self.clouds(),
            "precipitation" => self.precipitation(),
            "cloudwind" => {
                self.number_into(|c| &mut c.cloud_wind_direction);
                self.number_into(|c| &mut c.cloud_wind_speed);
            }
            "wind" => {
                if let (Some(direction), Some(speed)) = (self.number(), self.number()) {
                    let gust = self.number().unwrap_or(0.0);
                    self.conditions.describe_wind(direction, speed, gust);
                }
            }
            // a single temperature holds all day
            "temperature" => {
                if let Some(temperature) = self.number() {
                    self.conditions.set_temperature(temperature);
                }
            }
            "temperaturerange" => self.temperature_range(),
            "dewpoint" => {
                if let Some(dew_point) = self.number() {
                    self.conditions.dew_point = Some(dew_point);
                }
            }
            "humidity" => self.humidity(),
            "location" => {
                if let (Some(latitude), Some(longitude)) = (self.number(), self.number()) {
                    self.conditions.place = Some(Place { latitude, longitude });
                }
            }
            "climate" => self.climate(),
            "elevation" => self.extras.elevation = self.number().or(self.extras.elevation),
            "seed" => {
                if let Some(seed) = self.number() {
                    self.conditions.seed = max(seed, 0.0) as u32;
                }
            }
            "snowcover" => {
                if let Some(depth) = self.number() {
                    self.conditions.snow.depth = Some(max(depth, 0.0));
                    self.number_into(|c| &mut c.snow.drift);
                    self.number_into(|c| &mut c.snow.fresh);
                    self.number_into(|c| &mut c.snow.tracks);
                }
            }
            "transition" => {
                self.extras.transition = self
                    .number()
                    .map(|time| max(time, 0.0))
                    .or(self.extras.transition);
            }
            _ => self.fault(written, "an entry of the weather"),
        }
    }

    /// `clouds genus [amount [base [top [density]]]]`: the amount in eighths or as in a report.
    fn clouds(&mut self) {
        let Some(name) = self.word() else { return };
        let Some(genus) = Genus::from_name(name) else {
            self.fault(name, "a genus of clouds");
            return;
        };
        let amount = self
            .peek()
            .and_then(|word| coverage_from_amount(&word.to_ascii_uppercase()));
        let coverage = if let Some(amount) = amount {
            self.next += 1;
            amount
        } else {
            self.number().map_or(0.0, |eighths| eighths / 8.0)
        };
        let mut layer = CloudLayer::typical(genus, coverage, genus.look().base);
        if let Some(base) = self.number() {
            layer.base = base;
            layer.top = base + genus.look().thickness;
            layer.top = self.number().unwrap_or(layer.top);
            layer.density = self.number().unwrap_or(layer.density);
        }
        self.conditions.clouds.push(layer);
    }

    /// `precipitation [none | rain | snow | auto] [intensity]`.
    fn precipitation(&mut self) {
        let Some(word) = self.peek() else { return };
        let kind = match word.to_ascii_lowercase().as_str() {
            "none" => Some(Precipitation::None),
            "rain" => Some(Precipitation::Rain),
            "snow" => Some(Precipitation::Snow),
            "auto" | "automatic" => Some(Precipitation::Automatic),
            _ => None,
        };
        if let Some(kind) = kind {
            self.next += 1;
            self.conditions.precipitation = kind;
        }
        let usual = if self.conditions.precipitation == Precipitation::None {
            0.0
        } else {
            0.5
        };
        self.conditions.precipitation_intensity = self.number().unwrap_or(usual);
    }

    /// `temperaturerange lowest highest`: of the day.
    fn temperature_range(&mut self) {
        if let (Some(lowest), Some(highest)) = (self.number(), self.number()) {
            self.conditions.temperature_min = Some(min(lowest, highest));
            self.conditions.temperature_max = Some(max(lowest, highest));
            self.conditions.temperature = Some(0.5 * (lowest + highest));
        }
    }

    /// The relative humidity in percent, at the temperature given before it (or the one of the simulation).
    fn humidity(&mut self) {
        if let Some(humidity) = self.number() {
            let temperature = self
                .conditions
                .temperature
                .unwrap_or(self.surroundings.temperature);
            self.conditions.dew_point = Some(psychrometry::dew_point(
                temperature,
                clamp(humidity / 100.0, 0.01, 1.0),
            ));
        }
    }

    /// Whether the keyword which comes next is the kind of weather of its name and not an entry: nothing follows it which such an
    /// entry would have.
    fn names_a_kind(&self, keyword: &str) -> bool {
        const KINDS: [&str; 5] = ["none", "rain", "snow", "auto", "automatic"];
        let after = self.words.get(self.next + 1).map(AsRef::as_ref);
        let is_entry = after.is_some_and(|word| {
            number(word).is_some() || KINDS.iter().any(|kind| kind.eq_ignore_ascii_case(word))
        });
        Kind::from_name(keyword).is_some() && !is_entry
    }

    /// `climate [kind]`: the weather the place has in this month; without a kind an average day, `random`: one drawn as often
    /// as each comes.
    fn climate(&mut self) {
        let named = self
            .peek()
            .filter(|word| (!is_keyword(word) || self.names_a_kind(word)) && number(word).is_none());
        self.next += usize::from(named.is_some());
        let word = named.unwrap_or("typical");
        // a seed of the description makes the same day each time, without one it's another day each time
        let place = self.conditions.place;
        let station = self.surroundings.stations.at(place.or(self.surroundings.place));
        let month = self.surroundings.month.clamp(1, 12);
        let mut seed = || match self.conditions.seed {
            0 => self.surroundings.draws.range(1.0, 1_000_000.0) as u32,
            seed => seed,
        };
        let made = if word.eq_ignore_ascii_case("random") {
            let seed = seed();
            let kind = climate::pick(station, month, (seed % 9973) as f32 / 9973.0);
            Some(climate::make(station, month, kind, seed))
        } else {
            Kind::from_name(word).map(|kind| climate::make(station, month, kind, seed()))
        };
        match made {
            Some(made) => *self.conditions = Conditions { place, ..made },
            None => self.fault(word, "a kind of weather or random"),
        }
    }
}

#[cfg(test)]
mod tests;
