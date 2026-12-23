// SPDX-License-Identifier: MPL-2.0
//! A person: where they are, what they do, and how that carries over from one frame to another.

use crate::body::Body;
use crate::geom::{about, direction, flat, lift, yaw_of};
use crate::world::{LadderRef, SeatRef, WalkWorld};
use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::{Frame, Pose, VehicleId, math};
use serde::{Deserialize, Serialize};

/// What a player asks of their person for one step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WalkInput {
    /// W and S, from -1 to 1.
    pub forward: f32,
    /// D and A, from -1 to 1.
    pub right: f32,
    /// How far the mouse turned the view to the left, in radians.
    pub turn: f32,
    /// How far the mouse raised the view, in radians.
    pub raise: f32,
    /// Shift.
    pub run: bool,
    /// Space, held or not. A press climbs what is in front, or else jumps.
    pub jump: bool,
    /// The crouch key.
    pub crouch: bool,
    /// Something done once, with the use key.
    pub action: Option<WalkAction>,
}

/// Something done once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WalkAction {
    /// Sits down on a seat within reach.
    Sit(SeatRef),
    /// Up from a seat.
    Stand,
}

/// What a person is doing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    /// On the feet.
    Ground,
    /// Jumping, falling, or sliding down something steep.
    Air,
    /// Holding on to a ladder.
    Ladder(LadderRef),
    /// On a seat.
    Sitting(SeatRef),
    /// On a short way of its own which nothing stops: up an edge, into a seat or out of it, onto a ladder.
    Shift(Shift),
}

/// A short way of its own, up first and then across, in the frame of the person.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shift {
    /// Where it began, in the frame of the person.
    pub from: DVec3,
    /// Where it ends.
    pub to: DVec3,
    /// How much of it is done, from 0 to 1.
    pub done: f64,
    /// Seconds for all of it.
    pub duration: f64,
    /// What comes after it.
    pub then: After,
}

/// What a [`Shift`] ends with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum After {
    /// On the feet.
    Stand,
    /// On a seat.
    Sit(SeatRef),
    /// On a ladder.
    Ladder(LadderRef),
}

/// What happened to a person in a step, for the sounds, the network and the rules of the game.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum WalkEvent {
    /// Went from the ground onto a vehicle, between vehicles, or off one.
    Frame {
        /// The frame until now.
        from: Frame,
        /// The frame from now on.
        to: Frame,
    },
    /// Left the ground by themselves.
    Jumped,
    /// Came down, at a speed in m/s. Above about 7 a fall hurts.
    Landed {
        /// Downwards when the feet met the ground, m/s.
        speed: f64,
    },
    /// Began to climb an edge.
    Climbed,
    /// Hit by the end of a moving vehicle, at a speed in m/s, and thrown aside. Without blood: the screen goes dark
    /// and the player starts again on the platform.
    Struck {
        /// The vehicle.
        vehicle: VehicleId,
        /// How fast it was against the person, m/s.
        speed: f64,
    },
    /// Sat down.
    Sat(SeatRef),
    /// Began to get up.
    Stood,
    /// Took hold of a ladder.
    LadderTaken(LadderRef),
    /// Let go of a ladder, at either end of it.
    LadderLeft,
    /// Had fallen out of the world, or through a vehicle, and was put back where they last stood safely.
    Rescued,
    /// The vehicle they are in is gone from the world. Nothing moves until they are put somewhere.
    Lost,
}

/// A person on foot. Positions, velocities and angles are in the frame.
///
/// The yaw is around `y`, 0 looking along `+z` and growing towards `+x`: 0 is the front of a vehicle, a quarter turn its left.
/// The pitch grows upwards.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Walker {
    /// What the place and the speed are in.
    pub frame: Frame,
    /// The feet.
    pub position: DVec3,
    /// In the frame, m/s.
    pub velocity: DVec3,
    /// Where they look: 0 along `+z`, growing towards `+x`, radians.
    pub yaw: f64,
    /// Up is positive, radians.
    pub pitch: f64,
    /// From the feet to the top of the head, less when crouching or ducking.
    pub height: f64,
    /// The eyes above the feet.
    pub eye: f64,
    /// On what, or by what, they are held.
    pub mode: Mode,
    /// What the eyes are still away from where they belong, after a step or a change of frame. Dies out by itself.
    pub sway: DVec3,
    /// The same for the direction of the view.
    pub tilt: DQuat,
    pub(crate) safe: DVec3,
    pub(crate) squeeze: f64,
    /// Which way a closing door pushes: 1 out of the vehicle, -1 into it, 0 when none does.
    pub(crate) caught_side: f64,
    /// Turned sideways, since it is tight.
    pub(crate) slim: bool,
    /// Seconds of trying to walk without getting anywhere.
    pub(crate) held: f64,
    /// Seconds on something which is no floor.
    pub(crate) unsteady: f64,
    pub(crate) falling: f64,
    pub(crate) jump_held: bool,
}

