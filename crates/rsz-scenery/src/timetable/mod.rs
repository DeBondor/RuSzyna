// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/mtable.cpp, world/timetablestart.cpp
//! Timetables: `<train>.txt` or `<train>.json` beside the scenery.

use rsz_text::{Diagnostics, Files, Location, Severity, decode, leading_i64};
use serde::{Deserialize, Serialize};

use crate::load::ROOT;

mod card;
mod flags;
mod json;
mod names;
mod text;

#[cfg(test)]
mod tests;

pub use card::{Card, CardElement, CardPage, Shape};
pub use flags::ServiceFlags;
pub use names::{
    STOP_POINT, StationName, same_station, station_ascii, station_caption, station_key, stop_point_is_for,
    stop_point_station,
};

/// The most stops of a timetable.
pub const MOST_STOPS: usize = 100;
const DAY: f32 = 24.0 * 60.0;

/// A time of the day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    /// 0 to 23 as a rule; the author may have written anything.
    pub hour: i32,
    /// With a fraction: 30.5 is half a minute past.
    pub minute: f32,
}

impl Clock {
    /// Minutes from midnight.
    pub fn minutes(self) -> f64 {
        f64::from(self.hour) * 60.0 + f64::from(self.minute)
    }

    /// Moved round the clock, to a whole second.
    fn moved(self, minutes: i32) -> Self {
        let time = (self.hour as f32 * 60.0 + self.minute + minutes as f32).rem_euclid(DAY);
        Self {
            hour: (time / 60.0) as i32 % 24,
            minute: ((60.0 * time) as i32 % 3600) as f32 / 60.0,
        }
    }
}

/// A station, a stop or another place of a timetable.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    /// Its name.
    pub station: StationName,
    /// Kilometres along the line; 0 when it isn't given.
    pub km: f32,
    /// The highest speed on the way there, km/h.
    pub speed: Option<f32>,
    /// When the train arrives. Nothing: it doesn't stop.
    pub arrival: Option<Clock>,
    /// When the train leaves; at the last stop the time of the arrival.
    pub departure: Option<Clock>,
    /// The minutes the way there takes.
    pub ride: f32,
    /// How many tracks the line has on the way there, 1 or 2.
    pub tracks: i32,
    /// What the station has, with commas between: `po` for a stop beside the track, `pt` for one without passengers, `R3`
    /// for the radio channel 3, `@` for a change of direction... The service flags are taken out.
    pub ware: String,
    /// A stop without passengers.
    pub technical: bool,
    /// The radio channel to change to, 1 to 10.
    pub radio_channel: Option<u8>,
    /// How the train is served from here on.
    pub flags: ServiceFlags,
}

impl Stop {
    /// The train changes its direction here.
    pub fn turns_round(&self) -> bool {
        self.ware.contains('@')
    }
}

/// What a train is to do and when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Timetable {
    /// The number of the train, or the name of the file if it has none.
    pub train: String,
    /// `Os`, `TLK`...
    pub category: String,
    /// The name of the train, as `Halny`.
    pub label: String,
    /// The first station of the train.
    pub from: StationName,
    /// The last station of the train.
    pub to: StationName,
    /// The braked weight the train needs, per cent.
    pub brake_percent: f64,
    /// The type of the engine.
    pub engine: String,
    /// The load of the engine, tonnes.
    pub load: f64,
    /// How the whole train is served.
    pub flags: ServiceFlags,
    /// The stops. The C++ counts them from 1.
    pub stops: Vec<Stop>,
    /// The drawing, if the file has one.
    pub card: Option<Card>,
    /// There is a speed limit, km/h, in place of a timetable.
    pub speed_limit: Option<f64>,
}

/// What is wrong with a timetable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    /// A stop doesn't begin with a `[`.
    #[error("a row of a stop was expected")]
    NoRow,
    /// The first station of the train isn't given.
    #[error("the first station of the train isn't given")]
    NoRelation,
    /// There is neither a file nor a speed.
    #[error("there is no such timetable")]
    Missing,
    /// The file ends before the bottom of the table.
    #[error("the text ends before the bottom line of the table")]
    Truncated,
    /// There are more stops than [`MOST_STOPS`].
    #[error("there are more than {MOST_STOPS} stops")]
    TooLong,
    /// A `.json` file of something else.
    #[error("the file isn't a timetable")]
    Foreign,
    /// Broken JSON, a newer version of the format, or no stops.
    #[error("the file is damaged or of a newer version")]
    Malformed,
}

