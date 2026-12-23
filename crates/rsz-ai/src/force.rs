// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/force.cpp
//! The power and the brakes for the acceleration he wants. Still to be written.

use crate::unported::unported;

unported! {
    /// Power, brakes, relays, the releaser and the pipe. `control_handles` of [`crate::situation`] is a part of it.
    "ai/force.cpp: control_tractive_and_braking_force" fn control_tractive_and_braking_force() -> () = ();
    /// What the driver of a road vehicle asks for, given to the vehicle until his next look.
    "ai/force.cpp: handRoadDemand" fn hand_road_demand() -> () = ();
}
