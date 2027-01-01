// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/liveweather.cpp, environment/liveweatherreport.cpp
//! The weather as it is now at the place of a scenery, from Open-Meteo.
//!
//! This module has no network code. It builds the address to ask ([`Request`]), says when ([`Schedule`]), and reads the
//! answer ([`read`]); whoever has a network implements [`Source`], and [`Live`] puts the three together and hands out
//! [`Command`]s for the simulation, so a server alone asks and all its clients get the same weather.
//!
//! **It is off until [`Live::allow`]**: the player has to agree to the first connection, and has to be shown [`CREDIT`]. The
//! request carries nothing but the coordinates of the scenery, rounded to a hundredth of a degree (about a kilometre): no
//! name, no key, no version, no number of the player.

use serde_json::Value;

use crate::conditions::{Conditions, Place};
use crate::metar;
use crate::world::Command;

/// What has to be shown where the live weather is used: the licence of the data asks for it.
pub const CREDIT: &str = "Weather data by Open-Meteo.com (CC BY 4.0)";

/// The longest answer read \[bytes\]; an ordinary one has about a thousand.
const LONGEST_ANSWER: usize = 1 << 18;
/// The strongest wind an answer is taken with \[m/s\]: the strongest gusts measured in Poland are about 70.
const STRONGEST_WIND: f64 = 75.0;
/// How long the change to a new report takes \[s\].
const CHANGE: f32 = 120.0;

/// A question for the weather of a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Request {
    latitude: f64,
    longitude: f64,
}

impl Request {
    /// For a place \[degrees\]; `None` when there is no such place on the Earth.
    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        let sound = (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude);
        // the sum turns a negative zero into a plain one
        let rounded = |degrees: f64| (degrees * 100.0).round() / 100.0 + 0.0;
        sound.then(|| Self {
            latitude: rounded(latitude),
            longitude: rounded(longitude),
        })
    }

    /// The place asked for, rounded: latitude and longitude \[degrees\].
    pub fn place(&self) -> (f64, f64) {
        (self.latitude, self.longitude)
    }

    /// The address to get. Nothing else goes out: whoever sends it adds no header which tells about the player.
    pub fn url(&self) -> String {
        format!(
            "https://api.open-meteo.com/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,\
             relative_humidity_2m,dew_point_2m,weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,\
             cloud_cover_high,wind_speed_10m,wind_direction_10m,wind_gusts_10m,visibility,snow_depth&wind_speed_unit=ms",
            self.latitude, self.longitude
        )
    }
}

/// The weather an answer tells about.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// The conditions as a weather report ([`metar::read`]).
    pub metar: String,
    /// The snow lying there \[m\].
    pub snow_depth: Option<f32>,
}

/// Why an answer is no report.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AnswerError {
    /// It isn't JSON, or not an object.
    #[error("the answer isn't an object of JSON")]
    NotJson,
    /// It is longer than any answer of the service.
    #[error("the answer has {0} bytes")]
    TooLong(usize),
    /// The service says why it gives none.
    #[error("the service refused: {0}")]
    Refused(String),
    /// A part of it is missing.
    #[error("the answer has no {0}")]
    Missing(&'static str),
}

/// A number kept within what it can be: the least for anything below it.
fn within(value: f64, least: f64, most: f64) -> f64 {
    if value >= least { value.min(most) } else { least }
}

/// The group of the present weather in a report of a weather code of the WMO; none for a dry clear one.
pub fn present_weather(code: u8) -> Option<&'static str> {
    Some(match code {
        45 => "FG",
        48 => "FZFG", // the fog leaving rime
        51 => "-DZ",
        53 => "DZ",
        55 => "+DZ",
        56 => "-FZDZ",
        57 => "+FZDZ",
        61 => "-RA",
        63 => "RA",
        65 => "+RA",
        66 => "-FZRA",
        67 => "+FZRA",
        71 => "-SN",
        73 => "SN",
        75 => "+SN",
        77 => "SG",
        80 => "-SHRA",
        81 => "SHRA",
        82 => "+SHRA",
        85 => "-SHSN",
        86 => "+SHSN",
        95 => "TSRA",
        96 => "TSRAGR",
        99 => "+TSRAGR",
        _ => return None,
    })
}

/// The present conditions of an answer; a number missing in it is an ordinary one.
struct Block<'a>(&'a Value);

