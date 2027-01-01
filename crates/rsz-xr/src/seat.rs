// SPDX-License-Identifier: MPL-2.0
//! Seated VR recentering and vertical seat-height adjustment.
//!
//! Recentering locks the current head position and horizontal yaw as the new origin while
//! deliberately keeping pitch and roll level with gravity so the cab horizon never tilts.
//! Seat height shifts eyes and controllers together along `+Y`.

use glam::{DQuat, DVec3};
use rsz_core::Pose;

/// Minimum and maximum vertical seat-height adjustment, metres.
pub const SEAT_HEIGHT_LIMIT: f64 = 0.6;

/// Reference offset applied to raw headset and controller poses for seated play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatFrame {
    /// Latest raw head pose seen from the headset (used when [`Self::recenter`] is called).
    last_raw_head: Pose,
    /// Captured raw head translation at recentering.
    origin_position: DVec3,
    /// Inverse horizontal yaw rotation captured at recentering.
    inv_origin_yaw: DQuat,
    /// Player's vertical seat height offset in metres (`+Y` up).
    seat_height: f64,
}

impl Default for SeatFrame {
    fn default() -> Self {
        Self {
            last_raw_head: Pose::IDENTITY,
            origin_position: DVec3::ZERO,
            inv_origin_yaw: DQuat::IDENTITY,
            seat_height: 0.0,
        }
    }
}

impl SeatFrame {
    /// Creates a default seat frame with zero offset.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the latest raw head pose reported by the runtime.
    pub fn observe_head(&mut self, raw_head: Pose) {
        if raw_head.position.is_finite()
            && raw_head.rotation.is_finite()
            && raw_head.rotation.length_squared() > 1e-6
        {
            self.last_raw_head = Pose {
                position: raw_head.position,
                rotation: raw_head.rotation.normalize(),
            };
        }
    }

    /// Sets the current head position and horizontal yaw as the seated center.
    ///
    /// Pitch and roll are intentionally ignored so the world horizon stays horizontal.
    pub fn recenter(&mut self) {
        self.origin_position = self.last_raw_head.position;
        let forward = self.last_raw_head.rotation * DVec3::NEG_Z;
        // Project forward vector onto the horizontal XZ plane; fall back to current yaw if looking straight up/down.
        let horiz = DVec3::new(forward.x, 0.0, forward.z);
        if horiz.length_squared() > 1e-8 {
            // In right-handed coordinates (+X right, +Y up, -Z forward), yaw around +Y turns -Z toward -X.
            let yaw = (-horiz.x).atan2(-horiz.z);
            self.inv_origin_yaw = DQuat::from_rotation_y(-yaw);
        }
    }

    /// Clears recentering back to the runtime's native origin while keeping seat height.
    pub fn reset_recenter(&mut self) {
        self.origin_position = DVec3::ZERO;
        self.inv_origin_yaw = DQuat::IDENTITY;
    }

    /// Current vertical seat-height adjustment, metres.
    pub fn seat_height(&self) -> f64 {
        self.seat_height
    }

    /// Sets the vertical seat-height adjustment in metres, clamped to `[-0.6, 0.6]`.
    pub fn set_seat_height(&mut self, metres: f64) {
        if metres.is_finite() {
            self.seat_height = metres.clamp(-SEAT_HEIGHT_LIMIT, SEAT_HEIGHT_LIMIT);
        }
    }

    /// Moves the seat up (`delta > 0`) or down (`delta < 0`) by `delta` metres.
    pub fn adjust_seat_height(&mut self, delta: f64) {
        if delta.is_finite() {
            self.set_seat_height(self.seat_height + delta);
        }
    }

    /// Transforms a raw headset-space pose (head, eye, or controller) into the recentered,
    /// seat-adjusted cab frame.
    pub fn apply(&self, raw: Pose) -> Pose {
        let pos = if raw.position.is_finite() {
            raw.position
        } else {
            DVec3::ZERO
        };
        let rot = if raw.rotation.is_finite() && raw.rotation.length_squared() > 1e-6 {
            raw.rotation.normalize()
        } else {
            DQuat::IDENTITY
        };
        let shifted = pos - self.origin_position;
        let rotated = self.inv_origin_yaw * shifted;
        Pose {
            position: rotated + DVec3::Y * self.seat_height,
            rotation: (self.inv_origin_yaw * rot).normalize(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

    #[test]
    fn recenter_zeroes_position_and_yaw_while_preserving_pitch_and_roll() {
        let mut seat = SeatFrame::new();
        let yaw = FRAC_PI_2;
        let pitch = 0.25;
        let roll = -0.15;
        let raw_head = Pose {
            position: DVec3::new(0.4, 1.25, -0.3),
            rotation: DQuat::from_rotation_y(yaw)
                * DQuat::from_rotation_x(pitch)
                * DQuat::from_rotation_z(roll),
        };
        seat.observe_head(raw_head);
        seat.recenter();

        let recentered = seat.apply(raw_head);
        assert!(recentered.position.length() < 1e-9, "{:?}", recentered.position);

        // Forward vector should now have zero horizontal X component (facing straight along -Z)
        // while keeping the exact same pitch elevation!
        let fwd = recentered.rotation * DVec3::NEG_Z;
        assert!(fwd.x.abs() < 1e-9, "yaw was not cancelled: {fwd:?}");
        assert!(fwd.z < 0.0, "must still look forward: {fwd:?}");
        let expected_fwd = DQuat::from_rotation_x(pitch) * DVec3::NEG_Z;
        assert!((fwd.y - expected_fwd.y).abs() < 1e-9);
    }

    #[test]
    fn recenter_preserves_ipd_between_eyes() {
        let mut seat = SeatFrame::new();
        let yaw = FRAC_PI_4;
        let rot = DQuat::from_rotation_y(yaw);
        let head = Pose {
            position: DVec3::new(0.2, 1.1, 0.5),
            rotation: rot,
        };
        let left_raw = Pose {
            position: head.to_parent(DVec3::new(-0.032, 0.0, 0.0)),
            rotation: rot,
        };
        let right_raw = Pose {
            position: head.to_parent(DVec3::new(0.032, 0.0, 0.0)),
            rotation: rot,
        };
        seat.observe_head(head);
        seat.recenter();

        let left = seat.apply(left_raw);
        let right = seat.apply(right_raw);
        assert!((left.position - DVec3::new(-0.032, 0.0, 0.0)).length() < 1e-9);
        assert!((right.position - DVec3::new(0.032, 0.0, 0.0)).length() < 1e-9);
    }

    #[test]
    fn seat_height_shifts_and_clamps_safely() {
        let mut seat = SeatFrame::new();
        seat.adjust_seat_height(0.15);
        assert!((seat.seat_height() - 0.15).abs() < 1e-9);
        let moved = seat.apply(Pose::IDENTITY);
        assert!((moved.position - DVec3::new(0.0, 0.15, 0.0)).length() < 1e-9);

        seat.set_seat_height(5.0);
        assert_eq!(seat.seat_height(), SEAT_HEIGHT_LIMIT);
        seat.set_seat_height(-5.0);
        assert_eq!(seat.seat_height(), -SEAT_HEIGHT_LIMIT);
        seat.set_seat_height(f64::NAN);
        assert_eq!(seat.seat_height(), -SEAT_HEIGHT_LIMIT);
    }
}
