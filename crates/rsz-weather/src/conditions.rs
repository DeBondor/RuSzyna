// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp, environment/weather.h
//! What the weather is like: the clouds, the haze and the fog, what falls, the wind, the moisture, the snow to lie. A scenery,
//! a report, a climate or the player describes it; the simulation keeps it and a renderer draws it.

use serde::{Deserialize, Serialize};

use crate::clouds::CloudLayer;
use crate::num::{clamp, max, min, unit};

/// The old fog (squared exponential of the distance over the range of the fog) thinned out a dark object to 5% at 1.7 ranges
/// and to a half at 0.83. The visibility is put where an exponential fog crosses the old one around a third.
const LEGACY_VISIBILITY_SCALE: f32 = 2.5;

/// How the description says what falls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Precipitation {
    /// Rain or snow by the temperature of the air.
    #[default]
    Automatic,
    /// Nothing falls.
    None,
    /// Rain, whatever the temperature (freezing below zero).
    Rain,
    /// Snow, whatever the temperature (wet above zero).
    Snow,
}

/// A place on the Earth, degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// To the north.
    pub latitude: f32,
    /// To the east.
    pub longitude: f32,
}

/// The wind at the ground a description gives.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroundWind {
    /// Whether the description gives it. Without it the simulation keeps its light changing wind.
    pub described: bool,
    /// Where it blows from \[degrees from the north, clockwise\].
    pub direction: f32,
    /// Its mean speed \[m/s\].
    pub speed: f32,
    /// The speed of its gusts \[m/s\]; 0: none given, they are taken as half as much again.
    pub gust: f32,
}

/// The snow a description lays on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyingSnow {
    /// Over open flat ground \[m\]; `None`: the description says nothing about the snow, which stays as it lies.
    pub depth: Option<f32>,
    /// How far the wind has worked it into drifts, 0..1.
    pub drift: f32,
    /// How loose it still is, 0..1.
    pub fresh: f32,
    /// The share of it lying on the tracks too, as before the first train cleared them, 0..1 (0: cleared). Negative: the snow
    /// on the tracks is left as it is.
    pub tracks: f32,
}

/// The weather described. All heights are above the ground reference.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Conditions {
    /// By their base, at most [`Conditions::MOST_LAYERS`].
    pub clouds: Vec<CloudLayer>,
    /// The meteorological optical range at the ground \[m\]: how far a dark object is still seen against the horizon (5%
    /// contrast).
    pub visibility: f32,
    /// The scale height of the haze \[m\]: its density falls e times every this many metres up.
    pub haze_height: f32,
    /// Fog lying on the ground (in the valleys below the reference too) \[m\]; 0: none.
    pub groundfog_thickness: f32,
    /// The visibility inside that fog \[m\].
    pub groundfog_visibility: f32,
    /// How patchy the fog is, 0..1.
    pub fog_noise: f32,
    /// What falls.
    pub precipitation: Precipitation,
    /// How hard it falls, 0..1.
    pub precipitation_intensity: f32,
    /// Where the wind at the height of the clouds blows from \[degrees from the north, clockwise\].
    pub cloud_wind_direction: f32,
    /// The speed of that wind \[m/s\].
    pub cloud_wind_speed: f32,
    /// The wind at the ground.
    pub wind: GroundWind,
    /// Changes the shapes of the clouds; 0: none given.
    pub seed: u32,
    /// The air temperature \[degrees C\], applied with the weather.
    pub temperature: Option<f32>,
    /// The lowest temperature of the day \[degrees C\]: with the highest one too the air follows the time of the day between
    /// them.
    pub temperature_min: Option<f32>,
    /// The highest temperature of the day \[degrees C\].
    pub temperature_max: Option<f32>,
    /// The dew point \[degrees C\]: the moisture of the air.
    pub dew_point: Option<f32>,
    /// The pressure of the air \[hPa\], where a report tells it; `None`: that of the standard atmosphere. Nothing of the
    /// weather goes by it, only the steam locomotives do.
    pub pressure: Option<f32>,
    /// Where the scenery lies, for the climate its weather is taken from.
    pub place: Option<Place>,
    /// The snow to lay on the ground.
    pub snow: LyingSnow,
}

impl Default for Conditions {
    fn default() -> Self {
        Self {
            clouds: Vec::new(),
            visibility: 10000.0,
            haze_height: 800.0,
            groundfog_thickness: 0.0,
            groundfog_visibility: 300.0,
            fog_noise: 0.3,
            precipitation: Precipitation::Automatic,
            precipitation_intensity: 0.0,
            cloud_wind_direction: 270.0,
            cloud_wind_speed: 8.0,
            wind: GroundWind {
                described: false,
                direction: 270.0,
                speed: 0.0,
                gust: 0.0,
            },
            seed: 0,
            temperature: None,
            temperature_min: None,
            temperature_max: None,
            dew_point: None,
            pressure: None,
            place: None,
            snow: LyingSnow {
                depth: None,
                drift: 0.5,
                fresh: 0.5,
                tracks: -1.0,
            },
        }
    }
}

