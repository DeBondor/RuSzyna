// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (updateWheelAngles), vehicle/dynamic/animations.cpp (slottedlever_angle)
//! The turning of the wheels, and of the levers a pin on their coupling rod moves.

use std::f64::consts::PI;

use rsz_core::math;
use rsz_vehicle_def::mmd::{SlottedLever, WheelKind};
use serde::{Deserialize, Serialize};

use crate::num::circular;

/// How far the wheels are turned \[deg\], from 0 to 360, the way the vehicle goes towards its front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WheelAngles {
    /// Of the diameter of the leading wheels.
    pub leading: f64,
    /// The driving wheels, and all those of a vehicle with one diameter; they may slip.
    pub driving: f64,
    /// Of the diameter of the trailing wheels.
    pub trailing: f64,
}

/// A turn in so many seconds of a wheel which rolls \[deg\].
fn rolled(speed: f64, dt: f64, diameter: f32) -> f64 {
    let diameter = f64::from(diameter);
    if diameter > 0.0 {
        360.0 / PI * speed * dt / diameter
    } else {
        0.0
    }
}

impl WheelAngles {
    /// Turns the wheels of a vehicle which goes at a speed towards its front \[m/s\], its driving wheels at so many revolutions
    /// a second.
    pub fn turn(&mut self, wheels: &rsz_vehicle_def::fiz::Wheels, speed: f64, revolutions: f64, dt: f64) {
        self.leading = circular(self.leading + rolled(speed, dt, wheels.leading_diameter), 360.0);
        self.driving = circular(self.driving + revolutions * dt * 360.0, 360.0);
        self.trailing = circular(self.trailing + rolled(speed, dt, wheels.trailing_diameter), 360.0);
    }

    /// The angle of the wheels of a kind \[deg\].
    pub fn of(&self, kind: WheelKind) -> f64 {
        match kind {
            WheelKind::Driving => self.driving,
            WheelKind::Leading => self.leading,
            WheelKind::Trailing => self.trailing,
        }
    }
}

/// The angle of a lever with a slot \[deg\] for that of the wheel which drives its coupling rod. All points of the rod move along
/// circles of the radius of the crank, and the lever follows the pin which slides in its slot.
pub fn slotted_lever_angle(lever: &SlottedLever, wheel: f64) -> f64 {
    let angle = wheel.to_radians();
    let (sin, cos) = (math::sin(angle), math::cos(angle));
    let [up, forward] = lever.crank;
    let crank = [up * cos - forward * sin, up * sin + forward * cos];
    let pin = [0, 1].map(|axis| lever.pin[axis] - lever.crank[axis] + crank[axis]);
    // against the pose in the model, which goes with the wheel at 0
    (math::atan2(pin[1], pin[0]) - math::atan2(lever.pin[1], lever.pin[0])).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::{near, near_eps};

    #[test]
    fn a_wheel_turns_once_over_its_circumference() {
        let wheels = rsz_vehicle_def::fiz::Wheels {
            leading_diameter: 1.0,
            trailing_diameter: 0.5,
            ..rsz_vehicle_def::fiz::Wheels::default()
        };
        let mut angles = WheelAngles::default();
        // a quarter of the way round of the leading ones, half of that of the trailing ones; the driving ones slip
        angles.turn(&wheels, 0.25 * PI, 2.1, 1.0);
        assert!(
            near(angles.leading, 90.0)
                && near(angles.trailing, 180.0)
                && near_eps(angles.driving, 36.0, 1e-9)
        );
        angles.turn(&wheels, -0.5 * PI, -0.2, 1.0);
        assert!(near(angles.leading, 270.0) && near(angles.of(WheelKind::Leading), 270.0));
        assert!(near_eps(angles.of(WheelKind::Driving), 324.0, 1e-9));
        let broken = rsz_vehicle_def::fiz::Wheels {
            leading_diameter: 0.0,
            ..wheels
        };
        angles.turn(&broken, 1.0, 0.0, 1.0);
        assert!(near(angles.leading, 270.0));
    }

    #[test]
    fn a_lever_goes_to_and_fro_with_the_crank() {
        let lever = SlottedLever {
            name: "lever".into(),
            axle: 0,
            crank: [0.1, 0.0],
            pin: [0.5, 0.0],
        };
        assert_eq!(slotted_lever_angle(&lever, 0.0), 0.0);
        // a quarter of a turn on the pin is 0.4 m up and 0.1 m forward of the axis of the lever
        assert!(near(
            slotted_lever_angle(&lever, 90.0),
            0.25f64.atan().to_degrees()
        ));
        assert!(near_eps(slotted_lever_angle(&lever, 180.0), 0.0, 1e-9));
        assert!(near(
            slotted_lever_angle(&lever, 270.0),
            -slotted_lever_angle(&lever, 90.0)
        ));
    }
}
