// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp, utilities/inionlysettings.cpp
//! `config ... endconfig`: settings of the game which a scenery changes.
//!
//! In the original a scenery could set whatever `eu07.ini` sets, but for a short list of what is dangerous. Here it is the other
//! way round: there is a list of what a scenery may set, [`ALLOWED`], [`RULES`] and [`NUMBERS`], with what the sceneries of the
//! installation use and what belongs to a scenario. All the rest is the player's.

use serde::{Deserialize, Serialize};

use rsz_text::{leading_f64, leading_i64};

use crate::input::{Input, shown};

/// The day a scenario takes place on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Day {
    /// The day the player plays on.
    Today,
    /// A day of the year, 1 to 366.
    OfYear(u16),
}

/// A way of drawing the screens of a cab which a scenery can do without.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Runtime {
    /// Scripts in Python.
    Python,
    /// Scripts in Lua.
    Lua,
    /// Programs in WebAssembly.
    Wasm,
}

/// A setting a scenery may change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Setting {
    /// `joinduplicatedevents`: all events of a repeated name run when it is called, for the events after it.
    JoinRepeatedEvents(bool),
    /// `hiddenevents`: a track sets off the events named after it.
    EventsByTrackName(bool),
    /// `movelight` or `scenario.date`: the day, and so the season and the way of the sun.
    Day(Day),
    /// `scenario.time.override`: the hour the scenario begins at, 0 to 24, in place of the one in `time`.
    StartHour(f32),
    /// `scenario.time.offset`: hours to add to the time of the scenario and its timetables.
    HoursLater(f32),
    /// `scenario.time.current`: the scenario begins at the time of the player's clock.
    ClockTime(bool),
    /// `scenario.weather.temperature`: the temperature of the air, -15 to 45 degrees Celsius.
    Temperature(f32),
    /// `friction`: what the friction of the rails is multiplied by.
    Friction(f32),
    /// `latitude`: how far north the scenery lies, degrees.
    Latitude(f32),
    /// `pause yes`: the scenario waits for the player when it is loaded.
    Paused,
    /// `python.enabled no` and the like: the screens of the cabs do without it. A scenery can't switch it on.
    Without(Runtime),
    /// `weather.mode`: who describes the weather.
    WeatherMode(WeatherMode),
    /// `weather.preset`: the kind of weather of the mode `preset` by its name, or `random`.
    WeatherPreset(String),
    /// `weather.scenerymodel`: the weather a scenery describes is taken in full, its wind and its moisture too.
    FullWeather(bool),
    /// `physics.trackbuckling`: whether the rails buckle.
    Buckling(Buckling),
    /// One of [`RULES`], with its value: how hard the scenario is.
    Rule {
        /// The key, in small letters.
        key: String,
        /// The word after it.
        value: String,
    },
}

/// Who describes the weather. The mode `live` isn't for sceneries: the player has to agree to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeatherMode {
    /// The scenery.
    Scenery,
    /// `auto`: the climate of the place.
    Climate,
    /// `preset`: a kind of weather of the climate.
    Preset,
}

/// When the rails buckle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Buckling {
    /// Never.
    Off,
    /// Where the scenery says so.
    Scenery,
    /// In the heat too.
    Automatic,
}

/// The rules of the simulation a scenery may set, those which are switches or words. What their values mean is up to who runs it.
pub const RULES: [&str; 34] = [
    "ai.trainman",
    "ai.brakesetting.cw1",
    "ai.powerlessahead",
    "ai.signalscope",
    "crashdamage",
    "couplerphysics",
    "controlcoupling.enginecheck",
    "enabletraction",
    "livetraction",
    "physics.bufferstops",
    "physics.collisions",
    "physics.collisions.flank",
    "physics.collisions.road",
    "physics.collisions.road.junctions",
    "physics.collisions.road.yield",
    "physics.derailment",
    "physics.derailment.runthrough",
    "physics.derailment.trustlimits",
    "catenary.arcing",
    "driverfigure.followsdirection",
    "physics.snow",
    "physics.weather",
    "physics.weather.adhesion",
    "physics.weather.airdensity",
    "physics.weather.arcs",
    "physics.weather.brakes",
    "physics.weather.glaze",
    "physics.weather.pantographs",
    "physics.weather.rimehard",
    "physics.weather.rimesoft",
    "physics.weather.wetsnow",
    "physics.weather.wind",
    "physics.weather.wireshadows",
    "physics.weather.wirewind",
];

