// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/devices.h
//! The section `Doors:`, which has the mirrors too.

use super::FizDef;
use super::body::listed_i32;
use super::line::Line;
use crate::macros::{data, words};

words! {
    /// Who works the doors.
    pub enum DoorControl {
        /// The passengers.
        Passenger "Passenger",
        /// Nobody: they open for the passengers, and close when the vehicle moves or after a while.
        Automatic "AutomaticCtrl",
        /// The driver.
        Driver "DriverCtrl",
        /// The conductor.
        Conductor "Conductor",
        /// The passengers, but the driver can too.
        Mixed "Mixed",
    }

    /// How a door moves.
    pub enum DoorKind {
        /// It turns on hinges.
        Rotate "Rotate",
        /// It slides along the wall.
        Shift "Shift",
        /// It folds.
        Fold "Fold",
        /// It moves out and slides along the wall.
        Plug "Plug",
    }
}

impl DoorControl {
    /// The doors answer to somebody of the crew.
    pub fn is_remote(self) -> bool {
        matches!(self, Self::Driver | Self::Conductor | Self::Mixed)
    }
}

data! {
    /// The doors and their steps.
    pub struct Doors {
        /// Who opens them.
        pub open_control: DoorControl,
        /// Who closes them.
        pub close_control: DoorControl,
        /// How fast they open [1/s or m/s, as the range is given].
        pub open_rate: f32 = 1.0,
        /// How long they wait before they open [s].
        pub open_delay: f32,
        /// How fast they close.
        pub close_rate: f32 = 1.0,
        /// How long they wait before they close [s].
        pub close_delay: f32,
        /// How they move.
        pub kind: DoorKind,
        /// How far they slide [m] or turn [deg].
        pub range: f32,
        /// How far a plug door moves out [m].
        pub range_out: f32,
        /// How long a folding door holds half way on closing [s].
        pub fold_hold: f32,
        /// The step slides out; without it, it turns.
        pub step_shifts: bool,
        /// How fast the step moves.
        pub step_rate: f32 = 0.5,
        /// How far the step moves; 0, there is none.
        pub step_range: f32,
        /// The closed doors can be locked.
        pub has_lock: bool,
        /// A signal can be given before they close.
        pub has_warning: bool,
        /// The signal is given by itself.
        pub has_auto_warning: bool,
        /// Automatic doors close after this time [s]; -1, never.
        pub auto_duration: f32 = -1.0,
        /// Automatic doors close over this speed [km/h]; -1, never.
        pub auto_velocity: f32 = -1.0,
        /// The automatic closing holds for the doors opened by the crew too.
        pub auto_include_remote: bool,
        /// Somebody of the crew has to permit the doors to be opened.
        pub permit_needed: bool,
        /// The lamp of the closed doors shows those of the whole train.
        pub closure_signal: bool,
        /// What the positions of the switch of the permit allow: 1 left, 2 right, 3 both.
        pub permit_presets: Vec<i32>,
        /// The position the switch of the permit starts at, an index of `permit_presets`; -1 without them.
        pub permit_preset: i32 = -1,
        /// The voltage they need [V].
        pub voltage: f32,
        /// They are locked over this speed [km/h].
        pub lock_speed: f64 = 10.0,
        /// They open by themselves with the button of the permit held for this long [s]; -1, they don't.
        pub open_with_permit_after: f32 = -1.0,
        /// How long the lamp of the permit blinks: 0 not at all, 1 until a door is open, 2 until no other door is, 3 always.
        pub permit_light_blinking: i32,
    }

    /// The mirrors.
    pub struct Mirrors {
        /// How far they turn [deg].
        pub max_shift: f64 = 90.0,
        /// They fold over this speed [km/h].
        pub close_velocity: f64 = 5.0,
    }
}

pub(super) fn doors(def: &mut FizDef, line: &Line) {
    let doors = &mut def.doors;
    doors.open_control = line.word("OpenCtrl").unwrap_or_default();
    doors.close_control = line.word("CloseCtrl").unwrap_or_default();
    line.set(&mut doors.auto_duration, "DoorStayOpen");
    line.set(&mut doors.auto_velocity, "DoorAutoCloseVel");
    line.set(&mut doors.auto_include_remote, "DoorAutoCloseRemote");
    line.set(&mut doors.permit_needed, "DoorNeedPermit");
    line.set(&mut doors.closure_signal, "DoorClosureSignal");
    for preset in line.list("DoorPermitList", '|') {
        doors
            .permit_presets
            .push(listed_i32(preset, 0, "DoorPermitList", line.at()));
    }
    if doors.permit_presets.is_empty() {
        line.unused(&["DoorPermitListDefault"], "there is no DoorPermitList");
    } else {
        // the positions are counted from 1 in the file
        let given = line.or("DoorPermitListDefault", 1);
        let count = i32::try_from(doors.permit_presets.len()).unwrap_or(i32::MAX);
        doors.permit_preset = count.min(given).saturating_sub(1);
    }

    line.set(&mut doors.open_rate, "OpenSpeed");
    line.set(&mut doors.open_delay, "DoorOpenDelay");
    line.set(&mut doors.close_rate, "CloseSpeed");
    line.set(&mut doors.close_delay, "DoorCloseDelay");
    line.set(&mut doors.range, "DoorMaxShiftL");
    // there is one range for both sides, and the right one is read last
    line.set(&mut doors.range, "DoorMaxShiftR");
    line.set(&mut doors.range_out, "DoorMaxShiftPlug");
    line.set(&mut doors.fold_hold, "DoorFoldHold");
    doors.kind = line.word("DoorOpenMethod").unwrap_or_default();
    line.set(&mut doors.has_warning, "DoorClosureWarning");
    line.set(&mut doors.has_auto_warning, "DoorClosureWarningAuto");
    line.set(&mut doors.has_lock, "DoorBlocked");
    line.set(&mut doors.lock_speed, "DoorLockSpeed");
    doors.voltage = line.or(
        "DoorVoltage",
        if doors.open_control.is_remote() { 24.0 } else { 0.0 },
    );

    line.set(&mut doors.step_rate, "PlatformSpeed");
    line.set(&mut doors.step_range, "PlatformMaxShift");
    // the original knows no other word, and keeps what it has for those
    if line.text("PlatformOpenMethod") == Some("Shift") {
        doors.step_shifts = true;
    }
    line.set(&mut doors.open_with_permit_after, "DoorOpenWithPermit");
    line.set(&mut doors.permit_light_blinking, "DoorsPermitLightBlinking");

    line.set(&mut def.mirrors.max_shift, "MirrorMaxShift");
    line.set(&mut def.mirrors.close_velocity, "MirrorVelClose");
}
