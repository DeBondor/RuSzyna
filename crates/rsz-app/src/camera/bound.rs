// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivermode.cpp (driver_mode::ExternalView: consistfront, consistrear, bogie),
// vehicle/cameraviews.cpp (outside_body)
//! The views fastened to the first or the last vehicle of a train: along it ahead, along it back, and beside the wheels.

use rsz_core::VehicleId;
use rsz_core::glam::{DQuat, DVec2, DVec3};

use super::views::VehiclePose;

/// Metres a second with a key held.
const SPEED: f64 = 2.0;
/// The camera is so far off its vehicle at most, metres.
const REACH: f64 = 40.0;
/// How far one looks up and down, radians.
const STEEPEST: f64 = 1.5;

/// The camera keeps so far from the body, metres (`body_clearance`).
const CLEARANCE: f64 = 0.2;

/// A place against the middle of a vehicle at the height of the rails, brought out through the nearest side, end or the roof if it is in
/// the body. Never through the floor.
fn outside_body(offset: DVec3, pose: &VehiclePose) -> DVec3 {
    let limits = DVec3::new(
        0.5 * pose.width + CLEARANCE,
        pose.height + CLEARANCE,
        0.5 * pose.length + CLEARANCE,
    );
    // how deep it is under each of them; the height is measured from the top alone
    let depth = DVec3::new(
        limits.x - offset.x.abs(),
        limits.y - offset.y,
        limits.z - offset.z.abs(),
    );
    let nearest = depth.min_element();
    if nearest.is_nan() || nearest <= 0.0 {
        offset
    } else if nearest == depth.x {
        offset.with_x(limits.x.copysign(offset.x))
    } else if nearest == depth.y {
        offset.with_y(limits.y)
    } else {
        offset.with_z(limits.z.copysign(offset.z))
    }
}

/// Where such a view begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Over the left side of the first vehicle, looking ahead.
    Front,
    /// Over the last one, looking back.
    Rear,
    /// Low beside the first one, looking along its wheels.
    Bogie,
}

/// A camera which goes with a vehicle. What the player changes stays until another vehicle has its place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bound {
    vehicle: Option<VehicleId>,
    /// To the left of the way one looks, up, and ahead, metres from the middle of the vehicle.
    offset: DVec3,
    /// To the left, and up, radians.
    turn: DVec2,
}

impl Bound {
    /// The first setup for a vehicle.
    fn start(place: Place, vehicle: VehicleId, pose: &VehiclePose) -> Self {
        let high = (1.25 * pose.height).max(5.0);
        let (width, length) = (pose.width, pose.length);
        let offset = match place {
            Place::Front => DVec3::new(1.5 * width, high, -0.4 * length),
            Place::Rear => DVec3::new(1.5 * width, high, 0.2 * length),
            Place::Bogie => DVec3::new(-0.65 * width, 0.9, 0.15 * length),
        };
        Self {
            vehicle: Some(vehicle),
            offset,
            turn: DVec2::ZERO,
        }
    }

    /// Goes on by some seconds. `keys` are to the right, up and back, `turn` is that of the mouse to the left and up.
    pub fn moved(
        self,
        place: Place,
        vehicle: VehicleId,
        pose: &VehiclePose,
        (keys, turn): (DVec3, DVec2),
        seconds: f64,
    ) -> Self {
        let mut now = if self.vehicle == Some(vehicle) {
            self
        } else {
            Self::start(place, vehicle, pose)
        };
        now.offset += DVec3::new(-keys.x, keys.y, -keys.z) * SPEED * seconds;
        now.offset = now.offset.clamp(DVec3::splat(-REACH), DVec3::splat(REACH));
        now.offset = outside_body(now.offset, pose);
        now.turn += turn;
        now.turn.y = now.turn.y.clamp(-STEEPEST, STEEPEST);
        now
    }

