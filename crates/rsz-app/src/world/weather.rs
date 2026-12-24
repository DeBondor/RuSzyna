// SPDX-License-Identifier: MPL-2.0
//! The weather of a scenery: how it begins, and what the picture and the sound take from it.

use rsz_core::glam::DVec2;
use rsz_weather::{Choice, Command, Setup, Stations, World};

use crate::world::scene::WeatherScene;

/// Snow of this depth covers everything, metres.
const COVERED: f32 = 0.04;

/// Begins the weather of a loaded scenery ([`crate::content::Content::weather`]). What isn't understood of it is only told of in the
/// log.
pub fn begin_weather(setup: &Setup) -> World {
    let (mut weather, faults) = World::new(setup, Stations::builtin());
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
    }
}

/// How much of everything lies under snow of a depth, 0 to 1.
pub fn snow_cover(depth: f32) -> f32 {
    (depth / COVERED).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use rsz_weather::Kind;

    use super::*;

    #[test]
    fn every_kind_of_weather_can_be_begun_with() {
        for kind in [Kind::Precipitation, Kind::Fog, Kind::Storm, Kind::Fair] {
            let setup = Setup {
                choice: Choice::Preset(Some(kind)),
                ..Setup::default()
            };
            let scene = weather_scene(&begin_weather(&setup), 3);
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
    fn snow_covers_little_by_little() {
        assert_eq!(snow_cover(0.0), 0.0);
        assert_eq!(snow_cover(COVERED * 0.5), 0.5);
        assert_eq!(snow_cover(1.0), 1.0);
    }
}
