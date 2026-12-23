// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/controls.cpp
//! The hands on the controllers and the brakes. The position of his brake handle is here; the rest is still to be written.

use crate::driver::Driver;
use crate::unported::unported;

/// The positions of the train brake as he counts them, whatever valve there is: cut off, filling, running, and the last one
/// (`gbh_NP`, `gbh_FS`, `gbh_RP`, `gbh_MAX`).
pub(crate) const CUT_OFF: f64 = -2.0;
/// Fills the pipe at a high pressure.
#[allow(dead_code, reason = "for the second half: force.rs, engine.rs, controls.rs")]
pub(crate) const FILLING: f64 = -1.0;
/// Running: the brakes are off.
pub(crate) const RUNNING: f64 = 0.0;
/// The last position.
pub(crate) const LAST: f64 = 6.0;

unported! {
    /// More of the brake; whether there was more.
    "ai/controls.cpp: IncBrake" fn inc_brake() -> bool = false;
    /// Less of the brake; whether there was any.
    "ai/controls.cpp: DecBrake" fn dec_brake() -> bool = false;
    /// The electropneumatic brake holds.
    "ai/controls.cpp: LapBrake" fn lap_brake() -> () = ();
    /// The independent brake off.
    "ai/controls.cpp: ZeroLocalBrake" fn zero_local_brake() -> () = ();
    /// More power; whether there was more.
    "ai/controls.cpp: IncSpeed" fn inc_speed() -> bool = false;
    /// Less power; `force`: at once. Whether there was any.
    "ai/controls.cpp: DecSpeed" fn dec_speed(force: bool) -> bool = false;
    /// No power.
    "ai/controls.cpp: ZeroSpeed" fn zero_speed(force: bool) -> () = ();
    /// The controller of a trailer, and the gears of a diesel engine.
    "ai/controls.cpp: SpeedSet" fn speed_set() -> () = ();
    /// The speed control, 0 for off.
    "ai/controls.cpp: SpeedCntrl" fn set_speed_control(speed: f64) -> () = ();
    /// The levers which work by the time they are held, pressed.
    "ai/controls.cpp: SetTimeControllers" fn set_time_controllers() -> () = ();
    /// And let go.
    "ai/controls.cpp: CheckTimeControllers" fn check_time_controllers() -> () = ();
}

impl Driver {
    /// Moves the handle of the train brake to a position (`BrakeLevelSet`). The only way to do it.
    pub(crate) fn brake_level_set(&mut self, position: f64) {
        if self.braking.handle != position {
            self.braking.handle = position.clamp(CUT_OFF, LAST);
            self.timers.brake_held = 0.0;
        }
    }

    /// Moves it by so much (`BrakeLevelAdd`). Returns whether it can go on.
    pub(crate) fn brake_level_add(&mut self, change: f64) -> bool {
        self.brake_level_set(self.braking.handle + change);
        if change > 0.0 {
            self.braking.handle < LAST
        } else {
            self.braking.handle > -1.0
        }
    }
}
