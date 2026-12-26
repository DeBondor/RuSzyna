// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/skylight.cpp,
// simulation/simulationenvironment.cpp, shaders/ogl46/atmosphere_common.glsl, shaders/ogl46/fog_horizon.comp
//! What the sky gives to the scene: the sun or the moon as the key light, the light from all sides, the colour of the fog.
//!
//! All light is in the units of MaSzyna: a white matt surface under an even light of 1 from all sides shows 1.

use std::f32::consts::PI;

use glam::Vec3;

use super::atmosphere::{ClearSky, harmonics};
use super::bodies::Bodies;
use super::{desaturate, luminance};

/// Makes the sky as bright as the one of the old game on a clear day.
const SKY_SCALE: f32 = 16.0;
const AMBIENT_SCALE: f32 = 44.0;
const SUN_SCALE: f32 = 1.45;
/// Below this average radiance (the sun about 6 degrees high) the brightness goes as its fourth root: the light falls by eight
/// orders of magnitude from the day to the night, and the eye gets used to most of that.
const ADAPTATION_START: f32 = 0.015;
const ADAPTATION: f32 = 0.25;
/// How far the eye used to the dark evens out the sky itself, 0 to 1, and by which power of ten the light has to be below
/// [`ADAPTATION_START`] for that. The original brightens the whole sky of a night and leaves its contrast: the last glow of a June night,
/// a hundred times brighter than the sky over it and yet hardly seen, then shone like a sunset.
const EVENING_OUT: f32 = 0.55;
const EVENED_AT: f32 = 3.5;
/// Light of the full moon against the sun.
const MOON_TO_SUN: f32 = 2.5e-6;
const MOON_SKY: Vec3 = Vec3::new(0.50 / 0.6869, 0.74 / 0.6869, 1.0 / 0.6869);
const MOONLIGHT: Vec3 = Vec3::new(0.84, 0.91, 1.0);
/// Radiance of a moonless sky: airglow and starlight.
const NIGHT_RADIANCE: f32 = 1.3e-9;
const NIGHT_SKY: Vec3 = Vec3::new(0.55 / 0.7043, 0.72 / 0.7043, 1.0 / 0.7043);
/// Average of the brightening of the night sky towards the horizon.
const NIGHT_HORIZON_GAIN: f32 = 1.917;
/// Irradiance over pi of the bands of the harmonics.
const BANDS: [f32; 9] = [1.0, 2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 0.25, 0.25, 0.25, 0.25, 0.25];
/// How grey the light in the shade is made on a clear day. The original leaves it the pure blue of the air, which the contrast of
/// the tone curve then deepens; real shade gets light from everything around it too.
const SHADE_GREYNESS: f32 = 0.4;
/// Average radiance of the clear sky, log10, by the elevation of the sun: every 2 degrees from -20 to 20.
const AVERAGE: [f32; 21] = [
    -10.27, -9.69, -8.84, -7.93, -6.91, -6.13, -5.18, -4.45, -3.55, -2.92, -2.39, -2.10, -1.93, -1.83, -1.76,
    -1.71, -1.68, -1.66, -1.64, -1.62, -1.60,
];
/// The same, above 20 degrees.
const AVERAGE_HIGH: [(f32, f32); 5] = [
    (20.0, -1.60),
    (30.0, -1.55),
    (45.0, -1.51),
    (60.0, -1.49),
    (90.0, -1.47),
];

/// Number of colours of the horizon around the sky, from the sun to the side away from it.
pub const HORIZON_SAMPLES: usize = 16;

