// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp
//! The weather in the middle of a change from one description to another.

use crate::conditions::{Conditions, Precipitation};
use crate::num::{exp, ln};

fn blend(from: f32, to: f32, t: f32) -> f32 {
    (to - from) * t + from
}

/// A direction on its way, the shorter way round.
fn blend_direction(from: f32, to: f32, t: f32) -> f32 {
    let mut turn = to - from;
    turn -= 360.0 * (turn / 360.0).round();
    from + turn * t
}

/// The weather a share `t` (0..1) of the way `from` the old one to the `target`.
pub fn mix(from: &Conditions, target: &Conditions, t: f32) -> Conditions {
    let mut mixed = target.clone();
    mixed.visibility = exp(blend(ln(from.visibility), ln(target.visibility), t));
    mixed.haze_height = blend(from.haze_height, target.haze_height, t);
    mixed.groundfog_thickness = blend(from.groundfog_thickness, target.groundfog_thickness, t);
    mixed.groundfog_visibility = exp(blend(
        ln(from.groundfog_visibility),
        ln(target.groundfog_visibility),
        t,
    ));
    mixed.fog_noise = blend(from.fog_noise, target.fog_noise, t);
    mixed.precipitation_intensity = blend(from.falling_intensity(), target.falling_intensity(), t);
    if mixed.precipitation == Precipitation::None && mixed.precipitation_intensity > 0.0 {
        mixed.precipitation = from.precipitation;
    }
    mix_wind(&mut mixed, from, target, t);
    mix_air(&mut mixed, from, target, t);
    mix_clouds(&mut mixed, from, target, t);
    mixed
}

/// The wind of the clouds, and the one at the ground when both sides describe it.
fn mix_wind(mixed: &mut Conditions, from: &Conditions, target: &Conditions, t: f32) {
    mixed.cloud_wind_speed = blend(from.cloud_wind_speed, target.cloud_wind_speed, t);
    mixed.cloud_wind_direction = blend_direction(from.cloud_wind_direction, target.cloud_wind_direction, t);
    if from.wind.described && target.wind.described {
        mixed.wind.speed = blend(from.wind.speed, target.wind.speed, t);
        mixed.wind.gust = blend(from.wind.gust, target.wind.gust, t);
        mixed.wind.direction = blend_direction(from.wind.direction, target.wind.direction, t);
    }
}

fn mix_air(mixed: &mut Conditions, from: &Conditions, target: &Conditions, t: f32) {
    if let Some(dew_point) = target.dew_point {
        mixed.dew_point = Some(blend(from.dew_point.unwrap_or(dew_point), dew_point, t));
    }
    if let Some(pressure) = target.pressure {
        mixed.pressure = Some(blend(from.pressure.unwrap_or(pressure), pressure, t));
    }
    if let (Some(lowest), Some(highest)) = (target.temperature_min, target.temperature_max) {
        let before = |end: Option<f32>, otherwise| end.or(from.temperature).unwrap_or(otherwise);
        mixed.temperature_min = Some(blend(before(from.temperature_min, lowest), lowest, t));
        mixed.temperature_max = Some(blend(before(from.temperature_max, highest), highest, t));
    }
}

/// The same layers change their sizes; different ones fade out and in.
fn mix_clouds(mixed: &mut Conditions, from: &Conditions, target: &Conditions, t: f32) {
    let same = from.clouds.len() == target.clouds.len()
        && from
            .clouds
            .iter()
            .zip(&target.clouds)
            .all(|(left, right)| left.genus == right.genus);
    if same {
        for (layer, from) in mixed.clouds.iter_mut().zip(&from.clouds) {
            layer.coverage = blend(from.coverage, layer.coverage, t);
            layer.base = blend(from.base, layer.base, t);
            layer.top = blend(from.top, layer.top, t);
            layer.density = blend(from.density, layer.density, t);
        }
    } else if t < 0.5 {
        mixed.clouds.clone_from(&from.clouds);
        for layer in &mut mixed.clouds {
            layer.coverage *= 1.0 - 2.0 * t;
        }
    } else {
        for layer in &mut mixed.clouds {
            layer.coverage *= 2.0 * t - 1.0;
        }
    }
    mixed.clouds.retain(|layer| layer.coverage > 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clouds::{CloudLayer, Genus};
    use crate::num::testing::{approx, approx_eps};

    #[test]
    fn a_change_goes_from_one_end_to_the_other() {
        let mut from = Conditions {
            visibility: 100.0,
            cloud_wind_direction: 350.0,
            ..Conditions::default()
        };
        from.clouds.push(CloudLayer::typical(Genus::Cumulus, 0.5, 1000.0));
        let mut to = Conditions {
            visibility: 10000.0,
            cloud_wind_direction: 30.0,
            ..Conditions::default()
        };
        to.clouds.push(CloudLayer::typical(Genus::Stratus, 1.0, 300.0));
        let half = mix(&from, &to, 0.5);
        // the visibility changes by shares, the direction the shorter way
        approx_eps(half.visibility.into(), 1000.0, 1e-4);
        approx(half.cloud_wind_direction, 370.0);
        assert!(half.clouds.is_empty());
        approx(mix(&from, &to, 0.25).clouds[0].coverage, 0.25);
        let end = mix(&from, &to, 1.0);
        assert_eq!(end.clouds, to.clouds);
        approx(end.visibility, 10000.0);
    }

    #[test]
    fn the_rain_goes_on_until_it_stops() {
        let from = Conditions {
            precipitation: Precipitation::Rain,
            precipitation_intensity: 0.8,
            ..Conditions::default()
        };
        let to = Conditions {
            precipitation: Precipitation::None,
            ..Conditions::default()
        };
        let half = mix(&from, &to, 0.5);
        assert_eq!(half.precipitation, Precipitation::Rain);
        approx(half.precipitation_intensity, 0.4);
        assert_eq!(mix(&from, &to, 1.0).precipitation, Precipitation::None);
    }
}