impl Block<'_> {
    fn number(&self, name: &str) -> Option<f64> {
        self.0.get(name)?.as_f64()
    }

    /// The wind at 10 m \[m/s\], to the nearest ten degrees it blows from; the gusts where they are well over it.
    fn wind(&self) -> String {
        let speed = within(self.number("wind_speed_10m").unwrap_or(0.0), 0.0, STRONGEST_WIND);
        let gust = within(self.number("wind_gusts_10m").unwrap_or(0.0), 0.0, STRONGEST_WIND);
        let direction = within(self.number("wind_direction_10m").unwrap_or(0.0), 0.0, 360.0);
        let metres = speed.round();
        let heading = match (metres > 0.0, (direction / 10.0).round() * 10.0 % 360.0) {
            (false, _) => 0.0,
            // a north wind is 360, 000 a calm
            (true, 0.0) => 360.0,
            (true, heading) => heading,
        };
        let gusts = if gust >= speed + 5.0 {
            format!("G{:02}", gust.round())
        } else {
            String::new()
        };
        format!("{heading:03}{metres:02}{gusts}MPS")
    }

    /// The low layer with its base the one given, the middle and the high ones at the heights of their levels, the heaped
    /// clouds of the showers and the storms on the first of them; the total only where the layers are missing.
    fn clouds(&self, code: u8, low_base: f64, groups: &mut Vec<String>) {
        let before = groups.len();
        for (name, base) in [
            ("cloud_cover_low", low_base),
            ("cloud_cover_mid", 3500.0),
            ("cloud_cover_high", 7500.0),
        ] {
            let Some(mut text) = layer(self.number(name).unwrap_or(0.0), base) else {
                continue;
            };
            if code >= 80 && groups.len() == before {
                text.push_str(if code >= 95 { "CB" } else { "TCU" });
            }
            groups.push(text);
        }
        if groups.len() == before {
            let total = layer(self.number("cloud_cover").unwrap_or(0.0), low_base);
            groups.push(total.unwrap_or_else(|| "NSC".to_owned()));
        }
    }
}

/// A layer of clouds by the share of the sky covered \[%\] and its base \[m\]; none for too few of them.
fn layer(cover: f64, base: f64) -> Option<String> {
    let amount = match cover {
        c if c < 6.0 => return None,
        c if c <= 25.0 => "FEW",
        c if c <= 50.0 => "SCT",
        c if c <= 87.0 => "BKN",
        _ => "OVC",
    };
    Some(format!("{amount}{:03}", (base / 30.48).round().clamp(1.0, 999.0)))
}

/// Whole degrees, M for below zero.
fn degrees(value: f64) -> String {
    let whole = value.round();
    format!("{}{:02}", if whole < 0.0 { "M" } else { "" }, whole.abs())
}

/// Reads an answer of Open-Meteo: its `current` block.
pub fn read(answer: &str) -> Result<Report, AnswerError> {
    if answer.len() > LONGEST_ANSWER {
        return Err(AnswerError::TooLong(answer.len()));
    }
    let answer: Value = serde_json::from_str(answer).map_err(|_| AnswerError::NotJson)?;
    if !answer.is_object() {
        return Err(AnswerError::NotJson);
    }
    if let Some(reason) = answer.get("reason").and_then(Value::as_str) {
        return Err(AnswerError::Refused(
            reason.chars().filter(|c| !c.is_control()).take(200).collect(),
        ));
    }
    let current = answer
        .get("current")
        .filter(|c| c.is_object())
        .ok_or(AnswerError::Missing("current"))?;
    let block = Block(current);
    let temperature = |value| within(value, -90.0, 60.0);
    let air = temperature(
        block
            .number("temperature_2m")
            .ok_or(AnswerError::Missing("temperature_2m"))?,
    );
    let dew = temperature(block.number("dew_point_2m").unwrap_or(air - 3.0));

    let visibility = within(block.number("visibility").unwrap_or(10000.0), 0.0, 9999.0);
    let mut groups = vec![block.wind(), format!("{:04}", visibility.round())];
    // what falls, and a mist where the air is wet and the view short without anything else
    let code = within(block.number("weather_code").unwrap_or(0.0), 0.0, 99.0) as u8;
    let humid = block.number("relative_humidity_2m").unwrap_or(0.0) > 85.0;
    if let Some(weather) = present_weather(code).or((visibility < 5000.0 && humid).then_some("BR")) {
        groups.push(weather.to_owned());
    }
    // the base of the low clouds the spread of the temperature and the dew point gives (125 m a degree)
    let low_base = (125.0 * (air - dew).max(0.0)).clamp(120.0, 1900.0);
    block.clouds(code, low_base, &mut groups);
    groups.push(format!("{}/{}", degrees(air), degrees(dew)));
    let snow_depth = block
        .number("snow_depth")
        .map(|depth| within(depth, 0.0, 10.0) as f32);
    Ok(Report {
        metar: groups.join(" "),
        snow_depth,
    })
}

/// When the next question is due, by the real time \[s\], never by the time of the simulation: sped up sixty times it would
/// ask every few seconds, against the limits of the service (10 000 a day).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Schedule {
    due: f64,
}

impl Schedule {
    /// The shortest time between two questions \[s\].
    pub const SHORTEST: f64 = 60.0;
    /// The longest one \[s\].
    pub const LONGEST: f64 = 300.0;
    /// The time to the next try after a failed one \[s\].
    pub const RETRY: f64 = 60.0;

