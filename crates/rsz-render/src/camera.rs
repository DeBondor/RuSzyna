// SPDX-License-Identifier: MPL-2.0
//! The camera, its projection, and what is in its view.
//!
//! The world is in `f64` and the graphics card in `f32`, which has steps of 8 mm at 100 km. So everything is moved to the camera
//! before it is rounded: for the card, the camera is always at the origin.

use glam::{DMat4, DQuat, DVec3, Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};

/// Where the picture is taken from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// In the world, metres.
    pub position: DVec3,
    /// From the frame of the camera (`x` to the right, `y` up, looking along `-z`) to the world.
    pub rotation: DQuat,
    /// Angle of the view from the bottom to the top, radians.
    pub fov: f32,
    /// Nothing closer than this is seen, metres.
    pub near: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            fov: 45_f32.to_radians(),
            near: 0.1,
        }
    }
}

impl Camera {
    /// A camera at `position` looking at `target`, with `y` up.
    pub fn looking_at(position: DVec3, target: DVec3) -> Self {
        let back = (position - target).normalize_or(DVec3::Z);
        // straight up or down there is no telling which way is up in the picture: the north is taken
        let up = if back.y.abs() > 0.999_999 {
            DVec3::Z
        } else {
            DVec3::Y
        };
        let right = up.cross(back).normalize();
        let rotation = DQuat::from_mat3(&glam::DMat3::from_cols(right, back.cross(right), back));
        Self {
            position,
            rotation,
            ..Self::default()
        }
    }

    /// The camera with numbers a picture can be made with.
    pub(crate) fn checked(self) -> Self {
        let otherwise = Self::default();
        Self {
            position: if self.position.is_finite() {
                self.position
            } else {
                otherwise.position
            },
            rotation: if self.rotation.is_finite() && self.rotation.length_squared() > 1e-6 {
                self.rotation.normalize()
            } else {
                otherwise.rotation
            },
            fov: if self.fov.is_finite() {
                self.fov.clamp(0.001, 3.0)
            } else {
                otherwise.fov
            },
            near: if self.near.is_finite() {
                self.near.clamp(0.001, 100.0)
            } else {
                otherwise.near
            },
        }
    }

    /// From a frame of the world to the frame of the world with the camera at the origin.
    pub fn relative(&self, transform: &DMat4) -> Mat4 {
        let mut moved = *transform;
        moved.w_axis -= self.position.extend(0.0);
        moved.as_mat4()
    }
}

/// The matrices of a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// From the world around the camera to the frame of the camera.
    pub view: Mat4,
    /// To the clip space, with the jitter. Depth is 1 at the near plane and 0 at infinity.
    pub projection: Mat4,
    /// Both, with the jitter.
    pub clip: Mat4,
    /// Both, without the jitter.
    pub steady_clip: Mat4,
    /// Offset of the picture, in clip space.
    pub jitter: Vec2,
}

/// A projection with the far plane at infinity and reversed depth: the depth is `near / distance`. The steps of an `f32` get
/// finer towards 0, which makes up for the depth getting coarser with the distance.
pub fn projection(fov: f32, aspect: f32, near: f32) -> Mat4 {
    let height = 1.0 / (0.5 * fov).tan();
    Mat4::from_cols(
        Vec4::new(height / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, height, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.0, -1.0),
        Vec4::new(0.0, 0.0, near, 0.0),
    )
}

impl View {
    /// The view of `camera` in a picture of the given shape, moved by `jitter` of the clip space.
    pub fn new(camera: &Camera, aspect: f32, jitter: Vec2) -> Self {
        let view = Mat4::from_quat(camera.rotation.inverse().as_quat());
        let steady = projection(camera.fov, aspect, camera.near);
        let mut projection = steady;
        // the division by w = -z takes the sign back
        projection.z_axis.x -= jitter.x;
        projection.z_axis.y -= jitter.y;
        Self {
            view,
            projection,
            clip: projection * view,
            steady_clip: steady * view,
            jitter,
        }
    }

    /// The planes of what is seen.
    pub fn frustum(&self) -> Frustum {
        Frustum::of(&self.clip)
    }
}

/// The offset of the picture for a frame, in pixels, -0.5 to 0.5: the Halton sequence of 2 and 3.
pub fn jitter(frame: u64, length: u32) -> Vec2 {
    let index = (frame % u64::from(length.max(1))) as u32 + 1;
    let halton = |base: u32| {
        let (mut rest, mut fraction, mut value) = (index, 1.0_f32, 0.0_f32);
        while rest > 0 {
            fraction /= base as f32;
            value += fraction * (rest % base) as f32;
            rest /= base;
        }
        value
    };
    Vec2::new(halton(2) - 0.5, halton(3) - 0.5)
}

/// Planes with what is seen on their positive side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frustum {
    planes: [Vec4; 5],
}

impl Frustum {
    /// The planes of a clip space with depth 0 to 1: the sides, and the one where the depth is 1.
    pub fn of(clip: &Mat4) -> Self {
        let rows = clip.transpose();
        let plane = |plane: Vec4| {
            let length = plane.xyz().length();
            if length > 1e-12 { plane / length } else { Vec4::W }
        };
        Self {
            planes: [
                plane(rows.w_axis + rows.x_axis),
                plane(rows.w_axis - rows.x_axis),
                plane(rows.w_axis + rows.y_axis),
                plane(rows.w_axis - rows.y_axis),
                plane(rows.w_axis - rows.z_axis),
            ],
        }
    }

