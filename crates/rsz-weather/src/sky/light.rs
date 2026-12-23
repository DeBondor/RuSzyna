// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationenvironment.cpp
//! The light in the open: of the sun or the moon, and of the sky.

use rsz_core::glam::Vec3;

use super::dome::lerp;
use super::{Dome, Moon, Sun};
use crate::num::{clamp, min, unit};

/// The light in the open. The colours and the levels are those the original draws with: 1 is a full daylight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Whether the key light is the moon.
    pub moonlit: bool,
    /// A unit vector to where the key light comes from: x to the west, y up, z to the north.
    pub direction: Vec3,
    /// The light which comes from there and casts shadows, with its colour.
    pub key: Vec3,
    /// The light of the sky from all round, with its colour.
    pub ambient: Vec3,
    /// The colour the distance and the fog fade into.
    pub fog: Vec3,
    /// How light it is, 0 to 1.25: lamps light up by it (most at 0.3 to 0.5) and drivers switch on their headlights.
    pub level: f32,
}

/// The slightly cool light of the moon, the way the eye sees a moonlit night.
const MOONLIGHT: Vec3 = Vec3::new(0.84, 0.91, 1.0);
/// The sun high in the sky.
const SUNLIGHT: Vec3 = Vec3::new(1.0, 0.949_019_6, 0.905_882_4);
/// The sun at the horizon.
const GOLDEN: Vec3 = Vec3::new(0.921_568_6, 0.470_588_2, 0.141_176_5);
/// The light under clouds.
const DIFFUSE: Vec3 = Vec3::new(0.90, 0.92, 0.96);

fn mix(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a * (1.0 - t) + b * t
}

impl Light {
    /// The light of the bodies and the sky under a cover of clouds (0..1, past it something falls). `described`: the weather is
    /// described in full, and what falls takes more of the light away (a blizzard is dark, a drizzle hardly).
    pub fn new(sun: &Sun, moon: &Moon, dome: &Dome, overcast: f32, described: bool) -> Self {
        // the light of the sun goes down after the sunset and is gone 18 degrees below the horizon
        let sunset = clamp(-sun.height, 0.0, 18.0) / 18.0;
        // some more of it, for the moon not to come in too soon
        let sunlight = sun.intensity + 0.05 * (1.0 - sunset);
        let moonlight = moon.intensity * 0.65; // it's pretty bright otherwise
        let moonlit = moonlight > sunlight && sun.height < -18.0;
        // the moon's light comes in over two degrees instead of all at once
        let fade_in = unit((-18.0 - sun.height) / 2.0);
        // `floor`: the light of the night sky on top; the moon gives less of it in its thinner phases
        let (direction, height, mut key, mut colour, floor, twilight) = if moonlit {
            (
                moon.direction,
                moon.height,
                moonlight,
                MOONLIGHT * fade_in,
                0.05 * moon.brightness,
                0.0,
            )
        } else {
            let dusk = 1.25 - clamp(sun.height, 0.0, 18.0) / 18.0;
            (
                sun.direction,
                sun.height,
                sunlight,
                mix(SUNLIGHT, GOLDEN, dusk),
                0.05,
                sunset,
            )
        };
        let cover = min(1.0, overcast);
        let falling = unit(overcast - 1.0);
        key *= 1.0 - cover * 0.65;
        if described {
            colour = mix(colour, DIFFUSE, 0.9 * unit(overcast));
            key *= 1.0 - 0.5 * falling;
        }

        let brightness = dome.brightness();
        let level =
            min(1.15 * (floor + key + brightness), 1.25) * if described { 1.0 - 0.35 * falling } else { 1.0 };
        // the clouds leave less of the light coming from one side
        let direct = lerp(key, level * (1.0 - twilight), 1.0 - cover * 0.75);

        // the lower the sun, the more the colour of the sky tells
        let tone = unit(1.0 - height / 90.0);
        let night = 1.0 - 0.75 * sunset;
        let mut ambient = dome
            .mean
            .to_array()
            .map(|part| lerp(brightness, part, tone) * night)
            .into();
        if moonlit {
            ambient += MOONLIGHT * (0.25 * moonlight * fade_in);
        }
        Self {
            moonlit,
            direction,
            key: colour * direct,
            ambient,
            fog: dome.horizon * colour * unit(level),
            level,
        }
    }
}