impl Fault {
    /// The number the C++ logs.
    pub fn code(self) -> i32 {
        match self {
            Self::NoRow => -4,
            Self::NoRelation => -5,
            Self::Missing => -8,
            Self::Truncated => -9,
            Self::TooLong => -10,
            Self::Foreign => -11,
            Self::Malformed => -12,
        }
    }
}

/// A timetable which couldn't be read to its end.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[error("can't read the timetable: {fault}")]
pub struct Unread {
    /// Why.
    pub fault: Fault,
    /// What was read before the fault.
    pub read: Timetable,
}

impl Timetable {
    /// The timetable a trainset or an event names, from the folder `scenery/`: `<name>.json`, else `<name>.txt`, else the
    /// name is a speed limit.
    pub fn load(files: &dyn Files, name: &str, diagnostics: &Diagnostics) -> Result<Self, Box<Unread>> {
        let path = |extension: &str| format!("{ROOT}{name}{extension}").replace('\\', "/");
        let json = path(".json");
        if let Ok(bytes) = files.open(&json) {
            match Self::from_json(name, bytes.as_slice(), &json, diagnostics) {
                Ok(timetable) => return Ok(timetable.with_start()),
                Err(unread) if unread.fault == Fault::Foreign => {}
                // the text is there for older versions of the game, so it may be good
                Err(unread) => {
                    diagnostics.report(Severity::Error, Location::new(json, 0), unread.to_string());
                }
            }
        }
        let text = path(".txt");
        let Ok(bytes) = files.open(&text) else {
            let read = Self {
                train: name.to_owned(),
                speed_limit: leading_i64(name)
                    .map(|(speed, _)| speed)
                    .filter(|speed| (11..200).contains(speed))
                    .map(|speed| speed as f64),
                ..Self::default()
            };
            return match read.speed_limit {
                Some(_) => Ok(read),
                None => Err(Box::new(Unread {
                    fault: Fault::Missing,
                    read,
                })),
            };
        };
        Self::from_text(name, &decode(bytes.as_slice()), &text, diagnostics).map(Self::with_start)
    }

    /// Reads a timetable drawn with letters. `file` is its name for the messages.
    pub fn from_text(
        name: &str,
        text: &str,
        file: &str,
        diagnostics: &Diagnostics,
    ) -> Result<Self, Box<Unread>> {
        text::read(name, text, file, diagnostics)
    }

    /// Reads a timetable the SKSRJ generator exported.
    pub fn from_json(
        name: &str,
        json: &[u8],
        file: &str,
        diagnostics: &Diagnostics,
    ) -> Result<Self, Box<Unread>> {
        json::read(name, json, file, diagnostics)
    }

    /// The first stop is the station the train starts from: it waits there for its time, though only the departure is given
    /// as a rule. A row of another station without an arrival is one the train passes.
    fn with_start(mut self) -> Self {
        if let Some(first) = self.stops.first_mut()
            && first.arrival.is_none()
            && first.station.ascii.eq_ignore_ascii_case(&self.from.ascii)
        {
            first.arrival = first.departure;
        }
        self
    }

    /// The same timetable, so many minutes later or earlier.
    pub fn moved(mut self, minutes: i32) -> Self {
        if minutes == 0 {
            return self;
        }
        if let Some(card) = &mut self.card {
            card.move_by(minutes);
        }
        for stop in &mut self.stops {
            for time in [&mut stop.arrival, &mut stop.departure].into_iter().flatten() {
                *time = time.moved(minutes);
            }
        }
        self
    }
}

/// The radio channel an entry of the station ware gives: `R` and 1 to 10, whatever follows. The words of the ware are read
/// glued together, `R2 H` is `R2H`.
fn radio_channel(entry: &str) -> Option<u8> {
    let number = entry.strip_prefix('R')?;
    if !number.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let (channel, _) = leading_i64(number)?;
    u8::try_from(channel)
        .ok()
        .filter(|channel| (1..=10).contains(channel))
}

/// The channel to change to at a station: of several the one which isn't in use, as a rule.
fn choose_channel(ware: &str, in_use: &mut Option<u8>) -> Option<u8> {
    let mut chosen = None;
    for channel in ware.split(',').filter_map(radio_channel) {
        if chosen.is_none() || Some(channel) != *in_use {
            chosen = Some(channel);
        }
    }
    *in_use = chosen.or(*in_use);
    chosen
}
