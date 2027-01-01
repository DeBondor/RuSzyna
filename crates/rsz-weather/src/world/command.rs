// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp, widgets/weatherpanel.cpp
//! What changes the weather: the panel of the player, an event of the scenery, the live weather, a server.

use serde::{Deserialize, Serialize};

use super::World;
use super::snapshot::Change;
use crate::climate::{self, Kind};
use crate::clock::{Clock, Date};
use crate::conditions::Conditions;
use crate::num::clamp;
use crate::section::{self, Fault, Surroundings};
use crate::surface::speed;

/// The longest text of a weather taken \[bytes\].
const LONGEST_TEXT: usize = 8192;
/// The longest change of the weather \[s\]: a week.
const LONGEST_CHANGE: f32 = 7.0 * 86400.0;

/// A change of the weather. The same commands between the same steps make the same weather on every machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Another weather.
    Weather {
        /// The weather. What [`Conditions::snow`] says is laid at once; a [`Conditions::temperature`] holds at once.
        conditions: Conditions,
        /// How long the change takes \[s\]; 0: at once.
        seconds: f32,
        /// Whether the place of the scenery stays the one it was, whatever `conditions` say.
        keep_place: bool,
    },
    /// A report of an airport, or entries of a weather section, over the weather there is.
    Text {
        /// The text.
        text: String,
        /// How long the change takes \[s\], where the text has no `transition` entry.
        seconds: f32,
    },
    /// The weather the place has in this month.
    Preset {
        /// Its kind; `None`: one drawn as often as each comes.
        kind: Option<Kind>,
        /// How long the change takes \[s\].
        seconds: f32,
    },
    /// The old overcast: 0 a clear sky, 1 an overcast one, to 2 the harder rain or snow. The clouds follow it.
    Overcast(f32),
    /// The old range of the fog \[m\], 10 to 25 000. The haze follows it.
    FogRange(f32),
    /// The temperature of the air \[degrees C\], held from now on.
    Temperature(f32),
    /// The snow lying from now on, with drifts made by the wind blowing now.
    Snow {
        /// Over open flat ground \[m\].
        depth: f32,
        /// How far the wind has worked it into drifts, 0..1.
        drift: f32,
        /// How loose it still is, 0..1.
        fresh: f32,
        /// The share of it lying on the tracks too, 0..1. Negative: the snow on the tracks is left as it is.
        tracks: f32,
    },
    /// The snow, the ice and the rails go this many times faster than the simulation, 0..600.
    SnowSpeed(f32),
    /// Another date and time.
    Clock {
        /// The date.
        date: Date,
        /// The local time \[s since midnight\].
        seconds: f64,
    },
    /// Whether reports are taken with their wind and dew point and the light goes by the described weather
    /// ([`super::Setup::full`]).
    Full(bool),
    /// What the settings of the physics let the weather do.
    Physics {
        /// How many leaves fall in the autumn, 0..2.
        leaves: f32,
        /// The kinds of ice the wires get, in the order of [`crate::snow::IceKind::ALL`].
        wire_ice: [bool; 4],
    },
    /// One of the things lying on the heads of the rails in the open, from now on; the weather goes on from there.
    Railhead {
        /// Which of them.
        part: RailPart,
        /// How much of it, 0..1.
        share: f32,
    },
}

/// What lies on the head of a rail, see [`World::railhead`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RailPart {
    /// Of the rain and the dew.
    Water,
    /// Of a dry spell.
    Dirt,
    /// Glaze and frost.
    Ice,
    /// Crushed ones.
    Leaves,
}

/// Why a command changed nothing.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The text isn't a report nor entries of a weather section.
    #[error("neither a weather report nor entries of a weather section")]
    NotUnderstood,
    /// The text is too long.
    #[error("the text of the weather has {0} bytes, expected at most {LONGEST_TEXT}")]
    TooLong(usize),
    /// A number is none.
    #[error("a number of the weather is not a number")]
    NoNumber,
    /// There is no such day.
    #[error("the calendar has no {0:?}")]
    NoSuchDay(Date),
}

fn number(value: f32) -> Result<f32, CommandError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(CommandError::NoNumber)
    }
}

impl World {
    /// Carries a command out. The words of a text which were passed over come back; on an error nothing has changed.
    ///
    /// The events of a scenery change the weather by its memory cells: the clouds are [`Command::Overcast`], the visibility
    /// [`Command::FogRange`], the report [`Command::Text`].
    pub fn apply(&mut self, command: &Command) -> Result<Vec<Fault>, CommandError> {
        let mut faults = Vec::new();
        match command {
            Command::Weather {
                conditions,
                seconds,
                keep_place,
            } => {
                let mut conditions = conditions.clone();
                if *keep_place {
                    conditions.place = self.state.target.place;
                }
                self.change_to(conditions, *seconds);
            }
            Command::Text { text, seconds } => faults = self.read_text(text, *seconds)?,
            Command::Preset { kind, seconds } => {
                let mut conditions = self.of_climate(*kind);
                conditions.place = self.state.target.place;
                self.change_to(conditions, *seconds);
            }
            Command::Overcast(overcast) => self.set_overcast(clamp(number(*overcast)?, 0.0, 2.0)),
            Command::FogRange(range) => self.set_fog_range(clamp(number(*range)?, 10.0, 25000.0)),
            Command::Temperature(temperature) => {
                let temperature = clamp(number(*temperature)?, -90.0, 60.0);
                self.state.target.set_temperature(temperature);
                self.state.current.set_temperature(temperature);
                if let Some(change) = &mut self.state.change {
                    change.from.set_temperature(temperature);
                }
                self.state.temperature = temperature;
            }
            Command::Snow {
                depth,
                drift,
                fresh,
                tracks,
            } => {
                let numbers = [
                    number(*depth)?,
                    number(*drift)?,
                    number(*fresh)?,
                    number(*tracks)?,
                ];
                self.set_snow(numbers);
            }
            Command::SnowSpeed(scale) => self.state.snow.time_scale = clamp(number(*scale)?, 0.0, 600.0),
            Command::Clock { date, seconds } => {
                if !seconds.is_finite() {
                    return Err(CommandError::NoNumber);
                }
                let date =
                    Date::new(date.year, date.month, date.day).ok_or(CommandError::NoSuchDay(*date))?;
                self.state.clock = Clock::new(date, *seconds);
            }
            Command::Full(full) => self.state.full = *full,
            Command::Physics { leaves, wire_ice } => {
                self.state.leaves = clamp(number(*leaves)?, 0.0, 2.0);
                self.state.snow.wire_ice_kinds = *wire_ice;
            }
            Command::Railhead { part, share } => {
                let share = clamp(number(*share)?, 0.0, 1.0);
                let rail = &mut self.state.rails.state;
                *match part {
                    RailPart::Water => &mut rail.water,
                    RailPart::Dirt => &mut rail.dirt,
                    RailPart::Ice => &mut rail.ice,
                    RailPart::Leaves => &mut rail.leaves,
                } = share;
            }
        }
        // seen at once, also while the simulation stands
        self.refresh_sky();
        Ok(faults)
    }

