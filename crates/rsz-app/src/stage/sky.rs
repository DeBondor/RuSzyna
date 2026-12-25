// SPDX-License-Identifier: MPL-2.0
//! The weather and the time as the renderer takes them.

use rsz_core::glam::DVec3;
use rsz_render::frame::{Fog, GroundFog, Gusts, Shelter, Weather};
use rsz_render::sky::{Moment, Place, Sky};

use crate::world::scene::WeatherScene;
use crate::world::weather::snow_cover;

/// The sun is drawn at whole steps of this many seconds: its tables are made again whenever it has moved, and it moves slowly.
const STEP: f64 = 10.0;

/// The sky over a scene.
pub fn sky(weather: &WeatherScene) -> Sky {
    let seconds = (weather.seconds / STEP).floor() * STEP;
    Sky {
        moment: Moment {
            year: weather.date.year,
            month: i32::from(weather.date.month),
            day: i32::from(weather.date.day),
            // before the beginning of the day is as good: the bodies go by a count of days
            hours: seconds / 3600.0 - f64::from(weather.zone),
        },
        place: Place {
            longitude: weather.place.x,
            latitude: weather.place.y,
        },
        temperature: weather.temperature.round(),
        overcast: (weather.overcast * 50.0).round() / 50.0,
        snow: weather.snow_depth > 0.02,
        ..Sky::default()
    }
}

/// How far one sees.
pub fn fog(weather: &WeatherScene) -> Fog {
    Fog {
        visibility: weather.visibility.max(5.0),
        ground: weather.ground_fog.map(|(thickness, visibility)| GroundFog {
            thickness,
            visibility: visibility.max(5.0),
        }),
        level: f64::from(weather.ground),
    }
}

/// What falls and lies, for who looks from `eye`.
pub fn weather<'a>(weather: &WeatherScene, eye: DVec3, dry: &'a [Shelter]) -> Weather<'a> {
    Weather {
        rain: weather.rain,
        snow: weather.snow,
        wetness: weather.wetness.max(weather.rain * 0.8),
        snow_cover: snow_cover(weather.snow_depth),
        wind: weather.wind,
        gusts: Some(Gusts {
            carried: weather.air.gusts.as_vec2(),
            here: weather.wind_at(eye),
        }),
        dry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_stands_in_the_south_at_noon() {
        let scene = WeatherScene {
            seconds: 12.7 * 3600.0,
            ..WeatherScene::default()
        };
        let sun = sky(&scene).bodies().sun;
        // z is the north; the clock of the summer is two hours ahead
        assert!(
            sun.direction.z < 0.0 && sun.direction.x.abs() < 0.15,
            "{}",
            sun.direction
        );
        assert!(sun.elevation > 55.0, "{}", sun.elevation);
    }

    #[test]
    fn the_sky_changes_in_steps() {
        let at = |seconds| {
            sky(&WeatherScene {
                seconds,
                ..WeatherScene::default()
            })
        };
        assert_eq!(at(40_001.0), at(40_009.0));
        assert_ne!(at(40_001.0), at(40_011.0));
    }
}
