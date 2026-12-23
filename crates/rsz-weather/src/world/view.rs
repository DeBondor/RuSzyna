// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationenvironment.cpp, vehicle/dynamic/weather.cpp, rendering/common/weatherstate.cpp
//! What others see of the weather: a vehicle, the events of a scenery, a renderer.

use rsz_core::glam::{DVec2, Vec2};
use rsz_dynamics::weather::{BrakeWeather, Railhead, air_density};

use super::World;
use crate::clock::Season;
use crate::conditions::Conditions;
use crate::metar;
use crate::num::min;
use crate::psychrometry::Falling;
use crate::sky::{Dome, Light, Moon, Sun};
use crate::snow::SnowCover;

/// The weather around a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around {
    /// The rain, 0..1.
    pub rain: f64,
    /// The snow around the running gear, falling or blown along the ground, 0..1.
    pub snow: f64,
    /// Of the air \[degrees C\].
    pub temperature: f64,
    /// The wind \[m/s\], x to the west and z to the north of where it blows to.
    pub wind: Vec2,
    /// The density of the air, a share of the one at 15 degrees.
    pub air_density: f64,
}

impl Around {
    /// The same inside a tunnel: no rain, no snow, no wind.
    pub fn in_tunnel(self) -> Self {
        Self {
            rain: 0.0,
            snow: 0.0,
            wind: Vec2::ZERO,
            ..self
        }
    }

    /// The same with the snow the wheels throw up from a track with so much of it on the heads of the rails \[m\].
    pub fn on_snow(self, depth: f64) -> Self {
        let lying = (depth / 0.05).clamp(0.0, 1.0);
        Self {
            snow: self.snow.max(lying),
            ..self
        }
    }

    /// The wind towards the front of a vehicle, and across it from either side \[m/s\]; `front` is the x and z of the
    /// direction of its front.
    pub fn along_and_across(&self, front: DVec2) -> (f64, f64) {
        let Some(front) = front.try_normalize() else {
            return (0.0, 0.0);
        };
        let wind = self.wind.as_dvec2();
        (wind.dot(front), (wind.x * front.y - wind.y * front.x).abs())
    }

    /// What the brakes take of it.
    pub fn brakes(&self) -> BrakeWeather {
        BrakeWeather {
            rain: self.rain,
            snow: self.snow,
            temperature: self.temperature,
        }
    }
}

/// The name of a weather, which the events and the sounds of a scenery go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SkyName {
    /// Up to a tenth of the sky clouded.
    Clear,
    /// Up to a half.
    Scattered,
    /// Up to nine tenths.
    Broken,
    /// More, but nothing falls.
    Overcast,
    /// Rain.
    Rain,
    /// Snow.
    Snow,
}

impl SkyName {
    /// The word of the files; the original writes a colon after it.
    pub fn name(self) -> &'static str {
        match self {
            SkyName::Clear => "clear",
            SkyName::Scattered => "scattered",
            SkyName::Broken => "broken",
            SkyName::Overcast => "overcast",
            SkyName::Rain => "rain",
            SkyName::Snow => "snow",
        }
    }
}

/// What the events and the scripts of a scenery are told.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    /// The name of the weather.
    pub sky: SkyName,
    /// The old overcast, 0 to 2.
    pub overcast: f32,
    /// The old range of the fog \[m\].
    pub fog_range: f32,
    /// Whether it is day: the sun is higher than 12 degrees below the horizon.
    pub day: bool,
    /// 0..=23.
    pub hour: u8,
    /// 0..=59.
    pub minute: u8,
    /// The season.
    pub season: Season,
    /// The number of the day in the year, 1 for 1 January.
    pub year_day: u16,
    /// The weather as a report; of one which is changing, the one it changes to.
    pub report: String,
}

