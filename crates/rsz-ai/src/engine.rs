// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/engine.cpp
//! Starting the vehicle and shutting it down. Still to be written.

use crate::unported::unported;

unported! {
    /// Switches everything on, step by step; whether the vehicle is ready to go. Sets `power.engine_active`, `flags.active`, and
    /// tells of standing without voltage ([`crate::power_stall`]).
    "ai/engine.cpp: PrepareEngine" fn prepare_engine() -> bool = false;
    /// Switches everything off; whether it is done.
    "ai/engine.cpp: ReleaseEngine" fn release_engine() -> bool = false;
}
