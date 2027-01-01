// SPDX-License-Identifier: MPL-2.0
//! The weather of a scenery: how it begins, and what the picture and the sound take from it.

use rsz_core::glam::{DVec2, Vec2};
use rsz_weather::snow::SnowCover;
use rsz_weather::{Choice, CloudLayer, Command, Setup, Stations, World};

use crate::world::scene::WeatherScene;

/// Snow of this depth covers everything, metres.
const COVERED: f32 = 0.04;

/// What only the picture takes from the weather: the clouds, and what lies on the ground.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AirScene {
    /// The layers of clouds, their heights over the ground of the weather.
    pub clouds: Vec<CloudLayer>,
    /// How far the wind has carried them, metres to the west and to the north.
    pub carried: DVec2,
    /// The wind up there, m/s.
    pub cloud_wind: Vec2,
    /// How far the wind at the ground has carried its field of gusts, metres to the west and to the north, 0 to 256.
    pub gusts: DVec2,
    /// Gives the clouds their shapes.
    pub seed: u32,
    /// How patchy the fog on the ground is, 0 to 1.
    pub patchiness: f32,
    /// The snow lying and the ice on the wires.
    pub snow: SnowCover,
    /// The film of water on surfaces in the open, 0 to 1.
    pub water: f32,
    /// Glaze and frost on them, 0 to 1.
    pub ice: f32,
    /// The dust of a dry spell on the tracks, 0 to 1.
    pub dirt: f32,
    /// Leaves on them, 0 to 1.
    pub leaves: f32,
    /// How high the sun stands, degrees.
    pub sun: f32,
    /// How light it is, 0 the darkest night, 1 a bright day.
    pub light: f32,
    /// Seconds since the weather began, for what goes on slowly.
    pub time: f64,
}

/// Begins the weather of a loaded scenery ([`crate::content::Content::weather`]). What isn't understood of it is only told of in the
/// log.
pub fn begin_weather(setup: &Setup, stations: &Stations) -> World {
    let (mut weather, faults) = World::new(setup, stations.clone());
    for fault in faults {
        tracing::warn!("the weather of the scenery: {fault:?}");
    }
    // in the words of a section `fog` and `precipitation` begin entries of their own, so as kinds of weather they are lost there
    if let Choice::Preset(kind) = &setup.choice
        && let Err(error) = weather.apply(&Command::Preset {
            kind: *kind,
            seconds: 0.0,
        })
    {
        tracing::warn!("the weather which was asked for: {error}");
    }
    weather
}

/// What is drawn and heard of a weather. `cuts` counts the times the clock jumped.
pub fn weather_scene(weather: &rsz_weather::World, cuts: u32) -> WeatherScene {
    let view = weather.view();
    let clock = weather.clock();
    let conditions = view.conditions;
    let observer = weather.observer();
    let snowing = view.falling.is_snow();
    let fog = conditions.groundfog_thickness > 0.0;
    WeatherScene {
        date: clock.date(),
        seconds: clock.seconds(),
        zone: clock.zone(),
        season: clock.season(),
        place: DVec2::new(observer.longitude, observer.latitude),
        overcast: weather.overcast(),
        temperature: view.temperature,
        visibility: conditions.visibility,
        ground_fog: fog.then_some((conditions.groundfog_thickness, conditions.groundfog_visibility)),
        ground: view.ground,
        rain: if snowing { 0.0 } else { view.intensity },
        snow: if snowing { view.intensity } else { 0.0 },
        wetness: view.surfaces.water.clamp(0.0, 1.0),
        snow_depth: view.snow.depth,
        wind: view.wind,
        wire_ice: rsz_weather::snow::IceKind::ALL.map(|kind| weather.snow().wire_ice_of(kind)),
        cuts,
        air: AirScene {
            clouds: conditions.clouds.clone(),
            carried: view.cloud_offset,
            cloud_wind: view.cloud_velocity,
            gusts: view.gusts,
            seed: conditions.seed,
            patchiness: conditions.fog_noise,
            snow: *view.snow,
            water: view.surfaces.water.clamp(0.0, 1.0),
            ice: view.surfaces.ice.clamp(0.0, 1.0),
            dirt: view.surfaces.dirt.clamp(0.0, 1.0),
            leaves: view.surfaces.leaves.clamp(0.0, 1.0),
            sun: view.sun.height,
            light: view.light.level,
            time: view.time,
        },
    }
}

/// How much of everything lies under snow of a depth, 0 to 1.
pub fn snow_cover(depth: f32) -> f32 {
    (depth / COVERED).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::DVec3;
    use rsz_weather::Kind;

    use super::*;

    #[test]
    fn every_kind_of_weather_can_be_begun_with() {
        for kind in [Kind::Precipitation, Kind::Fog, Kind::Storm, Kind::Fair] {
            let setup = Setup {
                choice: Choice::Preset(Some(kind)),
                ..Setup::default()
            };
            let scene = weather_scene(&begin_weather(&setup, &Stations::builtin()), 3);
            let falls = scene.rain + scene.snow > 0.1;
            assert_eq!(
                falls,
                matches!(kind, Kind::Precipitation | Kind::Storm),
                "{kind:?}"
            );
            assert_eq!(
                scene.visibility < 2000.0,
                kind == Kind::Fog,
                "{kind:?}: {}",
                scene.visibility
            );
            assert_eq!(scene.cuts, 3);
        }
    }

    #[test]
    fn the_picture_has_the_gusts_of_the_simulation() {
        let setup = Setup {
            choice: Choice::Preset(Some(Kind::Gale)),
            ..Setup::default()
        };
        let mut weather = begin_weather(&setup, &Stations::builtin());
        for _ in 0..200 {
            weather.advance(0.1);
        }
        let scene = weather_scene(&weather, 0);
        let speed = |x: f64, z: f64| {
            let felt = scene.wind_at(DVec3::new(x, 3.0, z));
            let blown = weather.wind().at(DVec2::new(x, z));
            assert!(felt.distance(blown) < 0.02 * blown.length(), "{felt} {blown}");
            felt.length()
        };
        let along: Vec<f32> = (0..16).map(|part| speed(f64::from(part) * 16.0, 90.0)).collect();
        let (least, most) = along.iter().fold((f32::MAX, 0.0_f32), |(least, most), speed| {
            (least.min(*speed), most.max(*speed))
        });
        assert!(most > least * 1.3, "a gust and a lull: {along:.1?}");
    }

    #[test]
    fn snow_covers_little_by_little() {
        assert_eq!(snow_cover(0.0), 0.0);
        assert_eq!(snow_cover(COVERED * 0.5), 0.5);
        assert_eq!(snow_cover(1.0), 1.0);
    }
}