/// The dew point and the pressure, as one value. Without a pressure `postcard` writes the very bytes of the dew point alone, as
/// an `Option`, so what was written before there was a pressure is still read, and a weather without one is written as ever.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Air {
    #[default]
    Untold,
    DewPoint(f32),
    Pressure(f32),
    Both {
        dew_point: f32,
        pressure: f32,
    },
}

/// [`Conditions`] in a file and on the wire: field by field the same, but for the [`Air`].
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Written {
    clouds: Vec<CloudLayer>,
    visibility: f32,
    haze_height: f32,
    groundfog_thickness: f32,
    groundfog_visibility: f32,
    fog_noise: f32,
    precipitation: Precipitation,
    precipitation_intensity: f32,
    cloud_wind_direction: f32,
    cloud_wind_speed: f32,
    wind: GroundWind,
    seed: u32,
    temperature: Option<f32>,
    temperature_min: Option<f32>,
    temperature_max: Option<f32>,
    air: Air,
    place: Option<Place>,
    snow: LyingSnow,
}

impl Default for Written {
    fn default() -> Self {
        Conditions::default().into()
    }
}

impl From<Conditions> for Written {
    fn from(of: Conditions) -> Self {
        Self {
            clouds: of.clouds,
            visibility: of.visibility,
            haze_height: of.haze_height,
            groundfog_thickness: of.groundfog_thickness,
            groundfog_visibility: of.groundfog_visibility,
            fog_noise: of.fog_noise,
            precipitation: of.precipitation,
            precipitation_intensity: of.precipitation_intensity,
            cloud_wind_direction: of.cloud_wind_direction,
            cloud_wind_speed: of.cloud_wind_speed,
            wind: of.wind,
            seed: of.seed,
            temperature: of.temperature,
            temperature_min: of.temperature_min,
            temperature_max: of.temperature_max,
            air: match (of.dew_point, of.pressure) {
                (None, None) => Air::Untold,
                (Some(dew_point), None) => Air::DewPoint(dew_point),
                (None, Some(pressure)) => Air::Pressure(pressure),
                (Some(dew_point), Some(pressure)) => Air::Both { dew_point, pressure },
            },
            place: of.place,
            snow: of.snow,
        }
    }
}

impl From<Written> for Conditions {
    fn from(of: Written) -> Self {
        let (dew_point, pressure) = match of.air {
            Air::Untold => (None, None),
            Air::DewPoint(dew_point) => (Some(dew_point), None),
            Air::Pressure(pressure) => (None, Some(pressure)),
            Air::Both { dew_point, pressure } => (Some(dew_point), Some(pressure)),
        };
        Self {
            clouds: of.clouds,
            visibility: of.visibility,
            haze_height: of.haze_height,
            groundfog_thickness: of.groundfog_thickness,
            groundfog_visibility: of.groundfog_visibility,
            fog_noise: of.fog_noise,
            precipitation: of.precipitation,
            precipitation_intensity: of.precipitation_intensity,
            cloud_wind_direction: of.cloud_wind_direction,
            cloud_wind_speed: of.cloud_wind_speed,
            wind: of.wind,
            seed: of.seed,
            temperature: of.temperature,
            temperature_min: of.temperature_min,
            temperature_max: of.temperature_max,
            dew_point,
            pressure,
            place: of.place,
            snow: of.snow,
        }
    }
}

/// A number which is one, else what stands in for it.
fn finite(value: &mut f32, otherwise: f32) {
    if !value.is_finite() {
        *value = otherwise;
    }
}

impl Conditions {
    /// The most layers of clouds a weather keeps.
    pub const MOST_LAYERS: usize = 4;
    /// The pressures the air at the ground has had \[hPa\], with some room; any other in a report is a mistake.
    pub const PRESSURES: std::ops::RangeInclusive<f32> = 850.0..=1100.0;

    /// The share of the sky the clouds hold back, 0..1, and the precipitation past it, up to 2: the overcast the rest of the
    /// simulation goes by.
    pub fn overcast(&self) -> f32 {
        if self.precipitation != Precipitation::None && self.precipitation_intensity > 0.0 {
            return 1.0 + unit(self.precipitation_intensity);
        }
        let mut clear = 1.0;
        for layer in &self.clouds {
            clear *= 1.0 - unit(layer.coverage * layer.genus.look().opacity * min(layer.density, 1.5));
        }
        unit(1.0 - clear)
    }

