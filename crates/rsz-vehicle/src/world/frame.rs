// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp (place_by_axles, radius), vehicle/dynamic/offtrack.cpp (place_off_track, level_front_of, level_left_of)
//! How the body of a vehicle stands in the world.

use rsz_core::glam::{DMat3, DQuat, DVec3};
use rsz_core::{ByEnd, End, Pose, math};
use rsz_physics::offtrack::state::BodyPose;
use rsz_track::Placement;
use serde::{Deserialize, Serialize};

use crate::num::level_unit;

/// The middle of the vehicle at the height of the rails, and which way its body is turned. The vectors are unit ones.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    /// In the world \[m\].
    pub position: DVec3,
    /// Where its front looks.
    pub front: DVec3,
    /// To its left.
    pub left: DVec3,
    /// Out of its roof.
    pub up: DVec3,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            front: DVec3::Z,
            left: DVec3::X,
            up: DVec3::Y,
        }
    }
}

impl Frame {
    /// Of a vehicle with its outer axles at two places, moved off the middle of the track by `offset`: to its left, and up
    /// \[m\]. None for axles at one point.
    pub fn on_axles(front: &Placement, rear: &Placement, offset: [f64; 2]) -> Option<Self> {
        let mut position = 0.5 * (rear.position + front.position);
        let along = (front.position - rear.position).try_normalize()?;
        let mut left = DVec3::Y.cross(along).try_normalize()?;
        let mut up = along.cross(left);
        let roll = f64::from(front.roll) + f64::from(rear.roll);
        if roll != 0.0 {
            // the sum of the cants of both axles, so half of it
            up = DQuat::from_axis_angle(along, roll * 0.5) * up;
            left = up.cross(along).try_normalize()?;
        }
        position.x += offset[0] * left.x;
        position.z += offset[0] * left.z;
        position.y += offset[1];
        Some(Self {
            position,
            front: along,
            left,
            up,
        })
    }

    /// Of a vehicle on the ground beside its track.
    pub fn on_ground(pose: &BodyPose) -> Self {
        Self {
            position: pose.position,
            front: pose.front,
            left: pose.left,
            up: pose.up,
        }
    }

    /// The same for the contacts of bodies, with its ends crushed by so much \[m\].
    pub fn body(&self, crushed: ByEnd<f64>) -> BodyPose {
        BodyPose {
            position: self.position,
            front: self.front,
            left: self.left,
            up: self.up,
            crushed_front: crushed[End::Front],
            crushed_rear: crushed[End::Rear],
        }
    }

    /// For the renderer and for people in it.
    pub fn pose(&self) -> Pose {
        Pose {
            position: self.position,
            rotation: DQuat::from_mat3(&DMat3::from_cols(self.left, self.up, self.front)).normalize(),
        }
    }

    /// Of a pose.
    pub fn of_pose(pose: &Pose) -> Self {
        Self {
            position: pose.position,
            front: pose.rotation * DVec3::Z,
            left: pose.rotation * DVec3::X,
            up: pose.rotation * DVec3::Y,
        }
    }

    /// The heading in the plan as the tracks count it \[rad\].
    pub fn heading(&self) -> f64 {
        // in single precision, as the original keeps it
        f64::from(math::atan2(-self.front.x, self.front.z) as f32)
    }

    /// The front, level.
    pub fn level_front(&self) -> DVec3 {
        level_unit(self.front, DVec3::Z)
    }

    /// A point of the vehicle in the world: to its left, up, and to its front \[m\].
    pub fn point(&self, inside: DVec3) -> DVec3 {
        self.position + self.left * inside.x + self.up * inside.y + self.front * inside.z
    }

    /// Where the end of a vehicle of a length is \[m\].
    pub fn end(&self, end: End, length: f64) -> DVec3 {
        self.position + 0.5 * length * end.sign() * self.front
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near_eps;

    fn axle(position: DVec3, roll: f32) -> Placement {
        Placement {
            position,
            roll,
            ..Placement::default()
        }
    }

    #[test]
    fn a_vehicle_stands_between_its_axles_and_leans_by_the_cant() {
        let (front, rear) = (DVec3::new(0.0, 0.0, 10.0), DVec3::ZERO);
        let level = Frame::on_axles(&axle(front, 0.0), &axle(rear, 0.0), [0.0; 2]).unwrap();
        assert_eq!(level.position, DVec3::new(0.0, 0.0, 5.0));
        assert_eq!((level.left, level.up), (DVec3::X, DVec3::Y));
        assert!(near_eps(level.heading(), 0.0, 1e-9));
        // the mean of 0.1 and 0.3 radians, a positive one lowers the left side
        let canted = Frame::on_axles(&axle(front, 0.1), &axle(rear, 0.3), [1.0, 0.5]).unwrap();
        assert!(near_eps(math::asin(canted.left.y).abs(), 0.2, 1e-6));
        assert!(near_eps(canted.position.x, canted.left.x, 1e-9));
        assert!(near_eps(canted.position.y, 0.5, 1e-9));
        assert!(Frame::on_axles(&axle(rear, 0.0), &axle(rear, 0.0), [0.0; 2]).is_none());
    }

    #[test]
    fn a_pose_is_the_frame_again() {
        let (front, rear) = (DVec3::new(-3.0, 1.0, 10.0), DVec3::new(4.0, 0.5, 2.0));
        let frame = Frame::on_axles(&axle(front, 0.2), &axle(rear, 0.1), [0.3, 0.0]).unwrap();
        let again = Frame::of_pose(&frame.pose());
        for (one, other) in [
            (frame.front, again.front),
            (frame.left, again.left),
            (frame.up, again.up),
        ] {
            assert!(one.distance(other) < 1e-9);
        }
        let inside = DVec3::new(1.0, 2.0, 3.0);
        assert!(frame.point(inside).distance(frame.pose().to_parent(inside)) < 1e-9);
        assert!(
            frame
                .end(End::Rear, 20.0)
                .distance(frame.position - 10.0 * frame.front)
                < 1e-9
        );
    }
}