/// The rules which are numbers: how much the weather does to trains and wires.
pub const NUMBERS: [&str; 27] = [
    "physics.weather.arcbrightness",
    "physics.weather.brakeicecastiron",
    "physics.weather.brakeicecomposite",
    "physics.weather.brakeicedisc",
    "physics.weather.brakewetcastiron",
    "physics.weather.brakewetcomposite",
    "physics.weather.brakewetdisc",
    "physics.weather.breakglaze",
    "physics.weather.breakrimehard",
    "physics.weather.breakrimesoft",
    "physics.weather.breaktime",
    "physics.weather.breakwetsnow",
    "physics.weather.emulsion",
    "physics.weather.ice",
    "physics.weather.leaves",
    "physics.weather.leavesdry",
    "physics.weather.leaveswet",
    "physics.weather.minimum",
    "physics.weather.passrecovery",
    "physics.weather.sand",
    "physics.weather.snow",
    "physics.weather.trailingshare",
    "physics.weather.wet",
    "physics.weather.windyaw",
    "physics.weather.wirediameter",
    "physics.weather.wireicebreaks",
    "physics.weather.wiretension",
];

/// Whether a key is one of [`RULES`] or [`NUMBERS`].
fn is_rule(key: &str) -> bool {
    RULES.contains(&key) || NUMBERS.contains(&key)
}

/// The other keys a scenery may set.
pub const ALLOWED: [&str; 18] = [
    "joinduplicatedevents",
    "hiddenevents",
    "movelight",
    "scenario.date",
    "scenario.time.override",
    "scenario.time.offset",
    "scenario.time.current",
    "scenario.weather.temperature",
    "friction",
    "latitude",
    "pause",
    "python.enabled",
    "luascreens.enabled",
    "wasm.enabled",
    "weather.mode",
    "weather.preset",
    "weather.scenerymodel",
    "physics.trackbuckling",
];

/// Whether a scenery may set a key, which is in small letters.
fn is_allowed(key: &str) -> bool {
    ALLOWED.contains(&key) || is_rule(key)
}

/// The keys only `eu07.ini` sets in the original too, and how many words come after each: they would start programs, open
/// connections, write elsewhere or let scripts out of their sandbox.
pub const DANGEROUS: [(&str, usize); 16] = [
    ("execonexit", 1),
    ("screenshotsdir", 1),
    ("snapshotsdir", 1),
    ("extcam.cmd", 1),
    ("extcam.rec", 1),
    ("network.server", 2),
    ("network.client", 2),
    ("zmq.address", 1),
    ("motiontelemetry", 5),
    ("uart", 5),
    ("feedbackmode", 1),
    ("feedbackport", 1),
    ("lua.fulllibraries", 1),
    ("odometer.expiry", 1),
    ("test.noassets", 1),
    ("test.roadtraffic", 1),
];

/// Why a setting is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// It could do harm. The original refuses it as well.
    Dangerous,
    /// A scenery may switch it off, but not on.
    OnlyOff,
    /// It is for the player to choose, or no setting at all.
    NotForSceneries,
    /// What comes after it isn't a value it can have.
    Value,
}

/// A setting which is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    /// Its key, as written.
    pub key: String,
    /// The words after it.
    pub values: Vec<String>,
    /// Why.
    pub why: Refusal,
}

/// What a `config` block says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// The settings, in the order of the text. The last of a kind counts.
    pub settings: Vec<Setting>,
    /// What is left out.
    pub refused: Vec<Refused>,
}

/// The day of the year of a date written `DD.MM`, in a year of 365 days. `today` and `0` stand for the day of the player.
fn day_of(date: &str) -> Option<Day> {
    const LENGTHS: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if date.eq_ignore_ascii_case("today") || date == "0" {
        return Some(Day::Today);
    }
    let (day, month) = date.split_once('.')?;
    let (day, month) = (leading_i64(day)?.0, leading_i64(month)?.0);
    let index = usize::try_from(month.checked_sub(1)?).ok()?;
    let length = LENGTHS.get(index)?;
    if !(1..=*length).contains(&day) {
        return None;
    }
    let before: i64 = LENGTHS.iter().take(index).sum();
    u16::try_from(before + day).ok().map(Day::OfYear)
}

/// Hours written as a number, or as `h:mm`.
fn hours(text: &str) -> Option<f32> {
    const LAST_MINUTE: f64 = 24.0 * 1439.0 / 1440.0;
    let (hours, rest) = leading_f64(text)?;
    let minutes = rest.strip_prefix(':').and_then(leading_f64);
    let hours = hours + minutes.map_or(0.0, |(minutes, _)| minutes / 60.0);
    Some(hours.clamp(0.0, LAST_MINUTE) as f32)
}

/// As the original has it, which doesn't take `Yes` for one.
fn is_yes(text: &str) -> bool {
    matches!(text, "yes" | "true" | "1")
}

