// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivermode.cpp, vehicle/Camera.cpp
//! Applies a vehicle's cab shake to an eye pose inside it.

use rsz_core::Pose;
use rsz_core::glam::{DMat3, DQuat, DVec3};

use crate::world::scene::VehicleShake;

/// How far ahead the point is the eyes stay on while the head is moved, metres (`Camera.LookAt`).
const LOOKED_AT: f64 = 5.0;

/// Moves and tilts a camera inside a vehicle by its shake, scaled by `strength` (0 to 1).
///
/// The offset is applied in the vehicle's frame with the multipliers of `driver_mode::update` (`1.5, 2.0, 1.5`).
/// The pitch and roll act in the camera's own axes (`-0.5 * pitch` about `x`, then `roll` about `z`, matching
/// `TCamera::SetMatrix`), so roll turns the view about the line of sight wherever the head is turned. The eyes stay on a point 5 m
/// ahead in the vehicle as the head moves, behind it for a driver in the rear cab (`rear`).
pub fn apply(
    vehicle_pose: &Pose,
    shake: VehicleShake,
    strength: f64,
    rear: bool,
    position: &mut DVec3,
    rotation: &mut DQuat,
) {
    let strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if strength <= 0.0 {
        return;
    }
    let local = DVec3::new(1.5 * shake.offset.x, 2.0 * shake.offset.y, 1.5 * shake.offset.z) * strength;
    *position += vehicle_pose.rotation * local;
    let ahead = DVec3::Z * if rear { -LOOKED_AT } else { LOOKED_AT };
    if local != DVec3::ZERO {
        let swing = looking(ahead - local) * looking(ahead).inverse();
        *rotation = (vehicle_pose.rotation * swing * vehicle_pose.rotation.inverse() * *rotation).normalize();
    }
    let roll = shake.roll * strength;
    let pitch = -0.5 * shake.pitch * strength;
    if roll != 0.0 || pitch != 0.0 {
        *rotation = (*rotation * DQuat::from_rotation_x(pitch) * DQuat::from_rotation_z(roll)).normalize();
    }
}