/// The light of a moment.
#[derive(Clone, Debug)]
pub struct SkyLight {
    /// Towards the sun, or towards the moon when that is the brighter one.
    pub key_direction: Vec3,
    /// Its light.
    pub key_colour: Vec3,
    /// Whether the key light is the moon.
    pub moonlit: bool,
    /// The light from all sides.
    pub ambient: Vec3,
    /// How that light changes with the direction: the bands 1 and 2, already as irradiance over pi. The first is 0.
    pub directional: [Vec3; 9],
    /// Turns the radiance of [`ClearSky`] to what is drawn, with the white balance.
    pub sky_scale: Vec3,
    /// The moonless night sky at the zenith, as drawn.
    pub night: Vec3,
    /// Average brightness of the sky the moon lights, as drawn.
    pub moonlit_sky: f32,
    /// Average brightness of the sky, as drawn.
    pub sky_brightness: f32,
    /// Colour of the disc of the sun, its brightest channel 1. Black when it is down.
    pub sun_disc: Vec3,
    /// The colour of far things in the haze, by the angle from the sun, from 0 to half a turn.
    pub horizon: [Vec3; HORIZON_SAMPLES],
    /// How bright the scene is: about 1.25 at noon, 0.1 in the night. Lamps which shine only in the dark go by it.
    pub luminance: f32,
    /// The power the contrast of the sky is raised to less 1, and 1 over its average: see [`SkyLight::softened`].
    softness: (f32, f32),
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Average radiance of the clear sky with a sun of irradiance 1 the given degrees high.
pub fn average_radiance(elevation: f32) -> f32 {
    let exponent = if elevation < -20.0 {
        AVERAGE[0] - 0.29 * (-20.0 - elevation)
    } else if elevation < 20.0 {
        let position = (elevation + 20.0) / 2.0;
        let index = (position as usize).min(19);
        AVERAGE[index] + (AVERAGE[index + 1] - AVERAGE[index]) * (position - index as f32)
    } else {
        let high = AVERAGE_HIGH.windows(2).find(|pair| elevation <= pair[1].0);
        high.map_or(AVERAGE_HIGH[4].1, |pair| {
            pair[0].1 + (pair[1].1 - pair[0].1) * (elevation - pair[0].0) / (pair[1].0 - pair[0].0)
        })
    };
    10_f32.powf(exponent)
}

fn drawn_brightness(radiance: f32) -> f32 {
    if radiance >= ADAPTATION_START {
        radiance
    } else {
        ADAPTATION_START * (radiance.max(1e-30) / ADAPTATION_START).powf(ADAPTATION)
    }
}

impl SkyLight {
    /// The light under `clear` with the given cover of clouds, 0 to 1; over 1, up to 2, something falls from them.
    pub fn new(clear: &ClearSky, bodies: &Bodies, overcast: f32) -> Self {
        let covered = overcast.clamp(0.0, 1.0);
        let falling = (overcast - 1.0).clamp(0.0, 1.0);
        let greyness = 0.95 * covered;
        // what falls takes more of the light away: a blizzard is dark, a drizzle hardly
        let share = 1.0 - 0.4 * falling;

        let white = 1.0 / clear.zenith_transmittance.max(Vec3::splat(1e-3));
        let white = white / luminance(white).max(1e-4);

        let moon = &bodies.moon;
        let moon_up = smoothstep(-3.0, 3.0, moon.elevation);
        let moon_radiance =
            average_radiance(moon.elevation.max(0.0)) * MOON_TO_SUN * moon.brightness * moon_up;
        let total = luminance(clear.average * white) + moon_radiance + NIGHT_RADIANCE;
        let sky_brightness = SKY_SCALE * drawn_brightness(total);
        let sky_scale = sky_brightness / total;
        // the land gets used to the dark as the sky does
        let gain = sky_scale / SKY_SCALE;

        let sun_share = 1.0 - 0.95 * covered;
        let sunlight = clear.sun_transmittance * white * (SUN_SCALE * sun_share * gain);
        let ambient_scale = AMBIENT_SCALE * gain * share;
        let night = NIGHT_SKY * NIGHT_RADIANCE + MOON_SKY * moon_radiance;
        let shade_greyness = greyness.max(SHADE_GREYNESS);
        let ambient = desaturate(
            (clear.harmonics[0] * harmonics(Vec3::Y)[0] * white + night) * ambient_scale,
            shade_greyness,
        );
        let evenness = 1.0 - 0.75 * covered;
        let mut directional = [Vec3::ZERO; 9];
        for (index, target) in directional.iter_mut().enumerate().skip(1) {
            let light = clear.harmonics[index] * white * (BANDS[index] * ambient_scale * evenness);
            *target = desaturate(light, shade_greyness);
        }

        // which body is the key light: the moon only once the twilight has ended
        let sun = &bodies.sun;
        let twilight = (-sun.elevation).clamp(0.0, 18.0) / 18.0;
        let sun_level = sun.intensity + 0.05 * (1.0 - twilight);
        let moon_level = moon.intensity * 0.65;
        let moonlit = moon_level > sun_level && sun.elevation < -18.0;
        let clouded = 1.0 - 0.65 * covered;
        let dome = sky_brightness.powf(1.0 / 2.2);
        let floor = 0.05 * if moonlit { moon.brightness } else { 1.0 };
        let key_level = clouded * if moonlit { moon_level } else { sun_level };
        let luminance_now = (1.15 * (floor + key_level + dome * share)).min(1.25);
        let (key_direction, key_colour) = if moonlit {
            let fade = ((-18.0 - sun.elevation) / 2.0).clamp(0.0, 1.0);
            let level = key_level + (luminance_now - key_level) * (1.0 - 0.75 * covered);
            (moon.direction, MOONLIGHT * (fade * level * sun_share))
        } else {
            (sun.direction, sunlight)
        };

        let mut light = Self {
            key_direction,
            key_colour,
            moonlit,
            ambient,
            directional,
            sky_scale: white * sky_scale,
            night: NIGHT_SKY * (sky_scale * NIGHT_RADIANCE / NIGHT_HORIZON_GAIN),
            moonlit_sky: sky_scale * moon_radiance,
            sky_brightness,
            sun_disc: {
                let disc = clear.sun_transmittance * white;
                disc / disc.max_element().max(1e-4)
            },
            horizon: [Vec3::ZERO; HORIZON_SAMPLES],
            luminance: luminance_now,
            softness: {
                let dark = (ADAPTATION_START / total).log10() / EVENED_AT;
                let average = luminance(clear.average * white).max(1e-30);
                (-EVENING_OUT * smoothstep(0.0, 1.0, dark), 1.0 / average)
            },
        };
        light.colour_horizon(clear, bodies, covered, share);
        light
    }

