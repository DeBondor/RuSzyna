// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp, docs/weather.md
//! `weather ... endweather` as entries with their values. What they make of the weather is up to `rsz-weather`, which reads the
//! words itself; this is for those who show or check a scenery.

use serde::{Deserialize, Serialize};

/// An entry of a weather section. Heights and distances are in metres, temperatures in degrees Celsius, speeds in metres per
/// second, and directions in degrees from the north, where the wind blows from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum WeatherEntry {
    /// The place of the scenery on the earth, degrees.
    Location { latitude: f32, longitude: f32 },
    /// The weather usual there in the month, of some kind if there is one.
    Climate(Option<String>),
    /// A weather report (METAR).
    Report(String),
    /// How far one sees.
    Visibility(f32),
    /// The height over which the haze thins out.
    Haze(f32),
    /// Fog lying on the ground, and how far one sees in it.
    GroundFog { thickness: f32, visibility: Option<f32> },
    /// How patchy it is, 0 to 1.
    FogNoise(f32),
    /// A layer of clouds: the kind and the amount as written.
    Clouds {
        genus: String,
        amount: String,
        base: f32,
        top: Option<f32>,
        density: Option<f32>,
    },
    /// Takes the clouds before it away.
    NoClouds,
    /// What falls, and how hard, 0 to 1.
    Precipitation { kind: String, intensity: Option<f32> },
    /// The wind at the ground.
    Wind {
        from: f32,
        speed: f32,
        gusts: Option<f32>,
    },
    /// The wind at the height of the clouds.
    CloudWind { from: f32, speed: f32 },
    /// The same all day.
    Temperature(f32),
    /// The lowest and the highest of the day.
    TemperatureRange { lowest: f32, highest: f32 },
    /// How moist the air is.
    DewPoint(f32),
    /// The same in percent.
    Humidity(f32),
    /// The height the heights of the weather are counted from.
    Elevation(f32),
    /// Another arrangement of the clouds.
    Seed(u32),
    /// How long the change to this weather takes, seconds.
    Transition(f32),
    /// Snow lying from the start: its depth, how far it was drifted and how loose it is, 0 to 1.
    SnowCover {
        depth: f32,
        drift: Option<f32>,
        loose: Option<f32>,
    },
}

/// A word of a weather section which means nothing there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeatherFault {
    /// Its number in the section, from 0.
    pub word: usize,
    /// The word.
    pub found: String,
}

struct Words<'w> {
    words: &'w [String],
    next: usize,
}

impl Words<'_> {
    fn peek(&self) -> Option<&str> {
        self.words.get(self.next).map(String::as_str)
    }

    fn word(&mut self) -> Option<String> {
        let word = self.peek()?.to_owned();
        self.next += 1;
        Some(word)
    }

    fn number(&mut self) -> Option<f32> {
        let number = self
            .peek()?
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())?;
        self.next += 1;
        Some(number)
    }

    /// `None` for an unknown word, or one whose values are missing.
    fn entry(&mut self) -> Option<WeatherEntry> {
        use WeatherEntry as W;
        Some(match self.word()?.to_ascii_lowercase().as_str() {
            "location" => W::Location {
                latitude: self.number()?,
                longitude: self.number()?,
            },
            "climate" => {
                let is_kind = self.peek().is_some_and(|word| !is_weather_keyword(word));
                W::Climate(if is_kind { self.word() } else { None })
            }
            "metar" => W::Report(self.word()?),
            "visibility" => W::Visibility(self.number()?),
            "haze" => W::Haze(self.number()?),
            "groundfog" => W::GroundFog {
                thickness: self.number()?,
                visibility: self.number(),
            },
            "fognoise" => W::FogNoise(self.number()?),
            "clouds" => W::Clouds {
                genus: self.word()?,
                amount: self.word()?,
                base: self.number()?,
                top: self.number(),
                density: self.number(),
            },
            "noclouds" | "clear" => W::NoClouds,
            "precipitation" => W::Precipitation {
                kind: self.word()?,
                intensity: self.number(),
            },
            "wind" => W::Wind {
                from: self.number()?,
                speed: self.number()?,
                gusts: self.number(),
            },
            "cloudwind" => W::CloudWind {
                from: self.number()?,
                speed: self.number()?,
            },
            "temperature" => W::Temperature(self.number()?),
            "temperaturerange" => W::TemperatureRange {
                lowest: self.number()?,
                highest: self.number()?,
            },
            "dewpoint" => W::DewPoint(self.number()?),
            "humidity" => W::Humidity(self.number()?),
            "elevation" => W::Elevation(self.number()?),
            "seed" => W::Seed(self.number()?.max(0.0) as u32),
            "transition" => W::Transition(self.number()?),
            "snowcover" => W::SnowCover {
                depth: self.number()?,
                drift: self.number(),
                loose: self.number(),
            },
            _ => return None,
        })
    }
}

