// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14frame.cpp (render_sky: the sun and the moon)
//! How the discs of the sun and the moon look from the ground: pressed flat and reddened by the air near the horizon.

use glam::{Vec3, Vec4};

use super::Bodies;

/// The dark part of the moon is lit by the earth so much against the part lit by the sun, when the earth is full there.
const EARTHSHINE: f32 = 0.005;
/// The colour of the moon high up, and what a column of air takes of it.
const MOON: Vec3 = Vec3::new(1.0, 0.949, 0.906);
const AIR: Vec3 = Vec3::new(0.10, 0.17, 0.30);

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

/// Minutes of arc the air lifts what is seen at a height over the horizon (Bennett 1982). Degrees.
fn refraction(height: f32) -> f32 {
    let height = height.max(-2.0);
    1.0 / (height + 7.31 / (height + 4.4)).to_radians().tan()
}

/// Height over width of a disc of a radius in radians at an elevation in degrees: its lower edge is lifted more than the upper one.
fn flatness(elevation: f32, radius: f32) -> f32 {
    let radius = radius.to_degrees().max(0.01);
    let squeezed = refraction(elevation - radius) - refraction(elevation + radius);
    (1.0 - squeezed / (2.0 * radius * 60.0)).clamp(0.5, 1.0)
}

/// The colour of the moon through the air, and the light of the earth on its dark part.
pub(crate) fn moon_light(bodies: &Bodies) -> Vec4 {
    let height = bodies.moon.elevation.max(-1.0);
    // Kasten and Young 1989
    let way = 1.0 / (height.to_radians().sin() + 0.50572 * (6.07995 + height).max(0.1).powf(-1.6364));
    let colour = MOON * (-AIR * (way - 1.0)).exp();
    colour.extend(EARTHSHINE * (1.0 - bodies.moon.illumination))
}

/// How flat the moon and the sun are, and whether the moon hides what is behind it: by day the light of the air is before it.
pub(crate) fn shapes(bodies: &Bodies, sun_radius: f32) -> Vec4 {
    Vec4::new(
        flatness(bodies.moon.elevation, bodies.moon.angular_radius),
        flatness(bodies.sun.elevation, sun_radius),
        1.0 - smoothstep(-15.0, -9.0, bodies.sun.elevation),
        0.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::{Moment, Place};

    fn bodies(sun: f32, moon: f32) -> Bodies {
        let mut bodies = Bodies::at(
            Moment {
                year: 2023,
                month: 6,
                day: 20,
                hours: 12.0,
            },
            Place::default(),
            15.0,
        );
        (bodies.sun.elevation, bodies.moon.elevation) = (sun, moon);
        bodies
    }

    #[test]
    fn a_disc_on_the_horizon_is_flat() {
        let radius = 0.2666_f32.to_radians();
        assert!(flatness(45.0, radius) > 0.999);
        // the setting sun is about a fifth lower than it is wide
        let setting = flatness(0.3, radius);
        assert!((0.75..0.9).contains(&setting), "{setting}");
    }

    #[test]
    fn a_low_moon_is_red_and_a_high_one_is_not() {
        let high = moon_light(&bodies(-30.0, 80.0));
        let low = moon_light(&bodies(-30.0, 2.0));
        assert!(high.z / high.x > 0.85 && low.z / low.x < 0.1, "{high} {low}");
        assert!(low.x < high.x);
    }

    #[test]
    fn the_moon_hides_the_stars_at_night_alone() {
        let hides = |sun| shapes(&bodies(sun, 30.0), 0.005).z;
        assert_eq!((hides(-20.0), hides(5.0)), (1.0, 0.0));
    }
}