    /// Whether a ball may be seen.
    pub fn sees(&self, centre: Vec3, radius: f32) -> bool {
        self.planes
            .iter()
            .all(|plane| plane.xyz().dot(centre) + plane.w > -radius)
    }

    /// Whether a ball is seen whole, so that nothing in it needs asking.
    pub fn holds(&self, centre: Vec3, radius: f32) -> bool {
        self.planes
            .iter()
            .all(|plane| plane.xyz().dot(centre) + plane.w >= radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_is_one_at_the_near_plane_and_falls_to_zero() {
        let projection = projection(1.0, 1.5, 0.25);
        let depth = |distance: f32| {
            let clip = projection * Vec4::new(0.0, 0.0, -distance, 1.0);
            clip.z / clip.w
        };
        assert_eq!(depth(0.25), 1.0);
        assert_eq!(depth(0.5), 0.5);
        assert!(depth(1e6) > 0.0 && depth(1e6) < 1e-6);
        // two surfaces 1 m apart 10 km away are told apart
        assert!(depth(10_000.0) > depth(10_001.0));
    }

    #[test]
    fn looking_at_a_point_puts_it_in_the_middle() {
        let camera = Camera::looking_at(
            DVec3::new(100_000.0, 2.0, -50_000.0),
            DVec3::new(100_010.0, 3.0, -50_004.0),
        );
        let view = View::new(&camera, 1.0, Vec2::ZERO);
        let relative = camera.relative(&DMat4::from_translation(DVec3::new(100_010.0, 3.0, -50_004.0)));
        let clip = view.clip * relative.w_axis;
        assert!((clip.xy() / clip.w).length() < 1e-5, "{clip}");
        assert!(clip.w > 0.0);
        // up is up in the picture, and the right is on the right: looking north (+z), the east is -x
        let north = Camera::looking_at(DVec3::ZERO, DVec3::Z);
        let view = View::new(&north, 1.0, Vec2::ZERO);
        assert!((view.clip * Vec4::new(0.0, 1.0, 5.0, 1.0)).y > 0.0);
        assert!((view.clip * Vec4::new(-1.0, 0.0, 5.0, 1.0)).x > 0.0);
        assert!(Camera::looking_at(DVec3::ZERO, DVec3::NEG_Y).rotation.is_finite());
    }

    #[test]
    fn far_from_the_origin_millimetres_are_kept() {
        let far = DVec3::new(98_765.432, 1.0, -87_654.321);
        let camera = Camera {
            position: far,
            ..Camera::default()
        };
        let near = camera.relative(&DMat4::from_translation(far + DVec3::new(0.001, 0.0, -5.0)));
        assert!((near.w_axis.x - 0.001).abs() < 1e-6, "{}", near.w_axis);
    }

    #[test]
    fn the_jitter_moves_the_picture_by_the_same_everywhere() {
        let camera = Camera::default();
        let still = View::new(&camera, 1.0, Vec2::ZERO);
        let moved = View::new(&camera, 1.0, Vec2::new(0.01, -0.02));
        for point in [Vec4::new(1.0, 2.0, -5.0, 1.0), Vec4::new(-30.0, 2.0, -500.0, 1.0)] {
            let (a, b) = (still.clip * point, moved.clip * point);
            let offset = b.xy() / b.w - a.xy() / a.w;
            assert!((offset - Vec2::new(0.01, -0.02)).length() < 1e-6, "{offset}");
        }
        assert_eq!(moved.steady_clip, still.clip);
        let sum: Vec2 = (0..8).map(|frame| jitter(frame, 8)).sum();
        assert!(sum.abs().max_element() < 1.0, "it goes around the middle: {sum}");
    }

    #[test]
    fn the_frustum_sees_what_is_in_front() {
        let frustum = View::new(&Camera::default(), 1.0, Vec2::ZERO).frustum();
        assert!(frustum.sees(Vec3::new(0.0, 0.0, -10.0), 0.1));
        assert!(frustum.holds(Vec3::new(0.0, 0.0, -10.0), 0.1));
        assert!(
            frustum.sees(Vec3::new(0.0, 0.0, -1e6), 0.1),
            "there is no far plane"
        );
        assert!(!frustum.sees(Vec3::new(0.0, 0.0, 10.0), 0.1));
        assert!(!frustum.sees(Vec3::new(30.0, 0.0, -10.0), 1.0));
        // a ball over an edge
        let edge = Vec3::new(10.0 * (22.5_f32).to_radians().tan(), 0.0, -10.0);
        assert!(frustum.sees(edge, 0.5) && !frustum.holds(edge, 0.5));
    }

    #[test]
    fn a_broken_camera_is_mended() {
        let broken = Camera {
            position: DVec3::NAN,
            rotation: DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            fov: 9.0,
            near: -1.0,
        };
        let mended = broken.checked();
        assert_eq!((mended.position, mended.rotation), (DVec3::ZERO, DQuat::IDENTITY));
        assert!(mended.fov <= 3.0 && mended.near > 0.0);
    }
}