/// What the value of an allowed key means.
fn read_setting(key: &str, value: &str) -> Result<Option<Setting>, Refusal> {
    let number = || {
        leading_f64(value)
            .map(|(number, _)| number as f32)
            .ok_or(Refusal::Value)
    };
    let without = |runtime| match is_yes(value) {
        true => Err(Refusal::OnlyOff),
        false => Ok(Setting::Without(runtime)),
    };
    let setting = match key {
        "joinduplicatedevents" => Setting::JoinRepeatedEvents(is_yes(value)),
        // the other bits have no meaning any more
        "hiddenevents" => {
            Setting::EventsByTrackName(leading_i64(value).is_some_and(|(bits, _)| bits & 1 == 1))
        }
        "movelight" => match number()? as i32 {
            0 => Setting::Day(Day::Today),
            day @ 1..=366 => Setting::Day(Day::OfYear(day as u16)),
            _ => return Err(Refusal::Value),
        },
        "scenario.date" => Setting::Day(day_of(value).ok_or(Refusal::Value)?),
        "scenario.time.override" => Setting::StartHour(hours(value).ok_or(Refusal::Value)?),
        "scenario.time.offset" => Setting::HoursLater(number()?.clamp(-24.0, 24.0)),
        "scenario.time.current" => Setting::ClockTime(is_yes(value)),
        "scenario.weather.temperature" => Setting::Temperature(number()?.clamp(-15.0, 45.0)),
        "friction" => Setting::Friction(number()?.clamp(0.0, 10.0)),
        "latitude" => Setting::Latitude(number()?.clamp(-90.0, 90.0)),
        // "no" doesn't take it back
        "pause" => return Ok(is_yes(value).then_some(Setting::Paused)),
        "python.enabled" => without(Runtime::Python)?,
        "luascreens.enabled" => without(Runtime::Lua)?,
        "wasm.enabled" => without(Runtime::Wasm)?,
        "weather.mode" => Setting::WeatherMode(match value {
            "auto" => WeatherMode::Climate,
            "preset" => WeatherMode::Preset,
            // needs the network, and so the player's leave
            "live" => return Err(Refusal::NotForSceneries),
            // the words of the manual one are the player's: a scenery has a section of its own for them
            _ => WeatherMode::Scenery,
        }),
        "weather.preset" if !value.is_empty() => Setting::WeatherPreset(value.to_owned()),
        "weather.preset" => return Err(Refusal::Value),
        "weather.scenerymodel" => Setting::FullWeather(is_yes(value)),
        "physics.trackbuckling" => Setting::Buckling(match value {
            "off" | "no" => Buckling::Off,
            "auto" => Buckling::Automatic,
            _ => Buckling::Scenery,
        }),
        rule if is_rule(rule) => {
            if value.is_empty() {
                return Err(Refusal::Value);
            }
            Setting::Rule {
                key: rule.to_owned(),
                value: value.to_owned(),
            }
        }
        _ => return Err(Refusal::NotForSceneries),
    };
    Ok(Some(setting))
}

impl Config {
    /// Tells of what is left out.
    pub(crate) fn report(&self, input: &Input<'_>) {
        for Refused { key, values, why } in &self.refused {
            let key = shown(key);
            let message = match why {
                Refusal::Dangerous => {
                    input.warning(format!("a scenery may not set \"{key}\", it is left out"));
                    continue;
                }
                Refusal::OnlyOff => format!("a scenery can switch \"{key}\" off, but not on"),
                Refusal::Value => {
                    let value = shown(values.first().map_or("", String::as_str));
                    input.warning(format!("\"{value}\" isn't a value of \"{key}\", it is left out"));
                    continue;
                }
                Refusal::NotForSceneries => {
                    format!("\"{key}\" isn't a setting of a scenery, it is left out")
                }
            };
            input.info(message);
        }
    }