/// What a renderer draws the weather from, at the moment itself: what moves is taken past the last step.
#[derive(Clone, Debug)]
pub struct View<'a> {
    /// The clouds, the haze, the fog, what is described of the rest. The heights are over [`View::ground`]. A visibility
    /// `v` \[m\] is an extinction of `3 / v` a metre (5% of the contrast left).
    pub conditions: &'a Conditions,
    /// The height the heights of the weather are counted from \[m\].
    pub ground: f32,
    /// How far the wind has carried the clouds \[m\], x to the west and z to the north, within 1 048 576. A layer with its
    /// base at `b` goes `1 + b / 8000` times as far.
    pub cloud_offset: DVec2,
    /// The wind the clouds go with \[m/s\].
    pub cloud_velocity: Vec2,
    /// The time since the start \[s\], for what changes its shape slowly.
    pub time: f64,
    /// What falls.
    pub falling: Falling,
    /// How hard, 0..1.
    pub intensity: f32,
    /// The temperature of the air \[degrees C\].
    pub temperature: f32,
    /// The wind at the ground \[m/s\].
    pub wind: Vec2,
    /// How far it has carried the field of gusts \[m\], 0 to 256: the argument of [`crate::wind::gust`] is a place less this.
    pub gusts: DVec2,
    /// The snow on the ground: its depth \[m\], how fresh, wet and drifted it is; the ice on the wires \[m\].
    pub snow: &'a SnowCover,
    /// The water, the ice and the leaves on the surfaces in the open, 0..1.
    pub surfaces: &'a Railhead,
    /// The sun of this very moment.
    pub sun: Sun,
    /// The moon of this very moment.
    pub moon: Moon,
    /// The light; its direction is that of this very moment.
    pub light: Light,
    /// The mean colours of the sky.
    pub dome: Dome,
}

impl World {
    /// The weather around a vehicle in the open.
    pub fn around(&self) -> Around {
        let intensity = f64::from(self.falling_intensity());
        let snowing = self.falling().is_snow();
        let temperature = f64::from(self.temperature());
        let blowing = f64::from(self.state.snow.blowing);
        Around {
            rain: if snowing { 0.0 } else { intensity },
            snow: if snowing { intensity.max(blowing) } else { blowing },
            temperature,
            wind: self.state.wind.vector(),
            air_density: air_density(temperature),
        }
    }

    /// The name of the weather.
    pub fn sky_name(&self) -> SkyName {
        match self.state.overcast {
            o if o <= 0.10 => SkyName::Clear,
            o if o <= 0.50 => SkyName::Scattered,
            o if o <= 0.90 => SkyName::Broken,
            o if o <= 1.00 => SkyName::Overcast,
            _ if self.falling().is_snow() => SkyName::Snow,
            _ => SkyName::Rain,
        }
    }

    /// Whether it is day for the events of a scenery.
    pub fn is_day(&self) -> bool {
        Sun::at(&self.state.clock, self.state.observer, self.temperature()).height > -12.0
    }

    /// The weather and the time as the events and the scripts of a scenery are told.
    pub fn told(&self) -> Told {
        let (hour, minute, _) = self.state.clock.time();
        Told {
            sky: self.sky_name(),
            overcast: self.state.overcast,
            fog_range: self.state.fog_range,
            day: self.is_day(),
            hour,
            minute,
            season: self.state.clock.season(),
            year_day: self.state.clock.year_day(),
            report: metar::write(&self.state.target, self.temperature()),
        }
    }

    /// What a renderer draws the weather from.
    pub fn view(&self) -> View<'_> {
        let state = &self.state;
        let past = state.pending.max(0.0);
        let mut clock = state.clock;
        clock.advance(past);
        let sun = Sun::at(&clock, state.observer, self.temperature());
        let moon = Moon::at(&clock, state.observer, self.temperature());
        let (mut light, dome) = *self.sky();
        light.direction = if light.moonlit {
            moon.direction
        } else {
            sun.direction
        };
        let cloud_velocity = self.cloud_velocity();
        View {
            conditions: &state.current,
            ground: state.ground,
            cloud_offset: state.cloud_offset + cloud_velocity.as_dvec2() * past,
            cloud_velocity,
            time: state.time + past,
            falling: self.falling(),
            intensity: self.falling_intensity(),
            temperature: self.temperature(),
            wind: state.wind.vector(),
            gusts: state.wind.carried_after(past),
            snow: &state.snow,
            surfaces: self.railhead(),
            sun,
            moon,
            light,
            dome,
        }
    }
}

impl View<'_> {
    /// How far one sees at the height of the ground \[m\]: the haze, or the fog lying on the ground where it is thicker.
    pub fn visibility(&self) -> f32 {
        let weather = self.conditions;
        if weather.groundfog_thickness > 0.0 {
            min(weather.visibility, weather.groundfog_visibility)
        } else {
            weather.visibility
        }
    }
}
