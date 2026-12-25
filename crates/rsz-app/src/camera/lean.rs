// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Camera.cpp (OnCommand, ComputeAxisSpeed, UpdateVelocityAxis, Update), vehicle/cab/train.cpp (clamp_inside)
//! Whoever sits at the controls moves the head about the cab with the arrows, and Page Up and Page Down, and it stays there.

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{Pose, VehicleId};
use rsz_input::{Command, InputEvent};
use rsz_vehicle_def::cab::CabPlace;

use crate::camera::{Shot, View};
use crate::world::scene::Scene;

/// Up to this share of a stick, or without Shift, one goes at a walk.
const WALK: f64 = 2.0 / 3.0;
/// Metres per second at a walk.
const SPEED: f64 = 2.0;
/// The head gets to its speed in a tenth of a second.
const INERTIA: f64 = 10.0;
/// How far under the ceiling and over the floor the eyes stay, metres.
const LOW: f64 = 0.5;
const HIGH: f64 = 1.8;

/// The keys which move cameras at the controls: to the right, up and ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steering {
    keys: DVec3,
    fast: [bool; 2],
}

impl Steering {
    /// Takes a command which moves the camera. False when it is another one.
    pub fn take(&mut self, event: &InputEvent) -> bool {
        let [one, other] = event.value;
        match event.action {
            rsz_input::Action::Command(command @ (Command::MoveHorizontal | Command::MoveHorizontalFast)) => {
                (self.keys.x, self.keys.z) = (one, other);
                self.fast[0] =
                    command == Command::MoveHorizontalFast || one.abs().max(other.abs()) > WALK + 0.01;
            }
            rsz_input::Action::Command(command @ (Command::MoveVertical | Command::MoveVerticalFast)) => {
                self.keys.y = one;
                self.fast[1] = command == Command::MoveVerticalFast || one.abs() > WALK + 0.01;
            }
            _ => return false,
        }
        true
    }

    /// The directions, each from -1 to 1.
    pub fn keys(&self) -> DVec3 {
        (self.keys / WALK).clamp(DVec3::NEG_ONE, DVec3::ONE)
    }

    /// The player is in a hurry: Shift or Ctrl is held.
    pub fn is_fast(&self) -> bool {
        self.fast.contains(&true)
    }
}

/// The head of who sits at the controls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leaning {
    vehicle: Option<VehicleId>,
    /// In the frame of the vehicle, from where the head is by itself, metres.
    offset: DVec3,
    velocity: DVec3,
}

impl Leaning {
    /// Moves the head on, and the shot with it. `seconds` are those of the clock on the wall: one looks about also while the time stands.
    pub fn lean(&mut self, scene: &Scene, shot: &mut Shot, steering: &Steering, seconds: f64) {
        let own = shot.inside.filter(|_| scene.drives);
        if self.vehicle != own {
            *self = Self {
                vehicle: own,
                ..Self::default()
            };
        }
        let Some(vehicle) = own
            .and_then(|id| scene.vehicle(id))
            .filter(|_| shot.view == View::Eyes)
        else {
            self.velocity = DVec3::ZERO;
            return;
        };
        let cabs = &vehicle.kind.def.mmd.cabs;
        let pose = vehicle.motion.pose;
        let rest = pose.to_local(shot.position);
        let rooms = CabPlace::ALL.into_iter().filter_map(|place| cabs.get(place));
        let rooms = rooms.map(|cab| cab.room.map(|corner| DVec3::from(corner.map(f64::from))));
        let middle_away = |room: &[DVec3; 2]| ((room[0] + room[1]) * 0.5).distance_squared(rest);
        let Some(room) = rooms.min_by(|one, other| middle_away(one).total_cmp(&middle_away(other))) else {
            return;
        };
        self.go(steering.keys(), &pose, shot.rotation, seconds);
        self.offset = within(room, rest, self.offset);
        shot.position += pose.rotation * self.offset;
    }

    /// `view` turns `-z` to where the camera looks.
    fn go(&mut self, keys: DVec3, pose: &Pose, view: DQuat, seconds: f64) {
        let step = |velocity: f64, wanted: f64| {
            (velocity + wanted * INERTIA * seconds).clamp(-wanted.abs(), wanted.abs())
        };
        self.velocity = DVec3::new(
            step(self.velocity.x, keys.x),
            step(self.velocity.y, keys.y),
            step(self.velocity.z, keys.z),
        );
        let own = pose.rotation.inverse() * view;
        // ahead is where one looks, but on the level of the floor
        let level = |way: DVec3| DVec3::new(way.x, 0.0, way.z).normalize_or_zero();
        let (right, ahead) = (level(own * DVec3::X), level(own * DVec3::NEG_Z));
        let way = right * self.velocity.x + ahead * self.velocity.z + DVec3::Y * self.velocity.y;
        self.offset += way * SPEED * seconds;
    }
}

/// The offset as far as the room goes. A head which is outside of it by itself isn't pulled in: some files have rooms turned round or too low.
fn within(room: [DVec3; 2], rest: DVec3, offset: DVec3) -> DVec3 {
    let low = DVec3::new(room[0].x, room[0].y + LOW, room[0].z);
    let high = DVec3::new(room[1].x, room[1].y + HIGH, room[1].z);
    let (low, high) = (low.min(high).min(rest), low.max(high).max(rest));
    (rest + offset).clamp(low, high) - rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(command: Command, value: [f64; 2]) -> InputEvent {
        InputEvent::value(command, value)
    }

    #[test]
    fn the_keys_of_the_camera_are_taken() {
        let mut steering = Steering::default();
        assert!(steering.take(&moved(Command::MoveVertical, [WALK, 0.0])));
        assert!(steering.take(&moved(Command::MoveHorizontal, [-WALK, WALK])));
        assert_eq!(steering.keys(), DVec3::new(-1.0, 1.0, 1.0));
        assert!(!steering.is_fast());
        steering.take(&moved(Command::MoveVertical, [1.0, 0.0]));
        assert!(steering.is_fast(), "with Shift");
        steering.take(&moved(Command::MoveVertical, [0.0, 0.0]));
        steering.take(&moved(Command::MoveHorizontalFast, [WALK, 0.0]));
        assert!(steering.is_fast(), "with Ctrl");
        assert!(!steering.take(&moved(Command::ViewTurn, [1.0, 0.0])));
    }

    #[test]
    fn the_head_goes_where_one_looks_and_stays_in_the_cab() {
        let mut leaning = Leaning::default();
        let pose = Pose::IDENTITY;
        // the camera looks along -z, which is behind in a vehicle
        for _ in 0..30 {
            leaning.go(DVec3::new(0.0, 0.0, 1.0), &pose, DQuat::IDENTITY, 0.01);
        }
        assert!(leaning.offset.z < -0.45 && leaning.offset.z > -0.6, "{leaning:?}");
        let before = leaning.offset;
        leaning.go(DVec3::ZERO, &pose, DQuat::IDENTITY, 0.01);
        assert_eq!(leaning.offset, before, "it stops at once");
        let room = [DVec3::new(-1.0, 1.0, -0.3), DVec3::new(1.0, 1.0, 1.0)];
        let rest = DVec3::new(0.0, 2.5, 0.0);
        let kept = within(room, rest, leaning.offset);
        assert!((kept.z + 0.3).abs() < 1e-9, "{kept}");
        let outside = DVec3::new(0.0, 2.5, 4.0);
        assert_eq!(
            within(room, outside, DVec3::ZERO),
            DVec3::ZERO,
            "nobody is pulled in"
        );
    }
}