    /// Where the camera is and how it is turned, as a person: `+z` ahead with `x` to the left. `rotation` is that of the vehicle,
    /// `against`: one looks against its front.
    pub fn sight(&self, position: DVec3, rotation: DQuat, against: bool) -> (DVec3, DQuat) {
        let about = if against { std::f64::consts::PI } else { 0.0 };
        let way = rotation * DQuat::from_rotation_y(about);
        (
            position + way * self.offset,
            (way * rsz_walk::person::look(self.turn.x, self.turn.y)).normalize(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POSE: VehiclePose = VehiclePose {
        position: DVec3::ZERO,
        front: DVec3::Z,
        length: 20.0,
        width: 3.0,
        height: 4.2,
    };

    fn at(place: Place, against: bool) -> (DVec3, DVec3) {
        let still = (DVec3::ZERO, DVec2::ZERO);
        let bound = Bound::default().moved(place, VehicleId(1), &POSE, still, 0.1);
        let (eye, turned) = bound.sight(DVec3::ZERO, DQuat::IDENTITY, against);
        (eye, turned * DVec3::Z)
    }

    #[test]
    fn they_begin_where_the_original_puts_them() {
        // (1.5 W, 1.25 H, -0.4 L) of the vehicle, looking ahead
        let (eye, ahead) = at(Place::Front, false);
        assert!(eye.distance(DVec3::new(4.5, 5.25, -8.0)) < 1e-9 && ahead.distance(DVec3::Z) < 1e-9);
        // (-1.5 W, 1.25 H, -0.2 L), looking back
        let (eye, ahead) = at(Place::Rear, true);
        assert!(eye.distance(DVec3::new(-4.5, 5.25, -4.0)) < 1e-9 && ahead.distance(-DVec3::Z) < 1e-9);
        // (-0.65 W, 0.9, 0.15 L)
        let (eye, _) = at(Place::Bogie, false);
        assert!(eye.distance(DVec3::new(-1.95, 0.9, 3.0)) < 1e-9);
    }

    #[test]
    fn the_camera_stays_out_of_the_body_and_slides_along_it() {
        // the sides 1.7 m from the middle, the roof at 4.4, the ends at 10.2
        for (place, expected) in [
            (DVec3::new(1.5, 2.0, 3.0), DVec3::new(1.7, 2.0, 3.0)),
            (DVec3::new(-1.5, 2.0, 3.0), DVec3::new(-1.7, 2.0, 3.0)),
            (DVec3::new(0.2, 4.0, 3.0), DVec3::new(0.2, 4.4, 3.0)),
            (DVec3::new(0.1, 1.0, -9.9), DVec3::new(0.1, 1.0, -10.2)),
            // under the rails it is still the nearest side it comes out by, never the floor
            (DVec3::new(1.0, -1.0, 0.0), DVec3::new(1.7, -1.0, 0.0)),
            (DVec3::new(1.8, 1.0, 0.0), DVec3::new(1.8, 1.0, 0.0)),
            (DVec3::new(0.0, 5.0, 0.0), DVec3::new(0.0, 5.0, 0.0)),
        ] {
            assert_eq!(outside_body(place, &POSE), expected, "{place}");
        }
        // from the wheels into the coach and ahead: along its side
        let keys = (DVec3::new(-1.0, 0.0, -1.0), DVec2::ZERO);
        let mut view = Bound::default();
        for _ in 0..20 {
            view = view.moved(Place::Bogie, VehicleId(1), &POSE, keys, 0.1);
        }
        assert!(
            view.offset.distance(DVec3::new(-1.7, 0.9, 7.0)) < 1e-9,
            "{view:?}"
        );
    }

    #[test]
    fn what_the_player_changed_stays_with_the_vehicle() {
        let keys = (DVec3::new(0.0, 1.0, 0.0), DVec2::new(0.3, 9.0));
        let moved = Bound::default().moved(Place::Front, VehicleId(1), &POSE, keys, 0.5);
        assert!((moved.offset.y - 6.25).abs() < 1e-9 && moved.turn == DVec2::new(0.3, STEEPEST));
        let still = (DVec3::ZERO, DVec2::ZERO);
        assert_eq!(moved.moved(Place::Front, VehicleId(1), &POSE, still, 0.5), moved);
        assert_ne!(
            moved.moved(Place::Front, VehicleId(2), &POSE, still, 0.5).turn,
            moved.turn
        );
    }
}