    /// The numbers [`SkyLight::softened`] goes by.
    pub fn softening(&self) -> [f32; 5] {
        let [x, y, z] = self.sky_scale.to_array();
        [x, y, z, self.softness.0, self.softness.1]
    }

    /// What a light of the clear sky is multiplied by to be drawn: [`SkyLight::sky_scale`], and in the dark less for what is brighter than
    /// the average of the sky and more for what is darker.
    pub fn softened(&self, light: Vec3) -> Vec3 {
        let (power, share) = self.softness;
        if power == 0.0 {
            return self.sky_scale;
        }
        // the scale has the white balance in it, and `share` is that of the balanced light
        let white = self.sky_scale / luminance(self.sky_scale).max(1e-30);
        let contrast = (luminance(light.max(Vec3::ZERO) * white) * share).clamp(1e-3, 1e6);
        self.sky_scale * contrast.powf(power)
    }

    fn colour_horizon(&mut self, clear: &ClearSky, bodies: &Bodies, covered: f32, share: f32) {
        let flat = Vec3::new(clear.sun.x, 0.0, clear.sun.z).normalize_or(Vec3::X);
        let side = Vec3::new(-flat.z, 0.0, flat.x);
        let overcast = Vec3::splat(self.sky_brightness * 0.75 * share);
        self.horizon = std::array::from_fn(|index| {
            let angle = index as f32 / (HORIZON_SAMPLES - 1) as f32 * PI;
            // a little above the horizon, where the far fog meets the sky
            let direction = (flat * angle.cos() + side * angle.sin() + Vec3::Y * 0.035).normalize();
            let light = clear.radiance(direction);
            let light = (light * self.softened(light)).min(Vec3::splat(64.0))
                + night_sky(direction, bodies.moon.direction, self.night, self.moonlit_sky);
            desaturate(light, 0.5 * covered).lerp(overcast, 0.75 * covered)
        });
    }
}

/// The sky of the night in a direction: brighter towards the horizon, where the line of sight runs longer through the glowing
/// layer, and lit by the moon. The same is in `sky.wgsl`.
fn night_sky(direction: Vec3, moon: Vec3, night: Vec3, moonlit: f32) -> Vec3 {
    let up = direction.y.clamp(0.0, 1.0);
    let glow = night / (1.0 - 0.9 * (1.0 - up * up)).max(0.1).sqrt();
    let cosine = direction.dot(moon);
    let shape = 0.75 * (1.0 + cosine * cosine) * (0.55 + 0.9 * (1.0 - up) * (1.0 - up));
    let aureole = 0.06 / (1.0001 - cosine).max(1e-4).powf(0.75);
    glow + MOON_SKY * (moonlit * (shape + aureole))
}

/// The exposure when it doesn't follow the picture: from the light which falls on level ground.
pub(crate) fn fixed_exposure(light: &SkyLight, sun: f32, sky: f32) -> f32 {
    let luminance = |colour: Vec3| colour.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let ground = luminance(light.ambient) * 0.65 * sky
        + luminance(light.key_colour) * sun * light.key_direction.y.max(0.0);
    // the land gives back about a quarter, with the sky the picture is about as bright as a half of that light
    (0.3 / (0.45 * ground).max(1e-4)).clamp(0.5, 1.5)
}

#[cfg(test)]
mod tests {
    use super::super::atmosphere::{Aerosol, Air, AirTables};
    use super::super::bodies::{Moment, Place};
    use super::*;