    /// How hard something falls, 0..1: nothing where the precipitation is off.
    pub fn falling_intensity(&self) -> f32 {
        if self.precipitation == Precipitation::None {
            0.0
        } else {
            self.precipitation_intensity
        }
    }

    /// Sets the wind at the ground, with the wind at the clouds going the same way half as fast again. `direction` is where
    /// it blows from \[degrees\], the speeds are in m/s.
    pub fn describe_wind(&mut self, direction: f32, speed: f32, gust: f32) {
        self.wind = GroundWind {
            described: true,
            direction,
            speed: max(speed, 0.0),
            gust: max(gust, 0.0),
        };
        self.cloud_wind_direction = direction;
        self.cloud_wind_speed = max(self.wind.speed * 1.5, 2.0);
    }

    /// Sets one temperature for the whole day \[degrees C\].
    pub fn set_temperature(&mut self, temperature: f32) {
        self.temperature = Some(temperature);
        self.temperature_min = None;
        self.temperature_max = None;
    }

    /// Sorts the layers by their base and keeps everything within its limits. Numbers which are none (they can only come from
    /// outside, not from the readers of this crate) become the ordinary ones.
    pub fn normalize(&mut self) {
        self.drop_nonsense();
        for layer in &mut self.clouds {
            layer.coverage = unit(layer.coverage);
            layer.base = clamp(layer.base, 0.0, 15000.0);
            layer.top = clamp(layer.top, layer.base + 50.0, 20000.0);
            layer.density = clamp(layer.density, 0.0, 4.0);
        }
        self.clouds.retain(|layer| layer.coverage > 0.0);
        if self.clouds.len() > Self::MOST_LAYERS {
            // the ones which cover the most are kept
            self.clouds
                .sort_by(|left, right| right.coverage.total_cmp(&left.coverage));
            self.clouds.truncate(Self::MOST_LAYERS);
        }
        self.clouds
            .sort_by(|left, right| left.base.total_cmp(&right.base));
        self.visibility = clamp(self.visibility, 10.0, 200_000.0);
        self.haze_height = clamp(self.haze_height, 10.0, 10000.0);
        self.groundfog_thickness = clamp(self.groundfog_thickness, 0.0, 2000.0);
        self.groundfog_visibility = clamp(self.groundfog_visibility, 10.0, 100_000.0);
        self.fog_noise = unit(self.fog_noise);
        self.precipitation_intensity = unit(self.precipitation_intensity);
        self.cloud_wind_direction = (self.cloud_wind_direction % 360.0 + 360.0) % 360.0;
        self.cloud_wind_speed = clamp(self.cloud_wind_speed, 0.0, 100.0);
    }

    /// Whether every number is one; what comes from another machine may hold any.
    pub(crate) fn is_sound(&self) -> bool {
        let mut mended = self.clone();
        mended.drop_nonsense();
        self.clouds.len() <= Self::MOST_LAYERS && mended == *self
    }

    fn drop_nonsense(&mut self) {
        let ordinary = Conditions::default();
        self.clouds.retain(|l| {
            [l.coverage, l.base, l.top, l.density]
                .iter()
                .all(|n| n.is_finite())
        });
        finite(&mut self.visibility, ordinary.visibility);
        finite(&mut self.haze_height, ordinary.haze_height);
        finite(&mut self.groundfog_thickness, ordinary.groundfog_thickness);
        finite(&mut self.groundfog_visibility, ordinary.groundfog_visibility);
        finite(&mut self.fog_noise, ordinary.fog_noise);
        finite(
            &mut self.precipitation_intensity,
            ordinary.precipitation_intensity,
        );
        finite(&mut self.cloud_wind_direction, ordinary.cloud_wind_direction);
        finite(&mut self.cloud_wind_speed, ordinary.cloud_wind_speed);
        finite(&mut self.wind.direction, ordinary.wind.direction);
        finite(&mut self.wind.speed, ordinary.wind.speed);
        finite(&mut self.wind.gust, ordinary.wind.gust);
        finite(&mut self.snow.drift, ordinary.snow.drift);
        finite(&mut self.snow.fresh, ordinary.snow.fresh);
        finite(&mut self.snow.tracks, ordinary.snow.tracks);
        for number in [
            &mut self.temperature,
            &mut self.temperature_min,
            &mut self.temperature_max,
            &mut self.dew_point,
            &mut self.snow.depth,
        ] {
            *number = number.filter(|n| n.is_finite());
        }
        self.pressure = self.pressure.filter(|p| Self::PRESSURES.contains(p));
        self.place = self
            .place
            .filter(|p| p.latitude.is_finite() && p.longitude.is_finite());
    }
}

/// The visibility \[m\] of the old range of the fog \[m\] (`atmo`), as the old fog thickened with the overcast.
pub fn visibility_from_fog_range(fog_range: f32, overcast: f32) -> f32 {
    let range = fog_range / max(1.0, overcast * 2.0);
    clamp(range * LEGACY_VISIBILITY_SCALE, 10.0, 200_000.0)
}

