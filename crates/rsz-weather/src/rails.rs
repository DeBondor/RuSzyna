// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/railsurface.cpp, environment/railsurface.h
//! What lies on the heads of the rails and on the surfaces in the open: the water of the rain and the dew, the dirt of a dry
//! spell, which the first water turns into a paste, the ice (freezing rain, the water freezing on them, the frost) and the
//! leaves of the autumn.
//!
//! The adhesion which follows from it is in [`rsz_dynamics::weather::adhesion_factor`]. A tunnel keeps its rails dry and
//! clean.

use rsz_dynamics::weather::Railhead;
use serde::{Deserialize, Serialize};

use crate::num::{clamp, exp, max, min, unit};
use crate::surface::{HOUR, SurfaceWeather, approach, scaled, share, smoothstep, speed};

const MINUTE: f64 = 60.0;

/// The surface of the rails.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RailSurface {
    /// What lies on them, 0..1 each.
    pub state: Railhead,
    /// The rails go this many times faster than the time of the simulation (to see them dry and freeze).
    pub time_scale: f32,
}

impl Default for RailSurface {
    fn default() -> Self {
        Self {
            state: Railhead::default(),
            time_scale: 1.0,
        }
    }
}

/// How many leaves fall on a day of the year (1 is 1 January), 0..1: from the end of September, most from the middle of
/// October to the end of November, none past the middle of December.
pub fn leaf_season(year_day: u16) -> f32 {
    // days of a year which isn't a leap one: 20 September, 15 October, 20 November, 10 December
    let day = f32::from(year_day);
    smoothstep(263.0, 288.0, day) * (1.0 - smoothstep(324.0, 344.0, day))
}

/// How light the day is for the rails, 0..1, by the height of the sun \[degrees\]: dark at the end of the civil twilight,
/// full day a little over the horizon.
pub fn daylight(sun_height: f32) -> f32 {
    unit((sun_height + 6.0) / 16.0)
}

impl RailSurface {
    /// A step of `dt` seconds in the weather given: `daylight` 0 at night to 1 in the day, `leaves` how many leaves fall now,
    /// 0..2.
    pub fn step(&mut self, dt: f64, weather: &SurfaceWeather, daylight: f32, leaves: f32) {
        if let Some(dt) = scaled(dt, self.time_scale) {
            advance(&mut self.state, dt, weather, daylight, leaves);
        }
    }

    /// The rails as the weather made them over the hours before the start, without the time it takes: a day of the same
    /// weather in steps of ten minutes, long enough for each part to come to what the weather keeps it at.
    pub fn settle(&mut self, weather: &SurfaceWeather, daylight: f32, leaves: f32) {
        for _ in 0..144 {
            advance(&mut self.state, 10.0 * MINUTE, weather, daylight, leaves);
        }
    }
}

fn advance(rail: &mut Railhead, dt: f64, weather: &SurfaceWeather, daylight: f32, leaves: f32) {
    let rain = unit(weather.rainfall);
    let wind = speed(weather.wind);
    water(rail, dt, weather, unit(daylight));
    ice(rail, dt, weather);
    // the dirt of a dry spell builds up over a day; the rain washes it off, a drizzle slowly
    if rail.water < 0.05 {
        rail.dirt = approach(rail.dirt, 1.0, dt, 24.0 * HOUR);
    }
    if rain > 0.0 {
        rail.dirt = approach(
            rail.dirt,
            0.0,
            dt,
            15.0 * MINUTE / (f64::from(rain * rain) + 0.02),
        );
    }
    // the leaves fall in the autumn, sooner in a wind, and rot away out of it
    let leaves = clamp(leaves, 0.0, 2.0);
    if leaves > 0.0 {
        let time = 6.0 * HOUR / (1.0 + f64::from(wind) / 8.0) / f64::from(max(leaves, 0.25));
        rail.leaves = approach(rail.leaves, min(leaves, 1.0), dt, time);
    } else {
        rail.leaves = approach(rail.leaves, 0.0, dt, 48.0 * HOUR);
    }
    for part in [&mut rail.water, &mut rail.ice, &mut rail.dirt, &mut rail.leaves] {
        *part = unit(*part);
    }
}

/// The rain wets the rails in a minute or two, the wet snow melting on them a little; the dew comes on a calm humid night,
/// when the steel gets colder than the air.
fn water(rail: &mut Railhead, dt: f64, weather: &SurfaceWeather, sunlight: f32) {
    let temperature = weather.temperature;
    let rain = unit(weather.rainfall);
    let snowfall = unit(weather.snowfall);
    let humidity = unit(weather.humidity);
    let wind = speed(weather.wind);
    let mut wetting = 0.0;
    if rain > 0.0 && temperature > -0.5 {
        wetting = min(1.0, 0.3 + rain);
    }
    if snowfall > 0.0 && temperature > 0.5 {
        wetting = max(wetting, 0.5 * snowfall);
    }
    let dew = if temperature > 0.0 {
        0.25 * smoothstep(0.93, 1.0, humidity)
            * (1.0 - smoothstep(0.1, 0.4, sunlight))
            * (1.0 - smoothstep(1.0, 4.0, wind))
    } else {
        0.0
    };
    let target = max(wetting, dew);
    let time = if rail.water < target {
        if wetting > dew {
            2.0 * MINUTE / (0.2 + f64::from(rain))
        } else {
            0.5 * HOUR
        }
    } else {
        // the steel dries in half an hour: faster in dry air, in the wind, in the sun and the warmth
        let evaporation = (0.2 + 2.0 * (1.0 - humidity))
            * (1.0 + wind / 4.0)
            * (0.5 + sunlight)
            * clamp(exp(temperature / 15.0), 0.3, 3.0);
        0.5 * HOUR / f64::from(max(evaporation, 0.05))
    };
    rail.water = approach(rail.water, target, dt, time);
}

/// The water freezing on the rail, the freezing rain, the frost of a humid or foggy air in a frost.
fn ice(rail: &mut Railhead, dt: f64, weather: &SurfaceWeather) {
    let temperature = weather.temperature;
    let rain = unit(weather.rainfall);
    if temperature < -0.5 {
        let frozen = rail.water * share(dt / (10.0 * MINUTE / (1.0 + f64::from(-temperature))));
        rail.water -= frozen;
        rail.ice = min(1.0, rail.ice + frozen);
    }
    if rain > 0.0 && temperature <= 0.0 {
        rail.ice = approach(rail.ice, 1.0, dt, 5.0 * MINUTE / (0.2 + f64::from(rain)));
    }
    let moist = max(weather.fog, smoothstep(0.95, 1.0, unit(weather.humidity)));
    if temperature < 0.0 && moist > 0.0 {
        rail.ice = max(rail.ice, approach(rail.ice, 0.3 * moist, dt, 3.0 * HOUR));
    }
    if temperature > 0.5 {
        let time = 15.0 * MINUTE / (f64::from(temperature) * (1.0 + 3.0 * f64::from(rain)));
        rail.ice = approach(rail.ice, 0.0, dt, time);
    }
}

#[cfg(test)]
mod tests;