    /// Whether it is time to ask.
    pub fn due(&self, now: f64) -> bool {
        now >= self.due
    }

    /// A question went out; the next one after `interval`, kept within the shortest and the longest.
    pub fn asked(&mut self, now: f64, interval: f64) {
        self.due = now + within(interval, Self::SHORTEST, Self::LONGEST);
    }

    /// The question failed: tried again in a minute, or sooner where the next one is due sooner.
    pub fn failed(&mut self, now: f64) {
        self.due = self.due.min(now + Self::RETRY);
    }
}

/// Somebody with a network. It must not hold the caller up: [`Source::ask`] starts, [`Source::take`] looks whether it is
/// done.
pub trait Source {
    /// Starts to get the answer to a request. It isn't called again until [`Source::take`] gave something.
    fn ask(&mut self, request: Request);

    /// The answer, once, when it came: the body of it, or why it didn't come.
    fn take(&mut self) -> Option<Result<String, String>>;
}

/// What the live weather is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    /// The player didn't allow it, or switched it off.
    #[default]
    Off,
    /// The scenery isn't on the map; its own weather stands.
    NoPlace,
    /// The first report hasn't come yet; the weather of the scenery stands.
    Waiting,
    /// The weather is the one of this report. [`CREDIT`] is to be shown.
    Report(String),
    /// The last question failed; it is asked again.
    Failed(String),
}

/// Asks for the weather now and then and turns the answers into commands.
#[derive(Debug)]
pub struct Live<S> {
    source: S,
    allowed: bool,
    asking: bool,
    /// The first report came and was applied with the snow it gives.
    applied: bool,
    interval: f64,
    schedule: Schedule,
    status: Status,
}

impl<S: Source> Live<S> {
    /// Asks nothing until it is allowed to. `interval` is the time between two questions \[s\], 60 to 300.
    pub fn new(source: S, interval: f64) -> Self {
        Self {
            source,
            allowed: false,
            asking: false,
            applied: false,
            interval,
            schedule: Schedule::default(),
            status: Status::Off,
        }
    }

    /// The player agreed to the connection, or took it back.
    pub fn allow(&mut self, allowed: bool) {
        self.allowed = allowed;
        self.status = if allowed { Status::Waiting } else { Status::Off };
    }

    /// Another time between two questions \[s\], kept within the shortest and the longest ([`Schedule`]).
    pub fn set_interval(&mut self, interval: f64) {
        self.interval = interval;
    }

    /// What it is doing, for the player.
    pub fn status(&self) -> &Status {
        &self.status
    }

    /// To be called every frame, with the real time \[s\], whether the simulation runs (nothing is asked in a pause), and the
    /// place the weather is for: the vehicle driven or the camera ([`crate::georeference::Origin::place`]), `None` off the map.
    ///
    /// The first report comes with the snow lying there and goes at once; the next ones change the weather over two minutes
    /// and leave the snow as the simulation keeps it.
    pub fn poll(&mut self, now: f64, running: bool, place: Option<crate::sky::Observer>) -> Option<Command> {
        let mut command = None;
        if self.asking
            && let Some(answer) = self.source.take()
        {
            self.asking = false;
            if self.allowed {
                command = self.answered(now, answer);
            }
        }
        if !self.allowed || !running || self.asking || !self.schedule.due(now) {
            return command;
        }
        match place.and_then(|place| Request::new(place.latitude, place.longitude)) {
            Some(request) => {
                self.source.ask(request);
                self.asking = true;
                self.schedule.asked(now, self.interval);
            }
            None => self.status = Status::NoPlace,
        }
        command
    }

    fn answered(&mut self, now: f64, answer: Result<String, String>) -> Option<Command> {
        match answer.and_then(|answer| read(&answer).map_err(|error| error.to_string())) {
            Ok(report) => {
                let command = command(&report, !self.applied);
                self.applied |= command.is_some();
                self.status = match command {
                    Some(_) => Status::Report(report.metar),
                    None => Status::Failed(format!("the report wasn't understood: {}", report.metar)),
                };
                command
            }
            Err(error) => {
                self.schedule.failed(now);
                self.status = Status::Failed(error);
                None
            }
        }
    }
}

/// The change of the weather to a report. `first`: at once and with the snow lying there; else over two minutes, the snow left
/// as it is.
pub fn command(report: &Report, first: bool) -> Option<Command> {
    let mut conditions = Conditions::default();
    if !metar::read(&report.metar, true, &mut conditions) {
        return None;
    }
    if first {
        conditions.snow.depth = report.snow_depth;
    }
    Some(Command::Weather {
        conditions,
        seconds: if first { 0.0 } else { CHANGE },
        keep_place: true,
    })
}

impl Request {
    /// The same for a place of a scenery.
    pub fn at(place: Place) -> Option<Self> {
        Self::new(place.latitude.into(), place.longitude.into())
    }
}

#[cfg(test)]
mod tests;
