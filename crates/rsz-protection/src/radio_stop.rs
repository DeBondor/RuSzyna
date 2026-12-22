// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/securitysystem.cpp
// (Vehicle::RadiostopSwitch, Vehicle::SecuritySystemCheck), vehicle/dynamic/update.cpp (TDynamicObject::RadioStop)
//! The radio-stop (Radiostop): the emergency brake a call by the radio applies.

use serde::{Deserialize, Serialize};

/// \[m/s\] under it the brake may be released.
const STANDSTILL: f64 = 0.1;

/// The radio-stop of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RadioStop {
    braking: bool,
}

impl RadioStop {
    /// The emergency brake is applied.
    pub fn is_braking(&self) -> bool {
        self.braking
    }

    /// A call to stop comes to a vehicle which has a train brake with a driver's valve or hasn't. Returns whether anything
    /// changed. The caller checks the vehicle hears it: [`crate::SecurityConfig::radio_stop`], the radio on and its fuse
    /// closed.
    pub fn apply(&mut self, has_train_brake: bool) -> bool {
        let changes = has_train_brake && !self.braking;
        self.braking |= changes;
        changes
    }

    /// The brake released, once the train stands: `speed` \[m/s\], signed. Returns whether it was allowed.
    pub fn release(&mut self, has_train_brake: bool, speed: f64) -> bool {
        let allowed = has_train_brake && speed.abs() < STANDSTILL;
        if allowed {
            self.braking = false;
        }
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_brakes_until_released_at_a_standstill() {
        let mut stop = RadioStop::default();
        assert!(!stop.apply(false));
        assert!(!stop.is_braking());
        assert!(stop.apply(true));
        assert!(!stop.apply(true));
        assert!(!stop.release(true, -5.0));
        assert!(stop.is_braking());
        assert!(stop.release(true, 0.05));
        assert!(!stop.is_braking());
    }
}
