// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): add_flashlight() of rendering/common/locallights.cpp
//! The torch in the hand of a person.

use glam::{DQuat, DVec3, Vec3};

use crate::frame::{Lamp, LampShape};

impl Lamp {
    /// A torch of somebody whose eyes are at `eye` and look along `-z` of `rotation`: a player's own from the camera, another's from the
    /// head. It shines by day too, and it casts shadows.
    ///
    /// It is held low by the right hip and not at the eye, where every shadow would hide behind the thing that casts it.
    pub fn torch(eye: DVec3, rotation: DQuat) -> Self {
        let colour = Vec3::new(1.0, 0.98, 0.95).powf(2.2) * 4.0;
        Self {
            position: eye + rotation * DVec3::new(0.25, -0.35, 0.0),
            colour,
            radius: 0.02,
            // where a hundredth is left of its light
            range: 20.0,
            shape: LampShape::Cone {
                direction: (rotation * DVec3::NEG_Z).as_vec3(),
                inner: 8_f32.to_radians(),
                outer: 16_f32.to_radians(),
            },
            shadows: true,
            beam: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torch_shines_where_its_owner_looks() {
        let camera = crate::Camera::looking_at(DVec3::new(5.0, 1.7, 2.0), DVec3::new(5.0, 1.7, -8.0));
        let torch = Lamp::torch(camera.position, camera.rotation);
        assert!((torch.position - DVec3::new(5.25, 1.35, 2.0)).length() < 1e-6);
        let LampShape::Cone { direction, .. } = torch.shape else {
            panic!("it is a cone");
        };
        assert!((direction - Vec3::NEG_Z).length() < 1e-6);
        assert!(torch.shadows);
    }
}