/// The old range of the fog \[m\] of a visibility \[m\]: the other way round.
pub fn fog_range_from_visibility(visibility: f32, overcast: f32) -> f32 {
    visibility / LEGACY_VISIBILITY_SCALE * max(1.0, overcast * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clouds::Genus;
    use crate::num::testing::approx;

    #[test]
    fn the_overcast_is_what_the_clouds_hold_back_or_what_falls() {
        let mut weather = Conditions::default();
        assert_eq!(weather.overcast(), 0.0);
        weather
            .clouds
            .push(CloudLayer::typical(Genus::Stratus, 1.0, 300.0));
        approx(weather.overcast(), 1.0);
        weather.precipitation_intensity = 0.4;
        approx(weather.overcast(), 1.4);
        weather.precipitation = Precipitation::None;
        approx(weather.overcast(), 1.0);
    }

    #[test]
    fn limits_are_kept_and_the_layers_go_by_their_height() {
        let mut weather = Conditions::default();
        for (coverage, base) in [
            (0.2, 9000.0),
            (0.9, 5000.0),
            (0.0, 100.0),
            (0.5, 300.0),
            (0.1, 700.0),
            (0.8, 1200.0),
        ] {
            weather
                .clouds
                .push(CloudLayer::typical(Genus::Cirrus, coverage, base));
        }
        weather.visibility = -4.0;
        weather.cloud_wind_direction = -90.0;
        weather.normalize();
        assert_eq!(
            weather.clouds.iter().map(|l| l.base).collect::<Vec<_>>(),
            [300.0, 1200.0, 5000.0, 9000.0]
        );
        approx(weather.visibility, 10.0);
        approx(weather.cloud_wind_direction, 270.0);
    }

    #[test]
    fn numbers_which_are_none_become_the_ordinary_ones() {
        let mut weather = Conditions {
            visibility: f32::NAN,
            cloud_wind_direction: f32::INFINITY,
            temperature: Some(f32::NAN),
            clouds: vec![CloudLayer::typical(Genus::Cumulus, f32::NAN, 300.0)],
            ..Conditions::default()
        };
        weather.normalize();
        assert_eq!(weather, Conditions::default());
    }

    #[test]
    fn the_old_fog_goes_there_and_back() {
        approx(visibility_from_fog_range(2000.0, 0.0), 5000.0);
        approx(visibility_from_fog_range(2000.0, 1.0), 2500.0);
        approx(fog_range_from_visibility(2500.0, 1.0), 2000.0);
    }

    #[test]
    fn a_weather_without_a_pressure_is_written_as_before() {
        let write = |weather: &Conditions| postcard::to_allocvec(weather).unwrap();
        // the default weather, byte for byte as the version before the pressure wrote it
        let mut before = vec![0];
        let floats = |bytes: &mut Vec<u8>, numbers: &[f32]| {
            numbers
                .iter()
                .for_each(|number| bytes.extend(number.to_le_bytes()));
        };
        floats(&mut before, &[10000.0, 800.0, 0.0, 300.0, 0.3]);
        before.push(0);
        floats(&mut before, &[0.0, 270.0, 8.0]);
        before.push(0);
        floats(&mut before, &[270.0, 0.0, 0.0]);
        before.extend([0, 0, 0, 0]);
        let mut dry = before.clone();
        // the dew point, the place, the snow
        for (bytes, dew_point) in [(&mut before, Some(-2.5_f32)), (&mut dry, None)] {
            bytes.extend(postcard::to_allocvec(&dew_point).unwrap());
            bytes.extend([0, 0]);
            floats(bytes, &[0.5, 0.5, -1.0]);
        }
        let mut weather = Conditions::default();
        assert_eq!(write(&weather), dry);
        weather.dew_point = Some(-2.5);
        assert_eq!(write(&weather), before);
        assert_eq!(postcard::from_bytes::<Conditions>(&before).unwrap(), weather);
    }

    #[test]
    fn a_pressure_comes_back() {
        for (dew_point, pressure) in [
            (None, None),
            (Some(3.0), None),
            (None, Some(991.0)),
            (Some(3.0), Some(1031.5)),
        ] {
            let weather = Conditions {
                dew_point,
                pressure,
                ..Conditions::default()
            };
            let bytes = postcard::to_allocvec(&weather).unwrap();
            assert_eq!(postcard::from_bytes::<Conditions>(&bytes).unwrap(), weather);
        }
        let mut weather = Conditions {
            pressure: Some(12.0),
            ..Conditions::default()
        };
        assert!(!weather.is_sound());
        weather.normalize();
        assert_eq!(weather.pressure, None);
    }
}
