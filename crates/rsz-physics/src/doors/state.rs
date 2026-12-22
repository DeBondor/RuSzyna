// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/devices.h (door_data), vehicle/doorwings.h (fold_state)
//! The doors: what they keep from step to step.

use crate::types::BySide;
use crate::types::state_macro::state;

state! {
    /// A folding door on its way (`door_wings::fold_state`).
    pub struct Fold {
        /// A move was begun.
        pub begun: bool,
        /// The last move opens.
        pub opening: bool,
        /// The move had its hold half way, or has none.
        pub hold_done: bool = true,
        /// The time left of the hold \[s\].
        pub hold_left: f32,
        /// The angle the wings rock by while they hold \[rad\], only for the eye.
        pub rock: f32,
        /// The time of opening \[s\].
        pub open_time: f32,
        /// The time of closing \[s\].
        pub close_time: f32,
        /// The time of the hold \[s\].
        pub hold_time: f32,
        /// How far the wings rock \[rad\].
        pub rock_amplitude: f32,
        /// How often \[rad/s\].
        pub rock_frequency: f32,
        /// Where the rocking starts \[rad\].
        pub rock_phase: f32,
    }

    /// The door of a side (`basic_door`).
    pub struct Door {
        /// It may be opened.
        pub open_permit: bool,
        /// Someone at the door opens it.
        pub local_open: bool,
        /// Someone at the door closes it.
        pub local_close: bool,
        /// It is opened from the cab.
        pub remote_open: bool,
        /// It is closed from the cab.
        pub remote_close: bool,
        /// How long until a door which closes by itself does \[s\], under 0 not counting.
        pub auto_timer: f32 = -1.0,
        /// How long until it starts closing \[s\].
        pub close_delay: f32,
        /// How long until it starts opening \[s\].
        pub open_delay: f32,
        /// How far it is open, in the units of the range of the definition.
        pub position: f32,
        /// The folding of a folding door.
        pub fold: Fold,
        /// How far the step is out.
        pub step_position: f32,
        /// The door and the step are closed.
        pub closed: bool = true,
        /// The door is closed, whatever the step.
        pub door_closed: bool = true,
        /// The door is closing.
        pub closing: bool,
        /// The door is opening.
        pub opening: bool,
        /// The door is fully open.
        pub open: bool,
        /// The step goes in.
        pub step_folding: bool,
        /// The step goes out.
        pub step_unfolding: bool,
    }

    /// All the doors (`door_data`).
    pub struct DoorState {
        /// The lock is switched on in the cab.
        pub lock_enabled: bool = true,
        /// The step may go out.
        pub step_enabled: bool = true,
        /// The passengers can't work the doors.
        pub remote_only: bool,
        /// The position of the switch of the permits; starts with that of the definition.
        pub permit_preset: i32 = -1,
        /// The doors of each side.
        pub sides: BySide<Door>,
        /// The lock holds them.
        pub locked: bool,
    }
}