    pub(super) fn surroundings(&mut self) -> Surroundings<'_> {
        Surroundings {
            temperature: self.temperature(),
            month: self.state.clock.date().month,
            place: self.state.place,
            stations: &self.stations,
            full: self.state.full,
            draws: &mut self.state.draws,
        }
    }

    pub(super) fn read_text(&mut self, text: &str, seconds: f32) -> Result<Vec<Fault>, CommandError> {
        if text.len() > LONGEST_TEXT {
            return Err(CommandError::TooLong(text.len()));
        }
        let mut conditions = self.state.target.clone();
        let extras = section::read_text(text, &mut self.surroundings(), &mut conditions)
            .ok_or(CommandError::NotUnderstood)?;
        self.change_to(conditions, extras.transition.unwrap_or(seconds));
        Ok(extras.faults)
    }

    fn of_climate(&mut self, kind: Option<Kind>) -> Conditions {
        let seed = self.state.draws.range(1.0, 1_000_000.0) as u32;
        let station = self.stations.at(self.place());
        let month = self.state.clock.date().month;
        let drawn = || climate::pick(station, month, (seed % 9973) as f32 / 9973.0);
        climate::make(station, month, kind.unwrap_or_else(drawn), seed)
    }

    /// Changes the weather to another one within some seconds.
    pub(super) fn change_to(&mut self, conditions: Conditions, seconds: f32) {
        let state = &mut self.state;
        state.target = conditions;
        state.target.normalize();
        state.temperature = state.target.temperature.unwrap_or(state.temperature);
        (state.described_clouds, state.described_fog) = (true, true);
        let seconds = if seconds.is_finite() {
            clamp(seconds, 0.0, LONGEST_CHANGE)
        } else {
            0.0
        };
        state.change = if seconds > 0.0 {
            Some(Change {
                from: state.current.clone(),
                seconds,
                done: 0.0,
            })
        } else {
            state.current.clone_from(&state.target);
            None
        };
        self.lay_snow();
        self.write_back();
    }

    /// Lays the snow a weather comes with, once; a later change of the weather keeps the snow as it lies then.
    pub(super) fn lay_snow(&mut self) {
        let Some(depth) = self.state.target.snow.depth.take() else {
            return;
        };
        self.state.current.snow.depth = None;
        let wind = self.ground_wind();
        let snow = self.state.target.snow;
        self.state
            .snow
            .set(depth, snow.drift, wind, snow.fresh, snow.tracks);
    }

    fn set_snow(&mut self, [depth, drift, fresh, tracks]: [f32; 4]) {
        let wind = self.ground_wind();
        let made_by = if speed(wind) > 0.5 {
            wind
        } else {
            self.state.snow.drift_wind
        };
        self.state.snow.set(depth, drift, made_by, fresh, tracks);
    }

    /// The old overcast, set by an event or a slider. Changes too small to see keep the description.
    pub(super) fn set_overcast(&mut self, overcast: f32) {
        let changed = (overcast - self.state.overcast).abs() > 1e-3;
        self.state.overcast = overcast;
        if changed {
            self.follow_overcast();
            let state = &mut self.state;
            state.current.clouds.clone_from(&state.target.clouds);
            state.current.precipitation = state.target.precipitation;
            state.current.precipitation_intensity = state.target.precipitation_intensity;
            self.change_from_here();
            // the old fog thickened with the overcast, so it is followed with every change of either
            if !self.state.described_fog {
                self.fog_range_changed();
            }
        }
        self.write_back();
    }

    pub(super) fn set_fog_range(&mut self, range: f32) {
        let changed = (range - self.state.fog_range).abs() > 0.5;
        self.state.fog_range = range;
        if changed {
            self.fog_range_changed();
        }
        self.write_back();
    }

    fn fog_range_changed(&mut self) {
        self.follow_fog_range();
        let state = &mut self.state;
        state.current.visibility = state.target.visibility;
        state.current.groundfog_thickness = state.target.groundfog_thickness;
        state.current.haze_height = state.target.haze_height;
        self.change_from_here();
    }

    /// A change on the way starts again from the weather of now, in the time it has left.
    fn change_from_here(&mut self) {
        if let Some(change) = &mut self.state.change {
            change.from.clone_from(&self.state.current);
        }
    }
}