/// A camera which looks along `way` with its head up, as `glm::lookAt` has it.
pub(super) fn looking(way: DVec3) -> DQuat {
    let back = -way.normalize();
    let right = DVec3::Y.cross(back).normalize();
    DQuat::from_mat3(&DMat3::from_cols(right, back.cross(right), back))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rsz_core::glam::dcamera::rh::view::look_at_mat4;
    use rsz_core::glam::{DMat4, DQuat, DVec2, DVec3};
    use rsz_core::{Frame, Pose, VehicleId};
    use rsz_walk::{Avatar, VehicleMotion};

    use super::apply;
    use crate::camera::{CameraMan, Moves, View};
    use crate::content::vehicle::VehicleKind;
    use crate::world::scene::{PlayerScene, Scene, VehicleScene, VehicleShake};

    fn close(a: DVec3, b: DVec3, eps: f64) {
        assert!((a - b).length() < eps, "{a} != {b}");
    }

    fn vehicle_scene(pose: Pose, shake: VehicleShake, yaw: f64, pitch: f64) -> Scene {
        let kind = Arc::new(VehicleKind {
            folder: "dynamic/test/".into(),
            type_name: "cab".into(),
            skin: None,
            load: None,
            def: rsz_vehicle_def::VehicleDef::default(),
            models: Vec::new(),
            loads: Default::default(),
            marks: 0,
        });
        let id = VehicleId(1);
        Scene {
            vehicles: vec![VehicleScene {
                id,
                name: "CAB-1".into(),
                kind,
                motion: VehicleMotion::at(pose),
                shake,
                parts: Arc::from([]),
                doors: Arc::from([]),
                coupled: [None; 2],
                lamps: Arc::from([]),
                works: Arc::default(),
            }],
            player: Some(PlayerScene {
                frame: Frame::Vehicle(id),
                feet: DVec3::new(0.0, 0.8, 4.0),
                eyes: Pose {
                    position: DVec3::new(0.0, 2.0, 4.0),
                    rotation: rsz_walk::person::look(yaw, pitch),
                },
                yaw,
                pitch,
                avatar: Avatar::default(),
                seat: 0.45,
                turned: DVec2::ZERO,
                usable: None,
                torch: false,
                blackout: 0.0,
            }),
            ..Scene::default()
        }
    }

    /// Ported from C++ `tests/unit/test_camera.cpp` (#414): roll leaves the line of sight level out of side windows
    /// and tilts `up` towards camera left by the roll angle.
    #[test]
    fn roll_leaves_view_out_of_side_window_level() {
        // vehicle heading north-east on level track (+Z is front)
        let heading = std::f64::consts::FRAC_PI_4;
        let pose = Pose {
            position: DVec3::new(10.0, 2.0, -5.0),
            rotation: DQuat::from_rotation_y(heading),
        };
        let left = pose.rotation * DVec3::X;
        let mut camera = CameraMan::default();

        for head in [-1.0_f64, 1.0] {
            let yaw = head * std::f64::consts::FRAC_PI_2;
            let level = camera.shoot(
                &vehicle_scene(pose, VehicleShake::default(), yaw, 0.0),
                &Moves::default(),
                DVec2::ZERO,
                false,
                0.01,
                &|_, _| f64::INFINITY,
            );
            let level_up = level.rotation * DVec3::Y;
            let level_right = level.rotation * DVec3::X;
            for roll in [0.1_f64, -0.15] {
                let shake = VehicleShake {
                    offset: DVec3::ZERO,
                    roll,
                    pitch: 0.0,
                };
                let rolled = camera.shoot(
                    &vehicle_scene(pose, shake, yaw, 0.0),
                    &Moves::default(),
                    DVec2::ZERO,
                    false,
                    0.01,
                    &|_, _| f64::INFINITY,
                );
                close(rolled.position, level.position, 1e-12);
                close(rolled.ahead(), head * left, 1e-9);
                assert!(rolled.ahead().y.abs() < 1e-9);
                let up = rolled.rotation * DVec3::Y;
                let right = rolled.rotation * DVec3::X;
                close(up, roll.cos() * level_up - roll.sin() * level_right, 1e-9);
                close(right, roll.cos() * level_right + roll.sin() * level_up, 1e-9);
                assert!(up.dot(rolled.ahead()).abs() < 1e-9);
                assert!((up.y - roll.cos()).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn offset_pitch_and_strength_match_original_and_zero_disables_all() {
        let pose = Pose {
            position: DVec3::new(100.0, 1.0, 200.0),
            rotation: DQuat::from_rotation_y(0.6),
        };
        let shake = VehicleShake {
            offset: DVec3::new(0.02, -0.015, 0.01),
            roll: 0.04,
            pitch: 0.06,
        };
        let still = vehicle_scene(pose, VehicleShake::default(), 0.0, 0.0);
        let shaken = vehicle_scene(pose, shake, 0.0, 0.0);

        let mut camera = CameraMan::default();
        let base = camera.shoot(&still, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });
        let full = camera.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });

        let expected_offset = pose.rotation * DVec3::new(1.5 * 0.02, 2.0 * -0.015, 1.5 * 0.01);
        close(full.position - base.position, expected_offset, 1e-12);
        // the matrix of the original: the head looks from its shaken place at a point which isn't, then come the angles
        let of_original = |strength: f64| {
            let eye = base.position + strength * expected_offset;
            let at = base.position + pose.rotation * DVec3::Z * 5.0;
            let view = DMat4::from_rotation_z(-strength * shake.roll)
                * DMat4::from_rotation_x(strength * 0.5 * shake.pitch)
                * look_at_mat4(eye, at, DVec3::Y);
            view.inverse()
        };
        let same = |shot: &crate::camera::Shot, strength: f64| {
            let original = of_original(strength);
            for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
                close(shot.rotation * axis, original.transform_vector3(axis), 1e-9);
            }
        };
        same(&full, 1.0);

        // half strength scales offset and angles cleanly
        camera.set_cab_shake(0.5);
        let half = camera.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });
        close(half.position - base.position, 0.5 * expected_offset, 1e-12);
        same(&half, 0.5);

        // zero turns all shake completely off
        camera.set_cab_shake(0.0);
        let off = camera.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });
        assert_eq!(off.position, base.position);
        assert_eq!(off.rotation, base.rotation);
    }

    #[test]
    fn external_views_do_not_shake_while_inside_views_do() {
        let pose = Pose {
            position: DVec3::new(0.0, 0.0, 0.0),
            rotation: DQuat::IDENTITY,
        };
        let shake = VehicleShake {
            offset: DVec3::new(0.03, 0.02, -0.01),
            roll: 0.05,
            pitch: 0.04,
        };
        let still = vehicle_scene(pose, VehicleShake::default(), 0.0, 0.0);
        let shaken = vehicle_scene(pose, shake, 0.0, 0.0);

        for view in [
            View::Front,
            View::Rear,
            View::Bogie,
            View::Orbit,
            View::Above,
            View::Coupling,
            View::Trackside,
            View::Free,
        ] {
            let mut a = CameraMan::default();
            let mut b = CameraMan::default();
            a.set_view(view);
            b.set_view(view);
            let s1 = a.shoot(&still, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
                f64::INFINITY
            });
            let s2 = b.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
                f64::INFINITY
            });
            assert_eq!(s1.position, s2.position, "external view {view:?} moved");
            assert_eq!(s1.rotation, s2.rotation, "external view {view:?} rotated");
        }

        // Behind view inside a vehicle also shakes, unless cab_shake is 0
        let mut a = CameraMan::default();
        let mut b = CameraMan::default();
        a.set_view(View::Behind);
        b.set_view(View::Behind);
        let s1 = a.shoot(&still, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });
        let s2 = b.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });
        assert!((s2.position - s1.position).length() > 0.01);
        b.set_cab_shake(0.0);
        let s3 = b.shoot(&shaken, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| {
            f64::INFINITY
        });
        assert_eq!(s1.position, s3.position);
        assert_eq!(s1.rotation, s3.rotation);
    }

    #[test]
    fn the_eyes_stay_on_a_point_ahead_of_the_cab() {
        let shake = VehicleShake {
            offset: DVec3::new(0.02, 0.01, 0.0),
            ..VehicleShake::default()
        };
        for (rear, ahead) in [(false, 5.0), (true, -5.0)] {
            let eye = DVec3::new(1.0, 2.0, 3.0);
            let (mut position, mut rotation) = (eye, super::looking(DVec3::Z * ahead));
            apply(&Pose::IDENTITY, shake, 1.0, rear, &mut position, &mut rotation);
            close(position, eye + DVec3::new(0.03, 0.02, 0.0), 1e-12);
            let seen = rotation.inverse() * (eye + DVec3::Z * ahead - position);
            assert!(
                seen.x.abs() < 1e-9 && seen.y.abs() < 1e-9 && seen.z < -4.9,
                "{seen}"
            );
        }
    }

    #[test]
    fn non_finite_strength_is_treated_as_zero() {
        let mut pos = DVec3::new(1.0, 2.0, 3.0);
        let mut rot = DQuat::IDENTITY;
        let shake = VehicleShake {
            offset: DVec3::ONE,
            roll: 0.2,
            pitch: 0.2,
        };
        apply(&Pose::IDENTITY, shake, f64::NAN, false, &mut pos, &mut rot);
        assert_eq!(pos, DVec3::new(1.0, 2.0, 3.0));
        assert_eq!(rot, DQuat::IDENTITY);
    }
}
