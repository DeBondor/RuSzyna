// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/climate.cpp, environment/climate.h
//! The climate of a place, month by month, and the weather made of it.
//!
//! A month at a station has kinds of weather ([`Kind`]), each with the temperatures of the day, the moisture, the wind, the
//! clouds, the visibility, what falls and the snow lying, and a weight that says how often it comes ([`weight`], [`pick`]).
//! [`make`] puts one day of a kind together.
//!
//! The numbers come in a [`Stations`] table. The one built in is the module [`normals`] and nothing else uses it: another
//! table takes its place as a text ([`Stations::parse`]).

mod day;
pub mod normals;
mod table;

pub use day::make;
pub use table::Stations;

use serde::{Deserialize, Serialize};

use crate::num::unit;

/// What has to be shown, word for word, by whatever uses the table built in: the terms of IMGW-PIB (README.md) ask for it.
pub const CREDIT: &str = "Źródłem pochodzenia danych jest Instytut Meteorologii i Gospodarki Wodnej – Państwowy Instytut \
    Badawczy. Dane Instytutu Meteorologii i Gospodarki Wodnej – Państwowego Instytutu Badawczego zostały przetworzone.";

/// What a month is like at a station.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Month {
    /// The mean lowest temperature of a day \[degrees C\].
    pub temperature_min: f32,
    /// The mean highest temperature of a day \[degrees C\].
    pub temperature_max: f32,
    /// The mean relative humidity \[%\].
    pub humidity: f32,
    /// The mean speed of the wind \[m/s\].
    pub wind_speed: f32,
    /// The mean sum of the precipitation \[mm\].
    pub precipitation: f32,
    /// Days with any precipitation.
    pub precipitation_days: f32,
    /// Days with snow lying.
    pub snow_days: f32,
    /// The deepest snow of the month on average \[cm\].
    pub snow_depth: f32,
    /// Days with fog.
    pub fog_days: f32,
    /// Days with a thunderstorm.
    pub storm_days: f32,
    /// The mean cover of the sky \[eighths\].
    pub cloudiness: f32,
}

impl Month {
    /// The middle between the lowest and the highest temperature of a day \[degrees C\].
    pub fn temperature(&self) -> f32 {
        0.5 * (self.temperature_min + self.temperature_max)
    }

    /// From the eleven numbers of a row, in the order of the fields.
    pub const fn from_row(row: [f32; 11]) -> Self {
        Self {
            temperature_min: row[0],
            temperature_max: row[1],
            humidity: row[2],
            wind_speed: row[3],
            precipitation: row[4],
            precipitation_days: row[5],
            snow_days: row[6],
            snow_depth: row[7],
            fog_days: row[8],
            storm_days: row[9],
            cloudiness: row[10],
        }
    }
}

/// The shares of the wind from N, NE, E, SE, S, SW, W, NW.
pub type WindRose = [f32; 8];

/// The climate of a weather station.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Station {
    /// Its name, with underscores for spaces.
    pub name: String,
    /// Degrees to the north.
    pub latitude: f32,
    /// Degrees to the east.
    pub longitude: f32,
    /// Above the sea \[m\].
    pub elevation: f32,
    /// January to December.
    pub months: [Month; 12],
    /// Winter (December to February), spring, summer, autumn.
    pub roses: [WindRose; 4],
}

/// A kind of weather a month may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An average day of the month.
    Typical,
    /// A high: little cloud, a wide range of the temperature.
    Fair,
    /// A low grey sky, dry.
    Overcast,
    /// Steady rain or snow from a thick layer.
    Precipitation,
    /// Passing showers from heaped clouds, gusty.
    Showers,
    /// A thunderstorm.
    Storm,
    /// A still foggy day.
    Fog,
    /// A winter high: clear, still, well below the average.
    Frost,
    /// Mild wet air over lying snow.
    Thaw,
    /// Heavy snow in a strong wind.
    Blizzard,
    /// A deep low passing: a very strong gusty wind.
    Gale,
    /// A hot spell.
    Heat,
}

impl Kind {
    /// All of them.
    pub const ALL: [Kind; 12] = [
        Kind::Typical,
        Kind::Fair,
        Kind::Overcast,
        Kind::Precipitation,
        Kind::Showers,
        Kind::Storm,
        Kind::Fog,
        Kind::Frost,
        Kind::Thaw,
        Kind::Blizzard,
        Kind::Gale,
        Kind::Heat,
    ];

    /// The word for it in the files; `weather.preset.<name>` is the key of the translation shown to a player.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Typical => "typical",
            Kind::Fair => "fair",
            Kind::Overcast => "overcast",
            Kind::Precipitation => "precipitation",
            Kind::Showers => "showers",
            Kind::Storm => "storm",
            Kind::Fog => "fog",
            Kind::Frost => "frost",
            Kind::Thaw => "thaw",
            Kind::Blizzard => "blizzard",
            Kind::Gale => "gale",
            Kind::Heat => "heat",
        }
    }

    /// The kind of a word, in any case.
    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|kind| kind.name().eq_ignore_ascii_case(name))
    }
}

const MONTH_DAYS: [f32; 12] = [
    31.0, 28.25, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0,
];

/// The place of a month (1..=12, others wrap round) in the tables.
fn month_index(month: u8) -> usize {
    (usize::from(month) + 11) % 12
}

/// How often a kind of weather comes in a month (1..=12) at a station; not normalised, 0 for one which doesn't come then.
pub fn weight(station: &Station, month: u8, kind: Kind) -> f32 {
    let index = month_index(month);
    let (month, days) = (&station.months[index], MONTH_DAYS[index]);
    let mean = month.temperature();
    let wet = unit(month.precipitation_days / days);
    let cover = unit(month.cloudiness / 8.0);
    let snowy = mean < 1.5;
    let when = |comes: bool, weight: f32| if comes { weight } else { 0.0 };
    match kind {
        Kind::Typical => 0.2,
        Kind::Fair => (1.0 - cover) * 0.6,
        Kind::Overcast => cover * 0.5,
        Kind::Precipitation => wet * if mean < 8.0 { 0.8 } else { 0.5 },
        Kind::Showers => wet * if mean > 8.0 { 0.4 } else { 0.1 },
        // the rare storm of a cold month isn't the summer one this kind of weather is
        Kind::Storm => when(mean > 5.0, unit(month.storm_days / days)),
        Kind::Fog => unit(month.fog_days / days),
        Kind::Frost => when(snowy, (1.0 - cover) * 0.5),
        Kind::Thaw => when(snowy && month.snow_days > 3.0, 0.12),
        Kind::Blizzard => when(snowy && month.snow_days > 3.0, wet * 0.12),
        Kind::Gale => 0.03 * month.wind_speed / 3.5,
        Kind::Heat => when(month.temperature_max > 22.0, 0.1),
    }
}

/// The kind drawn for a month (1..=12) by a number 0..1, each as often as it comes.
pub fn pick(station: &Station, month: u8, random: f32) -> Kind {
    let mut total = 0.0;
    for kind in Kind::ALL {
        total += weight(station, month, kind);
    }
    let mut left = unit(random) * total;
    for kind in Kind::ALL {
        left -= weight(station, month, kind);
        if left <= 0.0 {
            return kind;
        }
    }
    Kind::Typical
}

#[cfg(test)]
mod tests;