    fn light(moment: Moment, overcast: f32) -> SkyLight {
        let place = Place::default();
        let bodies = Bodies::at(moment, place, 15.0);
        let air = Air {
            aerosol: Aerosol::Rural,
            turbidity: super::super::turbidity(overcast),
            year_day: moment.year_day() as f32,
            latitude: place.latitude as f32,
            ground_albedo: 0.1,
            altitude: 200.0,
        };
        SkyLight::new(&AirTables::new(air).sky(bodies.sun.direction), &bodies, overcast)
    }

    fn june(hours: f64) -> Moment {
        Moment {
            year: 2024,
            month: 6,
            day: 21,
            hours,
        }
    }

    #[test]
    fn noon_is_bright_and_the_sun_white() {
        let noon = light(june(10.7), 0.0);
        assert!(!noon.moonlit);
        assert!(noon.luminance > 1.0, "{}", noon.luminance);
        // the scales were chosen for these: a sun of about 1.2 and a sky of 0.5 to 1.2 of ambient light
        assert!(
            (0.8..1.6).contains(&luminance(noon.key_colour)),
            "{}",
            noon.key_colour
        );
        assert!((0.3..1.5).contains(&luminance(noon.ambient)), "{}", noon.ambient);
        assert!(
            noon.key_colour.x < 1.25 * noon.key_colour.z,
            "white: {}",
            noon.key_colour
        );
        assert!(
            noon.ambient.z > noon.ambient.x,
            "the shade is blue: {}",
            noon.ambient
        );
    }

    #[test]
    fn lamps_are_needed_at_night_and_not_by_day() {
        let night = light(
            Moment {
                year: 2024,
                month: 12,
                day: 1,
                hours: 23.0,
            },
            0.3,
        );
        assert!(night.luminance < 0.3, "{}", night.luminance);
        assert!(luminance(night.ambient) < 0.1, "{}", night.ambient);
        assert!(night.horizon.iter().all(|colour| luminance(*colour) < 0.1));
    }

    #[test]
    fn a_full_moon_is_the_key_light_of_its_night() {
        let night = light(
            Moment {
                year: 2024,
                month: 1,
                day: 25,
                hours: 23.0,
            },
            0.0,
        );
        assert!(night.moonlit);
        assert!(night.key_direction.y > 0.5);
        assert!(
            (0.02..0.4).contains(&luminance(night.key_colour)),
            "{}",
            night.key_colour
        );
        let new = light(
            Moment {
                year: 2024,
                month: 1,
                day: 11,
                hours: 23.0,
            },
            0.0,
        );
        assert!(!new.moonlit);
        assert_eq!(new.key_colour, Vec3::ZERO);
    }

    #[test]
    fn the_last_glow_fades_with_the_sky_around_it() {
        // the sun 13 degrees under the horizon: the glow is there, but no longer lights the scene
        let glow = |hours: f64| {
            let light = light(june(hours), 0.0);
            let horizon = light.horizon.map(luminance);
            (horizon[0], horizon[HORIZON_SAMPLES - 1])
        };
        let (towards, away) = glow(21.5);
        assert!(towards > 1.2 * away, "it is still seen: {towards} {away}");
        assert!(towards < 0.1, "{towards}");
        let (dusk, _) = glow(20.0);
        assert!(dusk > 2.0 * towards, "{dusk} {towards}");
        // the day is as it was
        let noon = light(june(10.7), 0.0);
        assert_eq!(noon.softened(Vec3::ONE), noon.sky_scale);
    }

    #[test]
    fn clouds_take_the_sun_and_the_colours() {
        let (clear, covered) = (light(june(10.7), 0.0), light(june(10.7), 1.0));
        assert!(luminance(covered.key_colour) < 0.1 * luminance(clear.key_colour));
        let spread = covered.ambient.max_element() - covered.ambient.min_element();
        assert!(
            spread < 0.1 * covered.ambient.max_element(),
            "{}",
            covered.ambient
        );
        assert!(luminance(light(june(10.7), 2.0).ambient) < luminance(covered.ambient));
    }

    #[test]
    fn brightness_follows_the_table_of_the_averages() {
        assert!((average_radiance(0.0).log10() + 2.39).abs() < 1e-4);
        assert!((average_radiance(60.0).log10() + 1.49).abs() < 1e-4);
        assert!(average_radiance(-25.0) < average_radiance(-20.0));
        assert!((drawn_brightness(0.03) - 0.03).abs() < 1e-9);
        assert!(drawn_brightness(1e-9) > 1e-4);
    }
}
