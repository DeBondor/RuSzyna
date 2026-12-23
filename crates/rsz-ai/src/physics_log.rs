// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/physicslog.cpp, vehicle/ai/situation.cpp (update_logs)
//! The log of the physics of a vehicle. Still to be written: a line goes out as [`crate::told::Told::PhysicsLog`].

use crate::unported::unported;

unported! {
    /// A line every 0.05 s, if the log is on; `timers.log` is for it.
    "ai/situation.cpp: update_logs" fn update_logs(dt: f64) -> () = ();
}