    /// Reads the words of an [`Item::Config`](crate::Item::Config).
    pub fn read(words: &[String]) -> Self {
        let mut config = Self::default();
        let mut words = words.iter().peekable();
        while let Some(written) = words.next() {
            let key = written.to_ascii_lowercase();
            if is_allowed(&key) {
                let value = words.next().map_or("", String::as_str);
                match read_setting(&key, value) {
                    Ok(setting) => config.settings.extend(setting),
                    Err(why) => config.refused.push(Refused {
                        key: written.clone(),
                        values: vec![value.to_owned()],
                        why,
                    }),
                }
                continue;
            }
            let dangerous = DANGEROUS.iter().find(|(known, _)| *known == key);
            let (why, count) = match dangerous {
                Some((_, count)) => (Refusal::Dangerous, *count),
                // one value is what most have
                None => (Refusal::NotForSceneries, 1),
            };
            let is_value = |word: &&String| !is_allowed(&word.to_ascii_lowercase());
            let values = std::iter::from_fn(|| words.next_if(is_value));
            config.refused.push(Refused {
                key: written.clone(),
                values: values.take(count).cloned().collect(),
                why,
            });
        }
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Config {
        let words: Vec<String> = text.split(' ').map(str::to_owned).collect();
        Config::read(&words)
    }

    #[test]
    fn what_sceneries_set() {
        let text = "movelight 204 scenario.weather.temperature 24 scenario.time.override 11:30";
        assert_eq!(
            read(text).settings,
            [
                Setting::Day(Day::OfYear(204)),
                Setting::Temperature(24.0),
                Setting::StartHour(11.5)
            ]
        );
        for (text, expected) in [
            ("hiddenevents 1", Setting::EventsByTrackName(true)),
            ("HiddenEvents 2", Setting::EventsByTrackName(false)),
            ("joinduplicatedevents yes", Setting::JoinRepeatedEvents(true)),
            ("joinduplicatedevents Yes", Setting::JoinRepeatedEvents(false)),
            ("joinduplicatedevents no", Setting::JoinRepeatedEvents(false)),
            ("movelight 0", Setting::Day(Day::Today)),
            ("scenario.date 01.03", Setting::Day(Day::OfYear(60))),
            ("scenario.date today", Setting::Day(Day::Today)),
            ("scenario.time.override 7.25", Setting::StartHour(7.25)),
            ("scenario.weather.temperature -40", Setting::Temperature(-15.0)),
            ("friction 0.5", Setting::Friction(0.5)),
            ("pause yes", Setting::Paused),
            ("pause true", Setting::Paused),
            ("pause 1", Setting::Paused),
            ("python.enabled no", Setting::Without(Runtime::Python)),
        ] {
            let config = read(text);
            assert_eq!(
                (config.settings, config.refused.len()),
                (vec![expected], 0),
                "{text}"
            );
        }
        assert_eq!(read("pause no"), Config::default());
        assert_eq!(Config::read(&[]), Config::default());
    }

    #[test]
    fn how_hard_a_scenario_is_and_its_weather_are_its_own() {
        for key in RULES.into_iter().chain(NUMBERS) {
            let expected = Setting::Rule {
                key: key.to_owned(),
                value: "no".to_owned(),
            };
            let config = read(&format!("{key} no friction 0.5"));
            assert_eq!(config.settings, [expected, Setting::Friction(0.5)]);
            assert!(config.refused.is_empty(), "{key}");
        }
        for (text, expected) in [
            ("weather.mode auto", Setting::WeatherMode(WeatherMode::Climate)),
            ("weather.preset storm", Setting::WeatherPreset("storm".into())),
            ("weather.scenerymodel yes", Setting::FullWeather(true)),
            (
                "physics.trackbuckling auto",
                Setting::Buckling(Buckling::Automatic),
            ),
            ("physics.trackbuckling no", Setting::Buckling(Buckling::Off)),
        ] {
            assert_eq!(read(text).settings, [expected], "{text}");
        }
        // it would go to the network without the player's leave
        assert_eq!(read("weather.mode live").refused[0].why, Refusal::NotForSceneries);
    }

    #[test]
    fn what_a_scenery_may_not_set() {
        let refused = |text: &str| {
            let config = read(text);
            assert_eq!(config.settings, [Setting::Friction(0.5)], "{text}");
            let refused = &config.refused[0];
            (refused.why, refused.values.join(" "))
        };
        // test_ini_only_settings.cpp: programs, folders, connections and sandboxes
        for key in [
            "execonexit",
            "extcam.cmd",
            "extcam.rec",
            "screenshotsdir",
            "snapshotsdir",
            "lua.fulllibraries",
            "odometer.expiry",
            "test.noassets",
        ] {
            let expected = (Refusal::Dangerous, "x".to_owned());
            assert_eq!(refused(&format!("{key} x friction 0.5")), expected);
        }
        let expected = (Refusal::Dangerous, "tcp 0.0.0.0:7424".to_owned());
        assert_eq!(refused("network.server tcp 0.0.0.0:7424 friction 0.5"), expected);
        for key in ["python.enabled", "luascreens.enabled", "wasm.enabled"] {
            assert_eq!(refused(&format!("{key} yes friction 0.5")).0, Refusal::OnlyOff);
        }
        for text in [
            "fullscreen yes friction 0.5",
            "joinduplicetedevents true friction 0.5",
            "gfx.shadows friction 0.5",
        ] {
            assert_eq!(refused(text).0, Refusal::NotForSceneries);
        }
        for text in ["scenario.date 31.02", "movelight 400", "scenario.date 5.13"] {
            assert_eq!(refused(&format!("{text} friction 0.5")).0, Refusal::Value);
        }
    }
}
