// SPDX-License-Identifier: MPL-2.0
//! Everything the player can set about the devices, and the TOML file it is kept in.
//!
//! ```toml
//! layout = "laptop"             # the keys to start from; "standard" if left out
//!
//! [common.keys]                 # at the controls and on foot
//! map = "f10"
//!
//! [driving.keys]                # at the controls
//! alerteracknowledge = ["space", "shift+space"]
//! reverserincrease = []         # no key at all
//!
//! [walking.keys]
//! jump = "space"
//!
//! [mouse]
//! sensitivity = 1.5
//!
//! [cab_controls]                # what the left and the right mouse button do on a control
//! horn_bt = ["hornlowactivate", "hornhighactivate"]
//!
//! [[pad]]
//! device = "xbox"               # a part of its name; left out for any device
//! [pad.axes.left_x]
//! dead_zone = 0.2
//! power = 1.5                   # the curve; or `points` or `polynomial`
//! [pad.driving.buttons]
//! south = "alerteracknowledge"
//! left_bumper = "mode"
//! [pad.driving.axes]
//! left_x = { value = "movehorizontal", param = 1 }
//! [pad.driving.with.left_bumper] # the axes while that button is held
//! left_y = { positive = "trainbrakeincrease", negative = "trainbrakedecrease" }
//!
//! [desk]
//! enabled = true
//! port = "COM3"
//! baud = 115200
//! train_brake = { min = 0, max = 65535 }
//! [[desk.switch]]
//! pin = 7
//! impulse = "alerteracknowledge"
//!
//! [card]                        # a desk with a PoKeys55 card
//! enabled = true
//! levers = [[-2, 8], [], [0, 1]] # factors of a polynomial: train brake, independent brake, controller
//! needle_ends = [10, 10, 10, 5000, 400, 400, 200]
//!
//! [keyboard]
//! lock_lamps = "resistors"      # what Caps Lock and Scroll Lock show: "off", "resistors" or "shp"
//!
//! [programs]                    # other programs on this computer
//! enabled = true
//! port = 40755
//!
//! [head_tracking]
//! enabled = true
//! source = "opentrack"          # or "joystick", with `device`, `movement_axes` and `rotation_axes`
//! port = 4242
//! from_network = false          # hears only this computer
//! smoothing = 0.05
//! rotation_scale = [1.5, 1, 1]  # yaw, pitch and roll
//!
//! [motion]                      # a moving seat
//! enabled = true
//! protocol = "udp"
//! address = "192.168.1.7"
//! port = 4123
//! ```
//!
//! The file has only what differs from the defaults. A key given in it is taken away from the defaults which have it.

mod extra;
mod read;
mod update;
mod write;

pub use update::UpdateError;

use crate::action::Context;
use crate::bindings::{KeyMap, Overlap, overlaps};
use crate::cab_controls::cab_control;
use crate::command::Command;
use crate::desk::DeskSettings;
use crate::gamepad::PadConfig;
use crate::head::HeadSettings;
use crate::layout::KeyLayout;
use crate::lock_lamps::LockLamps;
use crate::motion::MotionSettings;
use crate::pokeys::CardSettings;
use crate::programs::ProgramSettings;
use crate::warning::Warning;
use std::collections::BTreeMap;

/// The settings of the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseSettings {
    /// Multiplies the turn of the view.
    pub sensitivity: f64,
    /// Moving the mouse away looks down.
    pub invert_y: bool,
    /// The time between two repeats of a control held with the mouse, in seconds.
    pub repeat_interval: f64,
    /// The wheel works the control under the pointer; beside the controls, or without this, what the keys give it.
    pub wheel_on_controls: bool,
}

impl Default for MouseSettings {
    fn default() -> Self {
        Self {
            sensitivity: 1.0,
            invert_y: false,
            repeat_interval: 0.075,
            wheel_on_controls: true,
        }
    }
}

/// Everything the player can set about the devices.
#[derive(Clone, Debug, PartialEq)]
pub struct InputConfig {
    layout: KeyLayout,
    driving: KeyMap,
    walking: KeyMap,
    /// The mouse.
    pub mouse: MouseSettings,
    /// The commands for the left and the right button which replace those of [`cab_control`], by the label without a colon.
    pub cab_controls: BTreeMap<String, [Option<Command>; 2]>,
    /// The settings for kinds of gamepads. A device none of them is for has [`PadConfig::default`].
    pub pads: Vec<PadConfig>,
    /// The desk on a serial port.
    pub desk: DeskSettings,
    /// Moving the view with the head.
    pub head: HeadSettings,
    /// The motion platform.
    pub motion: MotionSettings,
    /// The desk with a PoKeys55 card.
    pub card: CardSettings,
    /// What Caps Lock and Scroll Lock show.
    pub lock_lamps: LockLamps,
    /// Whether other programs are let in.
    pub programs: ProgramSettings,
}

impl Default for InputConfig {
    fn default() -> Self {
        let layout = KeyLayout::default();
        Self {
            layout,
            driving: layout.keys(Context::Driving),
            walking: layout.keys(Context::Walking),
            mouse: MouseSettings::default(),
            cab_controls: BTreeMap::new(),
            pads: Vec::new(),
            desk: DeskSettings::default(),
            head: HeadSettings::default(),
            motion: MotionSettings::default(),
            card: CardSettings::default(),
            lock_lamps: LockLamps::default(),
            programs: ProgramSettings::default(),
        }
    }
}

impl InputConfig {
    /// Reads the file. Whatever is wrong in it is left out and told in the warnings; the rest counts.
    pub fn from_toml(text: &str) -> (Self, Vec<Warning>) {
        read::read(text)
    }

    /// The file for these settings. Reading it gives the same settings again.
    pub fn to_toml(&self) -> String {
        write::write(self)
    }

    /// These settings written into the player's file, which keeps its comments, its order and all entries which still hold.
    /// Reading the result gives these settings again. A comment is lost only where what it is about goes: inside a list of keys
    /// which is written anew, or in a `[[pad]]` or `[[desk.switch]]` when those lists change.
    pub fn update_toml(&self, file: &str) -> Result<String, UpdateError> {
        update::update(self, file)
    }

    /// The layout the keys started from.
    pub fn layout(&self) -> KeyLayout {
        self.layout
    }

    /// Starts from another layout: all keys become those of the layout.
    pub fn set_layout(&mut self, layout: KeyLayout) {
        self.layout = layout;
        self.driving = layout.keys(Context::Driving);
        self.walking = layout.keys(Context::Walking);
    }

    /// The keys of a context.
    pub fn keys(&self, context: Context) -> &KeyMap {
        match context {
            Context::Driving => &self.driving,
            Context::Walking => &self.walking,
        }
    }

    /// The keys of a context, to change them.
    pub fn keys_mut(&mut self, context: Context) -> &mut KeyMap {
        match context {
            Context::Driving => &mut self.driving,
            Context::Walking => &mut self.walking,
        }
    }

    /// The keys which mean something else at the controls than on foot.
    pub fn overlaps(&self) -> Vec<Overlap> {
        overlaps(&self.driving, &self.walking)
    }

    /// The commands of a cab control for the left and the right mouse button.
    pub fn cab_control(&self, label: &str) -> Option<[Option<Command>; 2]> {
        let own = self.cab_controls.get(label.trim_end_matches(':')).copied();
        own.or_else(|| cab_control(label))
    }
}

#[cfg(test)]
mod tests;