impl Walker {
    /// Somebody standing somewhere.
    pub fn new(frame: Frame, position: DVec3, yaw: f64, body: &Body) -> Self {
        Self {
            frame,
            position,
            velocity: DVec3::ZERO,
            yaw,
            pitch: 0.0,
            height: body.height,
            eye: body.height - body.eye_below_top,
            mode: Mode::Ground,
            sway: DVec3::ZERO,
            tilt: DQuat::IDENTITY,
            safe: position,
            squeeze: 0.0,
            caught_side: 0.0,
            slim: false,
            held: 0.0,
            unsteady: 0.0,
            falling: 0.0,
            jump_held: false,
        }
    }

    /// Puts the person somewhere else at once, standing.
    pub fn teleport(&mut self, frame: Frame, position: DVec3, yaw: f64, body: &Body) {
        *self = Walker::new(frame, position, yaw, body);
    }

    /// Whether they stand or walk on their feet.
    pub fn is_grounded(&self) -> bool {
        matches!(self.mode, Mode::Ground)
    }

    /// The seat taken, or about to be.
    pub fn seat(&self) -> Option<SeatRef> {
        match self.mode {
            Mode::Sitting(s)
            | Mode::Shift(Shift {
                then: After::Sit(s), ..
            }) => Some(s),
            _ => None,
        }
    }

    /// The horizontal direction the person faces.
    pub fn facing(&self) -> DVec2 {
        direction(self.yaw)
    }

    /// The view: `+z` of the rotation is where the eyes look, `y` up and `x` to the left, in the frame of the person.
    pub fn eyes(&self) -> Pose {
        Pose {
            position: self.position + DVec3::Y * self.eye + self.sway,
            rotation: (self.tilt * look(self.yaw, self.pitch)).normalize(),
        }
    }

    /// The view in the world. `None` when the vehicle is gone.
    pub fn eyes_in_world(&self, world: &WalkWorld) -> Option<Pose> {
        let frame = world.pose(self.frame)?;
        Some(crate::geom::compose(&frame, &self.eyes()))
    }

    /// The feet in the world. `None` when the vehicle is gone.
    pub fn feet_in_world(&self, world: &WalkWorld) -> Option<DVec3> {
        Some(world.pose(self.frame)?.to_parent(self.position))
    }

    /// The velocity in the world, with that of the vehicle.
    pub fn velocity_in_world(&self, world: &WalkWorld) -> Option<DVec3> {
        let frame = world.pose(self.frame)?;
        Some(world.frame_velocity(self.frame, self.position)? + frame.rotation * self.velocity)
    }

    /// Measures everything from another frame. In the world nothing changes at that moment: not the feet, nor the eyes,
    /// nor the velocity. Returns whether both frames are there.
    pub fn change_frame(&mut self, to: Frame, world: &WalkWorld) -> bool {
        if to == self.frame {
            return true;
        }
        let (Some(relative), Some(new)) = (world.relative(self.frame, to), world.pose(to)) else {
            return false;
        };
        let (Some(velocity), Some(eyes)) = (self.velocity_in_world(world), self.eyes_in_world(world)) else {
            return false;
        };
        self.frame = to;
        self.position = relative.to_parent(self.position);
        self.safe = self.position;
        let of_frame = world.frame_velocity(to, self.position).unwrap_or(DVec3::ZERO);
        self.velocity = new.rotation.inverse() * (velocity - of_frame);
        let ahead = relative.rotation * (look(self.yaw, self.pitch) * DVec3::Z);
        let level = relative.rotation * lift(direction(self.yaw), 0.0);
        self.yaw = yaw_of(flat(level));
        self.pitch = math::asin(ahead.y.clamp(-1.0, 1.0));
        if let Mode::Shift(s) = &mut self.mode {
            s.from = relative.to_parent(s.from);
            s.to = relative.to_parent(s.to);
        }
        // what the eyes would jump by is kept and dies out
        self.keep_eyes(&Pose {
            position: new.to_local(eyes.position),
            rotation: new.rotation.inverse() * eyes.rotation,
        });
        true
    }

