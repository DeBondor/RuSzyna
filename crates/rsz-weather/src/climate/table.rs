// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/climate.cpp
//! The stations known, and the nearest of them.

use rsz_text::{Diagnostics, Location, Severity};

use super::{Month, Station, normals};
use crate::conditions::Place;
use crate::num::cos;

/// Stations higher than this \[m\] are summits, whose climate isn't that of the valleys around them: a place gets one only
/// when it is asked for by name.
const SUMMIT: f32 = 1000.0;
/// No number of a table is further from zero than this.
const MOST: f32 = 10000.0;
/// No table has more stations than this.
const MOST_STATIONS: usize = 10000;

/// The weather stations a climate is taken from.
#[derive(Clone, Debug, PartialEq)]
pub struct Stations {
    list: Vec<Station>,
    /// Stands in for a place without a station near.
    stand_in: Station,
}

impl Default for Stations {
    fn default() -> Self {
        Self::builtin()
    }
}

impl Stations {
    /// How far a station speaks for its surroundings \[km\].
    pub const REACH: f32 = 150.0;

    /// The table built in ([`normals`]).
    pub fn builtin() -> Self {
        Self {
            list: normals::stations(),
            stand_in: normals::stand_in(),
        }
    }

    /// Reads a table from a text: `station <name> <latitude> <longitude> <elevation>`, and after it for that station
    /// `month <1..12>` with the eleven numbers of [`Month`] and `rose <winter|spring|summer|autumn>` with the eight shares
    /// of the wind; `#` starts a comment. The rows a station leaves out are those of the station which stands in.
    ///
    /// `None` when it holds no station. Faults are reported with `file` and the line; the row at fault is left out.
    pub fn parse(text: &str, file: &str, diagnostics: &Diagnostics) -> Option<Self> {
        let stand_in = normals::stand_in();
        let mut list: Vec<Station> = Vec::new();
        for (row, line) in (1..).zip(text.lines()) {
            let fault = |message: String| {
                diagnostics.report(Severity::Warning, Location::new(file, row), message);
            };
            let mut words = line.split_ascii_whitespace();
            let Some(keyword) = words.next().filter(|word| !word.starts_with('#')) else {
                continue;
            };
            if keyword == "station" && list.len() >= MOST_STATIONS {
                fault(format!(
                    "more than {MOST_STATIONS} stations, the rest is left out"
                ));
                break;
            }
            match (keyword, list.last_mut()) {
                ("station", _) => match read_station(words, &stand_in) {
                    Some(station) => list.push(station),
                    None => fault("expected: station name latitude longitude elevation".into()),
                },
                ("month", Some(station)) => {
                    if read_month(words, station).is_none() {
                        fault("expected: month, its number 1 to 12 and eleven numbers".into());
                    }
                }
                ("rose", Some(station)) => {
                    if read_rose(words, station).is_none() {
                        fault("expected: rose, winter, spring, summer or autumn and eight shares".into());
                    }
                }
                ("month" | "rose", None) => fault(format!("{keyword} before the first station")),
                (other, _) => fault(format!("expected station, month or rose, found {other:?}")),
            }
        }
        (!list.is_empty()).then_some(Self { list, stand_in })
    }

    /// All of them.
    pub fn list(&self) -> &[Station] {
        &self.list
    }

    /// The station which stands in where there is none near: the lowlands in the middle of Poland, away from the sea and the
    /// mountains.
    pub fn stand_in(&self) -> &Station {
        &self.stand_in
    }

    /// The station nearest to a place within `reach` km, the summits left out, or the one which stands in.
    pub fn nearest(&self, place: Place, reach: f32) -> &Station {
        let mut best = &self.stand_in;
        let mut best_distance = reach;
        for station in self.list.iter().filter(|station| station.elevation <= SUMMIT) {
            // km, flat enough over a country
            let north = (station.latitude - place.latitude) * 111.2;
            let east = (station.longitude - place.longitude) * 111.2 * cos(place.latitude.to_radians());
            let distance = (north * north + east * east).sqrt();
            if distance <= best_distance {
                (best_distance, best) = (distance, station);
            }
        }
        best
    }

    /// The climate of a place, or of the station which stands in when the place isn't known.
    pub fn at(&self, place: Option<Place>) -> &Station {
        place.map_or(&self.stand_in, |place| self.nearest(place, Self::REACH))
    }
}

fn numbers<'a, const N: usize>(mut words: impl Iterator<Item = &'a str>) -> Option<[f32; N]> {
    let mut row = [0.0; N];
    for number in &mut row {
        *number = words.next()?.parse().ok().filter(|n: &f32| n.abs() <= MOST)?;
    }
    Some(row)
}

fn read_station<'a>(mut words: impl Iterator<Item = &'a str>, stand_in: &Station) -> Option<Station> {
    let name = words.next()?.to_owned();
    let [latitude, longitude, elevation] = numbers(words)?;
    Some(Station {
        name,
        latitude,
        longitude,
        elevation,
        ..stand_in.clone()
    })
}

fn read_month<'a>(mut words: impl Iterator<Item = &'a str>, station: &mut Station) -> Option<()> {
    let number: usize = words.next()?.parse().ok()?;
    let month = station.months.get_mut(number.checked_sub(1)?)?;
    *month = Month::from_row(numbers(words)?);
    Some(())
}

fn read_rose<'a>(mut words: impl Iterator<Item = &'a str>, station: &mut Station) -> Option<()> {
    let season = words.next()?;
    let index = ["winter", "spring", "summer", "autumn"]
        .iter()
        .position(|name| *name == season)?;
    *station.roses.get_mut(index)? = numbers(words)?;
    Some(())
}
