// SPDX-License-Identifier: MPL-2.0
//! How the view was when the clouds and the fog in it were made.
//!
//! Both change slowly and are soft, and both blend their last pictures in. So frames which follow each other faster than sixty times a
//! second take what a frame before them made: the shaders look it up where it was in the view of that time, so it stays where it is in the
//! world when the camera turns and goes.

use glam::{DVec3, Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};

use crate::effects::Look;

/// The farthest a corner of the picture may have gone since, as a share of the picture: beyond the edges of the old view there is nothing, and in a
/// faster turn one would see that.
const TURNED: f32 = 0.005;
/// The farthest the camera may have gone since, metres.
const WENT: f32 = 1.5;

/// A view for which something was made.
#[derive(Clone, Copy, Debug)]
pub(super) struct Made {
    clip: Mat4,
    camera: DVec3,
    drawn: (u32, u32),
    shown: (u32, u32),
    /// How far the wind has blown since, metres.
    pub blown: Vec3,
    /// Counts how often it was made: each time goes on with other samples.
    pub round: u64,
}

impl Made {
    /// The view of a frame, after another one.
    pub fn after(before: Option<&Self>, look: &Look<'_>) -> Self {
        Self {
            round: before.map_or(look.number, |before| before.round + 1),
            clip: look.view.steady_clip,
            camera: look.camera.position,
            drawn: look.drawn,
            shown: look.shown,
            blown: Vec3::ZERO,
        }
    }

    /// How far the camera went since.
    fn went(&self, look: &Look<'_>) -> Vec3 {
        (look.camera.position - self.camera).as_vec3()
    }

    /// From places around the camera of the frame to the clip space of the view.
    pub fn back(&self, look: &Look<'_>) -> Mat4 {
        self.clip * Mat4::from_translation(self.went(look) - self.blown)
    }

    /// Whether what was made does for the frame, too. `turn`: a number of its own, as in [`Look::spares`].
    pub fn holds(&self, look: &Look<'_>, turn: u64) -> bool {
        look.spares(turn)
            && (self.drawn, self.shown) == (look.drawn, look.shown)
            && self.went(look).length() < WENT
            && turned(&self.clip, &look.view.steady_clip) < TURNED
    }

    /// What the shaders need to find it: `AirData::fog_view` and `AirData::fog_since`.
    pub fn since(&self, look: &Look<'_>) -> (Mat4, Vec4) {
        (self.clip, self.went(look).extend(1.0))
    }
}

/// How far the corners of the picture are from where they were at most, as a share of the picture.
fn turned(then: &Mat4, now: &Mat4) -> f32 {
    let back = *then * now.inverse();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
    let far = corners.map(|(x, y)| {
        // as far away as can be: only the turn counts
        let was = back * Vec4::new(x, y, 1e-6, 1.0);
        if was.w > 0.0 {
            (was.xy() / was.w - Vec2::new(x, y)).abs().max_element() * 0.5
        } else {
            f32::INFINITY
        }
    });
    far.into_iter().fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, View};
    use glam::DQuat;

    fn clip(yaw: f32, fov: f32) -> Mat4 {
        let camera = Camera {
            rotation: DQuat::from_rotation_y(f64::from(yaw)),
            fov,
            ..Camera::default()
        };
        View::new(&camera, 1.78, Vec2::ZERO).steady_clip
    }

    #[test]
    fn a_turn_is_told_in_shares_of_the_picture() {
        let still = clip(0.3, 0.8);
        assert!(turned(&still, &still) < 1e-4);
        // the picture is 1.78 * 2 * tan(0.4) wide; at its corners a turn goes a little farther than in the middle
        let far = turned(&still, &clip(0.31, 0.8));
        assert!((0.0066..0.012).contains(&far), "{far}");
        assert!(turned(&still, &clip(0.303, 0.8)) < TURNED);
        assert!(turned(&still, &clip(0.35, 0.8)) > TURNED);
        assert!(turned(&still, &clip(0.3 + 3.0, 0.8)) > 1.0, "from behind");
        assert!(turned(&still, &clip(0.3, 0.7)) > TURNED, "zoomed in");
    }
}
