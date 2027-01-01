// SPDX-License-Identifier: MPL-2.0
//! The weather and the time as the renderer takes them.

use rsz_core::glam::DVec3;
use rsz_render::frame::{Fog, GroundFog, Gusts, Shelter, Weather};
use rsz_render::sky::{Aerosol, Moment, Place, Sky};

use crate::world::scene::WeatherScene;
use crate::world::weather::snow_cover;

/// The sun is drawn at whole steps of this many seconds: its tables are made again whenever it has moved, and it moves slowly.
const STEP: f64 = 10.0;

/// Behind the polar circles the air is that of the ice, degrees.
const POLAR: f64 = 66.5;

/// The time of the sky which stands still, as the original has it: half past ten, seconds.
const FIXED: f64 = 10.5 * 3600.0;

/// What the player says of the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// How high over the sea the scenery lies, metres.
    pub altitude: f32,
    /// What floats in it. None: by the place.
    pub kind: Option<Aerosol>,
}

impl Default for Air {
    fn default() -> Self {
        Self {
            altitude: Sky::default().altitude,
            kind: None,
        }
    }
}

/// The sky over a scene as the player wants it: through this air, and that of its time or always that of half past ten of its day.
pub fn sky_as(weather: &WeatherScene, fixed: bool, air: Air) -> Sky {
    let mut sky = sky(weather);
    sky.altitude = air.altitude;
    sky.aerosol = air.kind.unwrap_or(sky.aerosol);
    if fixed {
        sky.moment.hours = FIXED / 3600.0 - f64::from(weather.zone);
    }
    sky
}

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
        aerosol: if weather.place.y.abs() > POLAR {
            Aerosol::Polar
        } else {
            Aerosol::Rural
        },
        ..Sky::default()
    }
}

/// Gives the renderer the face of the moon and the light of the headlights, as far as the installation has them.
pub fn give_pictures(files: &rsz_vfs::Vfs, renderer: &mut rsz_render::Renderer) {
    let read = |name: &str| {
        let file = files.find(&format!("textures/fx/{name}.dds"))?;
        let options = rsz_texture::Options::default();
        let read = rsz_texture::thumbnail_file(&file.disk_path(), 1024, &options);
        read.inspect_err(|error| tracing::warn!("the picture of {name}: {error}"))
            .ok()
    };
    let (moon, headlights) = (read("moon"), read("headlights"));
    fn given(image: &rsz_texture::Image) -> rsz_render::lamps::Rgba<'_> {
        rsz_render::lamps::Rgba {
            width: image.width,
            height: image.height,
            texels: &image.rgba,
        }
    }
    renderer.set_light_pictures(moon.as_ref().map(given), headlights.as_ref().map(given));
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
    fn the_air_behind_the_polar_circle_is_clearer() {
        let at = |latitude| {
            sky(&WeatherScene {
                place: rsz_core::glam::DVec2::new(19.0, latitude),
                ..WeatherScene::default()
            })
            .aerosol
        };
        assert_eq!(
            (at(52.0), at(70.0), at(-80.0)),
            (Aerosol::Rural, Aerosol::Polar, Aerosol::Polar)
        );
    }

    #[test]
    fn the_light_of_the_morning_stays_when_the_player_wants_it() {
        let night = WeatherScene {
            seconds: 23.0 * 3600.0,
            ..WeatherScene::default()
        };
        let sun = |fixed| sky_as(&night, fixed, Air::default()).bodies().sun.elevation;
        assert!(
            sun(false) < 0.0 && sun(true) > 40.0,
            "{} {}",
            sun(false),
            sun(true)
        );
        let morning = WeatherScene {
            seconds: FIXED,
            ..night.clone()
        };
        assert_eq!(sky_as(&night, true, Air::default()).moment, sky(&morning).moment);
    }

    #[test]
    fn the_player_has_a_say_in_the_air() {
        let scene = WeatherScene::default();
        assert_eq!(sky_as(&scene, false, Air::default()), sky(&scene));
        let chosen = Air {
            altitude: 1500.0,
            kind: Some(Aerosol::Desert),
        };
        let made = sky_as(&scene, false, chosen);
        assert_eq!((made.altitude, made.aerosol), (1500.0, Aerosol::Desert));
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
