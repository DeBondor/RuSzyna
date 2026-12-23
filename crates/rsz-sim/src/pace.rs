// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/fixedstep.cpp
//! Frames of a fixed length whatever the pictures do, and what is drawn between two of them.

use rsz_core::Pose;
use rsz_core::glam::DVec3;

use crate::sim::FRAME;

/// The most frames made up for in a picture, at the usual speed of time.
pub const MOST_FRAMES: u32 = 10;
/// The most time which waits \[s\], at the usual speed: beyond it the simulation goes slower rather than falling behind without end.
pub const MOST_LAG: f64 = 1.0;
/// A vehicle which went farther than this in a frame was put somewhere else, and isn't drawn on the way \[m\].
pub const MOST_BLENDED: f64 = 50.0;

/// How many frames of the simulation a picture takes, and what is left of the time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plan {
    /// Frames to be done now.
    pub frames: u32,
    /// The time left for the next picture \[s\].
    pub left: f64,
}

/// The frames for the time waiting and the time of a picture \[s\], with the time going `speed` times as fast as usual; the time of
/// the picture has that in it already.
pub fn plan(waiting: f64, passed: f64, speed: f64) -> Plan {
    let speed = if speed.is_finite() { speed.max(1.0) } else { 1.0 };
    let passed = if passed.is_finite() { passed.max(0.0) } else { 0.0 };
    let time = (waiting + passed).min(MOST_LAG * speed);
    // a hair under a whole frame counts as one, or pictures of exactly 20 ms would lose one to the rounding of their sum
    let whole = (time / FRAME + 1e-9).floor();
    let frames = whole.min((f64::from(MOST_FRAMES) * speed).ceil());
    Plan {
        frames: frames as u32,
        left: (time - frames * FRAME).max(0.0),
    }
}

/// Counts out the frames, picture by picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pacer {
    waiting: f64,
}

impl Pacer {
    /// How many frames to do for a picture which took so long \[s\] of real time, with the time going so many times as fast: 0 in a
    /// pause.
    pub fn frames(&mut self, passed: f64, speed: f64) -> u32 {
        let plan = plan(self.waiting, passed * speed.max(0.0), speed);
        self.waiting = plan.left;
        plan.frames
    }

    /// How far between the last two frames a picture is drawn, 0 to 1, if it is drawn so long after its time was taken \[s\]. It shows
    /// the world a frame ago.
    pub fn fraction(&self, since: f64, speed: f64) -> f64 {
        ((self.waiting + since.max(0.0) * speed.max(0.0)) / FRAME).clamp(0.0, 1.0)
    }
}

/// The pose so far from one to the other: the place along the straight line, the turn along the shortest arc.
pub fn blend(before: &Pose, after: &Pose, fraction: f64) -> Pose {
    if fraction >= 1.0 || before.position.distance(after.position) > MOST_BLENDED {
        return *after;
    }
    let fraction = fraction.max(0.0);
    Pose {
        position: before.position.lerp(after.position, fraction),
        rotation: before.rotation.slerp(after.rotation, fraction),
    }
}

/// A point of the world which goes with a vehicle, from one pose of it to another: the camera in a cab.
pub fn carry(point: DVec3, from: &Pose, to: &Pose) -> DVec3 {
    to.to_parent(from.to_local(point))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::DQuat;

    fn frames_of(length: f64, pictures: usize) -> u32 {
        let mut pacer = Pacer::default();
        (0..pictures).map(|_| pacer.frames(length, 1.0)).sum()
    }

    fn at(position: DVec3, heading: f64) -> Pose {
        Pose {
            position,
            rotation: DQuat::from_rotation_y(heading),
        }
    }

    #[test]
    fn pictures_give_the_same_frames_at_any_rate() {
        assert_eq!(frames_of(1.0 / 30.0, 300), 500);
        assert_eq!(frames_of(1.0 / 60.0, 600), 500);
        assert!(frames_of(1.0 / 144.0, 1440).abs_diff(500) <= 1);
        assert!(frames_of(1.0 / 13.0, 130).abs_diff(500) <= 1);
        assert_eq!(frames_of(FRAME, 500), 500);
    }

    #[test]
    fn a_long_picture_is_made_up_for_little_by_little() {
        let first = plan(0.0, 0.5, 1.0);
        assert_eq!(first.frames, MOST_FRAMES);
        assert!((first.left - (0.5 - f64::from(MOST_FRAMES) * FRAME)).abs() < 1e-12);
        assert_eq!(plan(first.left, 1.0 / 60.0, 1.0).frames, MOST_FRAMES);
        assert!(plan(0.9, 0.9, 1.0).left <= MOST_LAG);
        assert_eq!((plan(0.0, 0.0, 1.0).frames, plan(0.0, -1.0, 1.0).frames), (0, 0));
        assert_eq!(plan(0.0, f64::NAN, f64::NAN), Plan::default());
    }

    #[test]
    fn with_the_time_sped_up_the_limits_go_with_it() {
        let fast = plan(0.0, 1.0, 60.0);
        assert_eq!(fast.frames, 50);
        assert!(fast.left.abs() < 1e-12);
        assert_eq!(plan(0.0, 120.0, 60.0).frames, 60 * MOST_FRAMES);
        assert!(plan(0.0, 120.0, 60.0).left <= 60.0 * MOST_LAG);
        let back = plan(30.0, 1.0 / 60.0, 1.0);
        assert!(back.frames == MOST_FRAMES && back.left <= MOST_LAG);
        assert_eq!(plan(0.0, 0.5, 0.5).frames, MOST_FRAMES);
    }

    #[test]
    fn a_picture_shows_the_world_a_frame_ago() {
        let mut pacer = Pacer::default();
        assert_eq!(pacer.frames(0.022, 1.0), 1);
        assert!((pacer.fraction(0.0, 1.0) - 0.1).abs() < 1e-9);
        // 2 ms were waiting, and the frame took 6 ms before the picture is drawn
        assert!((pacer.fraction(0.006, 1.0) - 0.4).abs() < 1e-9);
        assert!((pacer.fraction(0.006, 0.0) - 0.1).abs() < 1e-9);
        assert!((pacer.fraction(-1.0, 1.0) - 0.1).abs() < 1e-9);
        assert_eq!(pacer.fraction(1.0, 1.0), 1.0);
        assert_eq!(pacer.frames(1.0, 0.0), 0);
    }

    #[test]
    fn poses_are_blended_and_a_jump_isnt() {
        let (before, after) = (at(DVec3::ZERO, 0.0), at(DVec3::new(0.0, 0.0, 0.4), 0.02));
        let half = blend(&before, &after, 0.5);
        assert!((half.position.z - 0.2).abs() < 1e-12);
        let front = half.rotation * DVec3::Z;
        assert!((front.x.atan2(front.z) - 0.01).abs() < 1e-9);
        assert_eq!(blend(&before, &after, 1.0), after);
        let moved = at(DVec3::new(100.0, 0.0, 0.0), 0.0);
        assert_eq!(blend(&before, &moved, 0.5), moved);
    }

    #[test]
    fn the_camera_goes_with_its_vehicle() {
        let heading = std::f64::consts::FRAC_PI_2;
        let physics = at(DVec3::new(10.0, 0.0, 20.0), heading);
        let drawn = at(DVec3::new(10.0, 0.0, 19.6), heading);
        let seat = DVec3::new(15.0, 3.0, 20.0);
        let carried = carry(seat, &physics, &drawn);
        assert!((carried - DVec3::new(15.0, 3.0, 19.6)).length() < 1e-9);
        assert!((carry(seat, &physics, &physics) - seat).length() < 1e-9);
    }
}
