// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/fixedstep.cpp
//! The world between two steps. The simulation goes in steps of a hundredth of a second and the pictures come when they come, so a
//! picture is drawn a step late, between the last two scenes.

use std::sync::Arc;

use rsz_core::Pose;
use rsz_core::glam::DVec3;

use crate::world::scene::{PlayerScene, Scene, VehicleScene, VehicleShake};

/// Whatever goes farther than this in a step was put there and didn't go, metres.
const MOST_BLENDED: f64 = 5.0;

/// The place between two poses: 0 is the first one, 1 the second.
pub fn pose(before: &Pose, after: &Pose, share: f64) -> Pose {
    if share >= 1.0 || before.position.distance(after.position) > MOST_BLENDED {
        return *after;
    }
    let share = share.max(0.0);
    Pose {
        position: before.position.lerp(after.position, share),
        rotation: before.rotation.slerp(after.rotation, share).normalize(),
    }
}

/// The same for a point.
pub fn point(before: DVec3, after: DVec3, share: f64) -> DVec3 {
    if share >= 1.0 || before.distance(after) > MOST_BLENDED {
        after
    } else {
        before.lerp(after, share.max(0.0))
    }
}

fn angle(before: f64, after: f64, share: f64) -> f64 {
    let turn =
        (after - before + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
    after - turn * (1.0 - share.clamp(0.0, 1.0))
}

/// Puts a vehicle, which is as the second scene has it, between the two.
fn vehicle(before: &VehicleScene, now: &mut VehicleScene, share: f64) {
    let (motion, shake) = (now.motion.pose, now.shake);
    let jump = before.motion.pose.position.distance(motion.position) > MOST_BLENDED;
    now.motion.pose = pose(&before.motion.pose, &motion, share);
    if !jump && share < 1.0 {
        let share = share.max(0.0);
        now.shake = VehicleShake {
            offset: before.shake.offset.lerp(shake.offset, share),
            roll: before.shake.roll + (shake.roll - before.shake.roll) * share,
            pitch: before.shake.pitch + (shake.pitch - before.shake.pitch) * share,
        };
    }
}

fn player(before: &PlayerScene, after: &PlayerScene, share: f64) -> PlayerScene {
    let mut now = *after;
    if before.frame == after.frame {
        now.feet = point(before.feet, after.feet, share);
        now.eyes.position = point(before.eyes.position, after.eyes.position, share);
        now.eyes.rotation = before
            .eyes
            .rotation
            .slerp(after.eyes.rotation, share.clamp(0.0, 1.0))
            .normalize();
        now.yaw = angle(before.yaw, after.yaw, share);
        now.pitch = before.pitch + (after.pitch - before.pitch) * share.clamp(0.0, 1.0);
        // what is left of the mouse is put on top, so it has to fit to the angles above
        now.turned = before.turned.lerp(after.turned, share.clamp(0.0, 1.0));
    }
    now
}

/// The scene `share` of the way from one to the next.
pub fn scene(before: &Arc<Scene>, after: &Arc<Scene>, share: f64) -> Arc<Scene> {
    if share >= 1.0 || Arc::ptr_eq(before, after) {
        return Arc::clone(after);
    }
    if share <= 0.0 {
        return Arc::clone(before);
    }
    let mut now = Scene::clone(after);
    now.time = before.time + (after.time - before.time) * share;
    now.moment = before.moment + (after.moment - before.moment) * share;
    now.weather.seconds = {
        let step = after.weather.seconds - before.weather.seconds;
        // not over midnight
        if (0.0..60.0).contains(&step) {
            before.weather.seconds + step * share
        } else {
            after.weather.seconds
        }
    };
    for slot in &mut now.vehicles {
        if let Some(old) = before.vehicle(slot.id) {
            vehicle(old, slot, share);
        }
    }
    for person in &mut now.people {
        let old = before.people.binary_search_by_key(&person.id, |other| other.id);
        if let Some(old) = old.ok().and_then(|place| before.people.get(place))
            && old.state.frame == person.state.frame
        {
            person.state.position = point(old.state.position, person.state.position, share);
            person.state.yaw = angle(old.state.yaw, person.state.yaw, share);
        }
    }
    if let (Some(old), Some(new)) = (&before.player, &after.player) {
        now.player = Some(player(old, new, share));
    }
    Arc::new(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::DQuat;

    fn at(x: f64, turn: f64) -> Pose {
        Pose {
            position: DVec3::new(x, 0.0, 0.0),
            rotation: DQuat::from_rotation_y(turn),
        }
    }

    #[test]
    fn a_pose_in_the_middle() {
        let middle = pose(&at(1.0, 0.0), &at(2.0, 0.2), 0.5);
        assert!((middle.position.x - 1.5).abs() < 1e-12);
        assert!(middle.rotation.angle_between(DQuat::from_rotation_y(0.1)) < 1e-9);
        assert_eq!(pose(&at(1.0, 0.0), &at(2.0, 0.2), 1.0), at(2.0, 0.2));
    }

    #[test]
    fn a_jump_is_not_blended() {
        let after = at(100.0, 1.0);
        assert_eq!(pose(&at(0.0, 0.0), &after, 0.1), after);
    }

    #[test]
    fn angles_go_the_short_way() {
        let (a, b) = (3.1, -3.1);
        let middle = angle(a, b, 0.5);
        assert!((middle.rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI).abs() < 1e-9);
        assert!((angle(0.2, 0.4, 0.25) - 0.25).abs() < 1e-12);
    }

    #[test]
    fn the_same_scene_is_not_copied() {
        let scene_a = Arc::new(Scene::default());
        let scene_b = Arc::new(Scene {
            time: 1.0,
            ..Scene::default()
        });
        assert!(Arc::ptr_eq(&scene(&scene_a, &scene_b, 1.0), &scene_b));
        assert!(Arc::ptr_eq(&scene(&scene_a, &scene_b, 0.0), &scene_a));
        assert!((scene(&scene_a, &scene_b, 0.5).time - 0.5).abs() < 1e-12);
    }
}