    /// Keeps the view where it was, in this frame, after the body moved or turned at once.
    pub(crate) fn keep_eyes(&mut self, was: &Pose) {
        self.sway = (was.position - self.position - DVec3::Y * self.eye).clamp_length_max(0.8);
        self.tilt = (was.rotation * look(self.yaw, self.pitch).inverse()).normalize();
        if self.tilt.w < 0.0 {
            self.tilt = -self.tilt;
        }
    }

    /// Moves the feet up or down at once, and lets the eyes follow smoothly.
    pub(crate) fn step_to(&mut self, y: f64) {
        self.sway.y = (self.sway.y + self.position.y - y).clamp(-0.5, 0.5);
        self.position.y = y;
    }

    /// How low the body bends, from 0 standing to 1 crouching.
    pub fn bend(&self, body: &Body) -> f64 {
        ((body.height - self.height) / (body.height - body.crouch_height).max(1e-6)).clamp(0.0, 1.0)
    }

    pub(crate) fn is_finite(&self) -> bool {
        self.position.is_finite()
            && self.velocity.is_finite()
            && self.yaw.is_finite()
            && self.pitch.is_finite()
            && self.sway.is_finite()
            && self.tilt.is_finite()
            && self.height.is_finite()
            && self.eye.is_finite()
            && match self.mode {
                Mode::Shift(s) => s.from.is_finite() && s.to.is_finite() && s.done.is_finite(),
                _ => true,
            }
    }

    /// The horizontal velocity.
    pub(crate) fn flat_velocity(&self) -> DVec2 {
        flat(self.velocity)
    }
}

/// The rotation which turns `+z` to where somebody with this yaw and pitch looks.
pub fn look(yaw: f64, pitch: f64) -> DQuat {
    about(DVec3::Y, yaw) * about(DVec3::X, -pitch)
}

/// An angle between -pi and pi.
pub fn wrap(angle: f64) -> f64 {
    (angle + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::VehicleWalk;
    use crate::world::VehicleMotion;
    use std::sync::Arc;

    #[test]
    fn changing_the_frame_changes_nothing_in_the_world() {
        let mut world = WalkWorld::new();
        let id = VehicleId(7);
        let motion = VehicleMotion {
            pose: Pose {
                position: DVec3::new(-88_000.0, 215.0, 64_000.0),
                rotation: DQuat::from_rotation_y(2.1) * DQuat::from_rotation_z(0.08),
            },
            velocity: DVec3::new(30.0, 0.2, -25.0),
            angular_velocity: DVec3::Y * 0.03,
            acceleration: DVec3::ZERO,
        };
        world.add_vehicle(id, Arc::new(VehicleWalk::solid(25.0, 3.0, 0.5, 4.0)), motion);
        let body = Body::default();
        let mut w = Walker::new(Frame::Vehicle(id), DVec3::new(1.2, 1.25, 9.0), 0.4, &body);
        w.velocity = DVec3::new(1.0, 0.0, 0.5);
        w.pitch = -0.2;
        let see = |w: &Walker| {
            (
                w.feet_in_world(&world).unwrap(),
                w.velocity_in_world(&world).unwrap(),
                w.eyes_in_world(&world).unwrap(),
            )
        };
        let before = see(&w);
        for to in [Frame::World, Frame::Vehicle(id)] {
            assert!(w.change_frame(to, &world));
            let after = see(&w);
            assert!((before.0 - after.0).length() < 1e-9);
            assert!((before.1 - after.1).length() < 1e-9);
            assert!((before.2.position - after.2.position).length() < 1e-9);
            assert!(before.2.rotation.angle_between(after.2.rotation) < 1e-6);
        }
        // there and back through a leaning vehicle the angles differ by a hair, and the tilt makes up for it
        assert!((w.yaw - 0.4).abs() < 0.01 && (w.pitch + 0.2).abs() < 0.02);
        assert!(!w.change_frame(Frame::Vehicle(VehicleId(8)), &world));
        assert_eq!(w.frame, Frame::Vehicle(id));
    }

    #[test]
    fn looks_where_it_should() {
        let ahead = |yaw, pitch| look(yaw, pitch) * DVec3::Z;
        assert!((ahead(0.0, 0.0) - DVec3::Z).length() < 1e-12);
        assert!((ahead(std::f64::consts::FRAC_PI_2, 0.0) - DVec3::X).length() < 1e-12);
        assert!(ahead(0.3, 0.5).y > 0.4);
        assert!(
            (look(1.0, 0.7) * DVec3::X).y.abs() < 1e-12,
            "the head doesn't lean"
        );
        assert!((wrap(7.0) - (7.0 - std::f64::consts::TAU)).abs() < 1e-12);
    }
}
