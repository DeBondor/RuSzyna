// SPDX-License-Identifier: MPL-2.0
//! The camera, its projection, and what is in its view.
//!
//! The world is in `f64` and the graphics card in `f32`, which has steps of 8 mm at 100 km. So everything is moved to the camera
//! before it is rounded: for the card, the camera is always at the origin.

use glam::{DMat4, DQuat, DVec3, Mat4, Vec2, Vec3, Vec4, Vec4Swizzles};

use crate::globe::on_globe;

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
    /// Where the middle of the picture is, as slopes from the way the camera looks: a point at `(x, y, -1)` in the frame of the camera
    /// is in the middle when these are its `x` and `y`. Zero for a picture taken straight ahead. An eye which looks through a window
    /// off its middle, and each eye of a headset, has other numbers: [`Camera::through_window`], [`Camera::of_slopes`].
    pub shift: Vec2,
    /// Width of the picture over its height. `None`: that of the target, which has square pixels then.
    pub aspect: Option<f32>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            fov: 45_f32.to_radians(),
            near: 0.1,
            shift: Vec2::ZERO,
            aspect: None,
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

    /// The eye at `eye` looking through a window: a rectangle with its middle at `centre`, turned by `rotation` as a camera is which looks
    /// straight out of it, and `half` of its width and height. What is seen in the picture is what would be seen through the window from
    /// that eye, so a screen shows a world behind itself when the eye goes with the head. `None`: the eye isn't before the window.
    pub fn through_window(eye: DVec3, centre: DVec3, rotation: DQuat, half: Vec2) -> Option<Self> {
        let to_centre = (rotation.inverse() * (centre - eye)).as_vec3();
        let far = -to_centre.z;
        if !(far > 1e-3 && half.min_element() > 0.0 && far.is_finite() && half.is_finite()) {
            return None;
        }
        Some(Self {
            position: eye,
            rotation,
            fov: 2.0 * (half.y / far).atan(),
            shift: to_centre.truncate() / far,
            aspect: Some(half.x / half.y),
            ..Self::default()
        })
    }

    /// What an eye sees in a mirror. The mirror is a rectangle with its middle at `centre`, turned by `rotation` as a camera is which looks
    /// straight out of it, and `half` of its width and height. The picture is that of the mirrored eye looking out through the mirror as
    /// through a window, and nothing behind the mirror is in it. Its left edge belongs to the right edge of the mirror as the eye sees it.
    /// `None`: the eye is behind the mirror.
    pub fn in_mirror(eye: DVec3, centre: DVec3, rotation: DQuat, half: Vec2) -> Option<Self> {
        let out = rotation * DVec3::NEG_Z;
        let before = (eye - centre).dot(out);
        let mirrored = Self::through_window(eye - out * (2.0 * before), centre, rotation, half)?;
        Some(Self {
            near: before as f32,
            ..mirrored
        })
    }

    /// With a view between four slopes from the way the camera looks: to the left and down below zero, to the right and up above it.
    /// These are the tangents of the angles a headset gives for each eye.
    #[must_use]
    pub fn of_slopes(self, left: f32, right: f32, down: f32, up: f32) -> Self {
        let half = Vec2::new(right - left, up - down) * 0.5;
        if !(half.min_element() > 0.0 && half.is_finite()) {
            return self;
        }
        Self {
            fov: 2.0 * half.y.atan(),
            shift: Vec2::new(right + left, up + down) * 0.5,
            aspect: Some(half.x / half.y),
            ..self
        }
    }

    /// Width over height of a picture of the given size.
    pub(crate) fn aspect_in(&self, (width, height): (u32, u32)) -> f32 {
        self.aspect.unwrap_or(width as f32 / height as f32)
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
            shift: if self.shift.is_finite() {
                self.shift.clamp_length_max(20.0)
            } else {
                Vec2::ZERO
            },
            aspect: self
                .aspect
                .filter(|aspect| aspect.is_finite())
                .map(|aspect| aspect.clamp(0.01, 100.0)),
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
    /// Where in the clip space the way the camera looks is, with the jitter: 0 unless the picture is off its middle.
    pub ahead: Vec2,
    /// 1 over the radius of the globe the scenery lies on, up to the camera; 0 for a plane.
    pub curve: f32,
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
        let mut steady = projection(camera.fov, aspect, camera.near);
        let scale = Vec2::new(steady.x_axis.x, steady.y_axis.y);
        let off = -scale * camera.shift;
        steady.z_axis.x = -off.x;
        steady.z_axis.y = -off.y;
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
            ahead: off + jitter,
            curve: 0.0,
        }
    }

    /// The planes of what is seen.
    pub fn frustum(&self) -> Frustum {
        Frustum {
            curve: self.curve,
            ..Frustum::of(&self.clip)
        }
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
    /// That of [`View::curve`].
    curve: f32,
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
            curve: 0.0,
        }
    }

    /// A ball as it lies on the globe, if there is one.
    fn laid(&self, centre: Vec3, radius: f32) -> (Vec3, f32) {
        if self.curve > 0.0 {
            // its ends sink a little more than its middle
            (
                on_globe(centre, self.curve),
                radius + radius * radius * self.curve,
            )
        } else {
            (centre, radius)
        }
    }

    /// Whether a ball may be seen.
    pub fn sees(&self, centre: Vec3, radius: f32) -> bool {
        let (centre, radius) = self.laid(centre, radius);
        self.planes
            .iter()
            .all(|plane| plane.xyz().dot(centre) + plane.w > -radius)
    }

    /// Whether a ball is seen whole, so that nothing in it needs asking.
    pub fn holds(&self, centre: Vec3, radius: f32) -> bool {
        let (centre, radius) = self.laid(centre, radius);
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
            shift: Vec2::NAN,
            aspect: Some(f32::INFINITY),
        };
        let mended = broken.checked();
        assert_eq!((mended.position, mended.rotation), (DVec3::ZERO, DQuat::IDENTITY));
        assert!(mended.fov <= 3.0 && mended.near > 0.0);
        assert_eq!((mended.shift, mended.aspect), (Vec2::ZERO, None));
    }

    #[test]
    fn a_window_keeps_its_place_whichever_way_the_eye_goes() {
        // a window 2 m wide and 1 m high, 100 km from the origin, looked through towards the north
        let north = Camera::looking_at(DVec3::ZERO, DVec3::Z).rotation;
        let centre = DVec3::new(100_000.0, 2.0, 5.0);
        let half = Vec2::new(1.0, 0.5);
        for eye in [
            DVec3::new(0.0, 0.0, -1.0),
            DVec3::new(0.4, -0.2, -0.6),
            DVec3::new(-1.5, 0.7, -2.0),
        ] {
            let camera = Camera::through_window(centre + eye, centre, north, half)
                .expect("before the window")
                .checked();
            assert_eq!(camera.aspect_in((7, 3)), 2.0);
            let view = View::new(&camera, 2.0, Vec2::ZERO);
            // west is +x, on the left
            for (corner, expected) in [
                (DVec3::ZERO, Vec2::ZERO),
                (DVec3::new(1.0, 0.5, 0.0), Vec2::new(-1.0, 1.0)),
                (DVec3::new(-1.0, -0.5, 0.0), Vec2::new(1.0, -1.0)),
            ] {
                let place = camera.relative(&DMat4::from_translation(centre + corner));
                let clip = view.clip * place.w_axis;
                assert!((clip.xy() / clip.w - expected).length() < 1e-4, "{eye}: {clip}");
            }
            let ahead = view.clip * (camera.rotation * DVec3::NEG_Z).as_vec3().extend(0.0);
            assert!((ahead.xy() / ahead.w - view.ahead).length() < 1e-5);
        }
        assert!(Camera::through_window(centre + DVec3::Z, centre, north, half).is_none());
    }

    #[test]
    fn a_mirror_shows_what_is_behind_the_eye() {
        // a mirror 5 m to the north of the eye, looking to the south
        let south = Camera::looking_at(DVec3::ZERO, DVec3::NEG_Z).rotation;
        let centre = DVec3::new(50_000.0, 2.0, 5.0);
        let eye = centre - DVec3::Z * 5.0;
        let camera = Camera::in_mirror(eye, centre, south, Vec2::new(0.5, 0.25)).expect("before it");
        assert!((camera.near - 5.0).abs() < 1e-5);
        let view = View::new(&camera, 2.0, Vec2::ZERO);
        // something 10 m behind the eye and 1.5 m to the west is seen in the mirror where the straight line to its mirrored place goes
        // through: 5 of the 20 m
        let place = eye + DVec3::new(1.5, 0.0, -10.0);
        let clip = view.clip * camera.relative(&DMat4::from_translation(place)).w_axis;
        let at = clip.xy() / clip.w;
        // of the picture taken towards the south the west is on the right
        assert!((at - Vec2::new(0.375 / 0.5, 0.0)).length() < 1e-4, "{at}");
        // what is behind the mirror is not in it
        let behind = camera
            .relative(&DMat4::from_translation(centre + DVec3::Z))
            .w_axis;
        assert!(!view.frustum().sees(behind.truncate(), 0.1));
        assert!(Camera::in_mirror(centre + DVec3::Z, centre, south, Vec2::ONE).is_none());
    }

    #[test]
    fn slopes_of_a_headset_are_the_edges_of_the_picture() {
        let camera = Camera::default().of_slopes(-1.2, 0.8, -1.1, 0.9);
        let view = View::new(&camera, camera.aspect_in((100, 100)), Vec2::ZERO);
        for (slope, edge) in [((-1.2, -1.1), Vec2::NEG_ONE), ((0.8, 0.9), Vec2::ONE)] {
            let clip = view.clip * Vec4::new(slope.0 * 3.0, slope.1 * 3.0, -3.0, 1.0);
            assert!((clip.xy() / clip.w - edge).length() < 1e-5, "{clip}");
        }
        assert!(view.frustum().sees(Vec3::new(-3.4, 0.0, -3.0), 0.01));
        assert!(!view.frustum().sees(Vec3::new(3.4, 0.0, -3.0), 0.01));
        let same = Camera::default().of_slopes(1.0, 1.0, 0.0, 1.0);
        assert_eq!(same, Camera::default(), "there is nothing between them");
    }
}
