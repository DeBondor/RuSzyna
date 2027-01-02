// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/placedblocks.h in what it is for, done another way
//! A scenery on a globe.
//!
//! The application gives all places on the plane of the scenery. Around the camera the plane is laid on the globe: where the camera stands it
//! stays as it is, and everything else goes down by the square of its distance, 0.8 m at 3 km and 31 m at 20 km. The card does it with each
//! corner it draws, so rails, ground and vehicles which lie on each other stay so, and nothing has to be made anew when the camera goes on. On
//! a flat scenery it isn't in the programs at all.
//!
//! What is less than a centimetre off is left as it is: blades of grass, drops, smoke, the maps of what is over the ground near the camera,
//! and the normals, which would turn by less than half of a degree at 50 km.

use glam::Vec3;

/// Where a place from the camera lies on a globe. `curve` is 1 over its radius up to the camera; 0: none. The same as `on_globe` in common.wgsl.
pub(crate) fn on_globe(place: Vec3, curve: f32) -> Vec3 {
    let along = place.x * place.x + place.z * place.z;
    let angle = (along * curve * curve).min(1.0);
    let fall = 0.5 * (1.0 - angle / 12.0);
    let wide = (1.0 - angle / 6.0 * (1.0 - angle / 20.0)) * (1.0 + place.y * curve);
    Vec3::new(
        place.x * wide,
        place.y * (1.0 - angle * fall) - along * curve * fall,
        place.z * wide,
    )
}

/// 1 over the radius of a globe up to a camera so high over its ground. 0 without one, or for one which is none.
pub(crate) fn curve(radius: Option<f64>, height: f64) -> f32 {
    let whole = radius.map(|radius| radius + height);
    whole
        .filter(|whole| whole.is_finite() && *whole >= 1000.0)
        .map_or(0.0, |whole| (1.0 / whole) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plane_stays_as_it_is_to_the_bit() {
        assert_eq!(curve(None, 100.0), 0.0);
        assert_eq!(curve(Some(f64::NAN), 0.0), 0.0);
        assert_eq!(curve(Some(10.0), 0.0), 0.0);
        for place in [
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(-65_432.1, 12.3, 9_876.5),
            Vec3::ZERO,
        ] {
            assert_eq!(on_globe(place, 0.0), place);
        }
    }

    #[test]
    fn a_place_is_where_it_is_on_a_ball() {
        let radius = 6_371_000.0_f64;
        let camera = 180.0_f64;
        let curve = curve(Some(radius), camera);
        for (x, z) in [
            (3.0_f64, -4.0_f64),
            (800.0, 600.0),
            (-9_000.0, 2_000.0),
            (30_000.0, 50_000.0),
        ] {
            for height in [0.0_f64, 150.0, 900.0] {
                let found = on_globe(Vec3::new(x as f32, (height - camera) as f32, z as f32), curve);
                let way = x.hypot(z);
                // the way is counted at the height of the camera
                let (sin, cos) = (way / (radius + camera)).sin_cos();
                let along = (radius + height) * sin;
                let up = (radius + height) * cos - (radius + camera);
                let near = 2e-6 * way + 0.001;
                assert!(
                    (f64::from(found.y) - up).abs() < near,
                    "{x} {z} {height}: {found} {up}"
                );
                assert!(
                    (f64::from(found.x) - along * x / way).abs() < near,
                    "{x} {z}: {found}"
                );
                assert!(
                    (f64::from(found.z) - along * z / way).abs() < near,
                    "{x} {z}: {found}"
                );
            }
        }
    }
}