fn is_weather_keyword(word: &str) -> bool {
    const KEYWORDS: [&str; 21] = [
        "location",
        "climate",
        "metar",
        "visibility",
        "haze",
        "groundfog",
        "fognoise",
        "clouds",
        "noclouds",
        "clear",
        "precipitation",
        "wind",
        "cloudwind",
        "temperature",
        "temperaturerange",
        "dewpoint",
        "humidity",
        "elevation",
        "seed",
        "transition",
        "snowcover",
    ];
    KEYWORDS.iter().any(|keyword| keyword.eq_ignore_ascii_case(word))
}

/// Reads the words of an [`Item::Weather`](crate::Item::Weather): the entries, and the words which aren't a part of any.
pub fn weather_entries(words: &[String]) -> (Vec<WeatherEntry>, Vec<WeatherFault>) {
    let mut words = Words { words, next: 0 };
    let (mut entries, mut faults) = (Vec::new(), Vec::new());
    while let Some(found) = words.peek().map(str::to_owned) {
        let word = words.next;
        match words.entry() {
            Some(entry) => entries.push(entry),
            None => faults.push(WeatherFault { word, found }),
        }
    }
    (entries, faults)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(words: &[&str]) -> (Vec<WeatherEntry>, Vec<WeatherFault>) {
        let words: Vec<String> = words.iter().map(ToString::to_string).collect();
        weather_entries(&words)
    }

    #[test]
    fn entries_have_their_values() {
        // the section shown in docs/weather.md of the original
        let mut words = vec!["metar", "27015KT 3000 -RA BR BKN008 OVC015 08/06"];
        words.extend(
            "visibility 12000 haze 800 groundfog 40 180 fognoise 0.6 clouds cumulus sct 1100 2600 clouds cirrus 3 8500 9200 0.8 \
             precipitation rain 0.5 cloudwind 250 12 temperature 8 elevation 310 seed 7 climate wind 270 5"
                .split_ascii_whitespace(),
        );
        let (entries, faults) = read(&words);
        assert_eq!((entries.len(), faults.len()), (14, 0));
        assert_eq!(entries[0], WeatherEntry::Report(words[1].to_owned()));
        assert_eq!(
            entries[6],
            WeatherEntry::Clouds {
                genus: "cirrus".into(),
                amount: "3".into(),
                base: 8500.0,
                top: Some(9200.0),
                density: Some(0.8)
            }
        );
        assert_eq!(entries[11], WeatherEntry::Seed(7));
        assert_eq!(entries[12], WeatherEntry::Climate(None));
        assert_eq!(
            entries[13],
            WeatherEntry::Wind {
                from: 270.0,
                speed: 5.0,
                gusts: None
            }
        );
        let (entries, _) = read(&["climate", "storm", "clear"]);
        assert_eq!(
            entries,
            [
                WeatherEntry::Climate(Some("storm".into())),
                WeatherEntry::NoClouds
            ]
        );
    }

    #[test]
    fn what_means_nothing_is_told() {
        let (entries, faults) = read(&["rainy", "visibility", "far", "haze", "5"]);
        assert_eq!(entries, [WeatherEntry::Haze(5.0)]);
        let found: Vec<_> = faults
            .iter()
            .map(|fault| (fault.word, fault.found.as_str()))
            .collect();
        assert_eq!(found, [(0, "rainy"), (1, "visibility"), (2, "far")]);
    }
}
