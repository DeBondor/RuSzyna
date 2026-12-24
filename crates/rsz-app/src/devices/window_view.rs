// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/opengl46/opengl46renderer.cpp (setup_pass, magic_window)
//! The screen as a window into the world: what is seen in it goes by where the eyes are before it.

use rsz_core::glam::{DVec3, Vec2};

/// The eyes are at least so far from the screen, metres: a head doesn't go through it.
const NEAREST: f64 = 0.1;

/// What of the world is seen through the screen. `half` is half of the height of the picture 1 m from the eyes when the head is in the
/// middle, `distance` how far the eyes are from the screen then, and `head` where they are now: to the right, up and back, metres.
///
/// Gives the same half for these eyes, and how far the middle of the screen is off the way they look, 1 m from them: to the right and up.
/// The original leaves the eyes where they are and only skews the picture; here they move as well, as [`crate::play::Play`] does it, so what
/// is near goes by what is far.
pub fn through(half: f32, distance: f64, head: DVec3) -> (f32, Vec2) {
    let now = (distance + head.z).max(NEAREST);
    let half = f64::from(half) * distance / now;
    (half as f32, (-head.truncate() / now).as_vec2())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point of the world is in the picture, from -1 at its foot to 1 at its top. The screen is at the origin, the world behind it.
    fn seen(point: DVec3, half: f32, distance: f64, head: DVec3) -> Vec2 {
        let (half, shift) = through(half, distance, head);
        let from = point - (head + DVec3::Z * distance);
        ((from.truncate() / -from.z).as_vec2() - shift) / half
    }

    #[test]
    fn the_edge_of_the_window_stays_at_the_edge_of_the_screen() {
        let (half, distance) = (0.4, 0.65);
        let edge = DVec3::new(0.0, 0.65 * 0.4, 0.0);
        for head in [
            DVec3::ZERO,
            DVec3::new(0.2, 0.1, 0.0),
            DVec3::new(-0.3, 0.2, 0.15),
            DVec3::new(0.0, 0.0, -0.3),
        ] {
            let at = seen(edge, half, distance, head);
            assert!(at.distance(Vec2::Y) < 1e-5, "{head}: {at}");
            assert!(seen(DVec3::ZERO, half, distance, head).length() < 1e-5);
        }
    }

    #[test]
    fn who_goes_to_the_right_sees_more_on_the_left() {
        let far = DVec3::new(-10.0, 0.0, -20.0);
        let before = seen(far, 0.4, 0.65, DVec3::ZERO);
        let after = seen(far, 0.4, 0.65, DVec3::X * 0.2);
        assert!(after.x > before.x + 0.1, "{before} {after}");
        // nearer to the window one sees more through it
        assert!(through(0.4, 0.65, DVec3::Z * -0.3).0 > 0.4);
        assert!(through(0.4, 0.65, DVec3::Z * -5.0).0.is_finite());
    }
}
