// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.h, world/catenary_tensioner.cpp
//! The tensioning devices put together of the parts of an installation: with weights, and the fixed ones.
//!
//! The axes of a device: zero on the face of the pole on the side of the wires, at the rail head; X level from the pole along the
//! wires, Z up, Y = Z × X, to the left. Metres.
//!
//! With pulleys side by side (1:4) the pole carries the fixed pulley, and so far from its face as the table says hangs the moving one.
//! From its holder to the lever, from whose holes chains go to the messenger and the contact wires. The rope goes four times between
//! the pulleys and down to the rod with the weights.

mod catalog;
mod chain;
mod fixed;
mod parse;
mod rope;
mod solve;
mod stack;

pub(super) use rope::with_eyes;

pub use catalog::{
    Brackets, Chains, DeviceCard, Devices, Equalizer, Frame, Guide, Holds, Hole, Lever, Link, OldGuide,
    Pulley, Ring, Safety, Series, Setting, Table, Weight, colour,
};

use rsz_core::glam::DVec3;

use super::cantilever::Placed;

/// What a device is put together with.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    /// The number of the type of the line, see [`Devices::code_for`].
    pub code: i32,
    /// How many contact wires there are.
    pub contacts: u32,
    /// How many messengers.
    pub messengers: u32,
    /// Between two messengers in the span, metres: the second one aims so much lower.
    pub messenger_stack: f64,
    /// Degrees.
    pub temperature: f64,
    /// Metres to the place the wires are held fast at.
    pub distance: f64,
    /// The lasting stretch of the wires, metres.
    pub elongation: f64,
    /// How many weights are gone, from the top.
    pub missing: u32,
    /// How hard all messengers and all contact wires are to stretch, daN. 0: lines with fewer weights don't get shorter.
    pub stiffness: [f64; 2],
    /// What hangs on a metre of the messenger, daN.
    pub load: f64,
    /// The mean span, metres.
    pub span: f64,
    /// The colours of the weights and of the topmost one.
    pub colours: [String; 2],
    /// The clamps of the contact wires of an old line.
    pub old_fittings: bool,
    /// The insulators of old lines to the messenger and to the contact wires.
    pub old: [bool; 2],
    /// It hangs under the beam of a portal, whose clamp has its eye so far from the zero; 0: as the device has it.
    pub beam: Option<f64>,
    /// The arms which catch the pulley go up.
    pub safety_up: bool,
    /// The old guide of the weights.
    pub old_guide: bool,
    /// The messenger and the contact wires at the last support, in the axes of the device. None: the chains are level.
    pub aim: Option<[DVec3; 2]>,
    /// The axis of the pulleys over the rail head, metres. 0: as the table has it.
    pub height: f64,
    /// The height of the messenger on a fixed one. 0: that at the last support.
    pub rope_height: f64,
    /// All of it so much higher.
    pub shift: f64,
    /// The least height of the weights.
    pub ground: f64,
    /// Nothing pulls: the arms which catch the pulley are stretched.
    pub slack: bool,
    /// There are no contact wires yet.
    pub messenger_only: bool,
    /// Kilograms to daN.
    pub gravity: f64,
    /// The pole, which decides what holds the device. Empty: nothing does.
    pub pole: String,
    /// From the face to the back of the pole.
    pub depth: Depth,
    /// The axis of the pole in the axes of the device, radians from X to Y.
    pub turn: f64,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            code: 3,
            contacts: 2,
            messengers: 1,
            messenger_stack: 0.04,
            temperature: 10.0,
            distance: 700.0,
            elongation: 0.0,
            missing: 0,
            stiffness: [0.0; 2],
            load: 0.0,
            span: 0.0,
            colours: Default::default(),
            old_fittings: false,
            old: [false; 2],
            beam: None,
            safety_up: false,
            old_guide: false,
            aim: None,
            height: 0.0,
            rope_height: 0.0,
            shift: 0.0,
            ground: -0.50,
            slack: false,
            messenger_only: false,
            gravity: 0.981,
            pole: String::new(),
            depth: Depth::default(),
            turn: 0.0,
        }
    }
}

/// From the face to the back of a pole, which may get thinner upwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Depth {
    /// At the rail head, and how much less it is for each metre up, metres. 0: not known, and it has no backs of brackets.
    pub at: [f64; 2],
    /// From this height on it stays the same.
    pub top: f64,
    /// The device is on the face as it is at this height: the back is half of that depth and half of the one at its own height away.
    pub half: Option<f64>,
}

impl Depth {
    /// The same at every height.
    pub fn even(depth: f64) -> Self {
        Self {
            at: [depth, 0.0],
            ..Self::default()
        }
    }

    fn whole(&self, height: f64) -> f64 {
        self.at[0] - self.at[1] * height.min(self.top)
    }

    /// At a height over the rail head.
    fn of(&self, height: f64) -> f64 {
        let own = self.whole(height);
        self.half.map_or(own, |face| 0.5 * self.whole(face) + 0.5 * own)
    }
}

/// Where the parts hang from, once nothing pulls them.
#[derive(Clone, Debug, PartialEq)]
pub struct Hinge {
    /// `*`: all of a device with weights but what stays on the pole. `messenger`, `contact`: a chain of a fixed one. With
    /// `contact_device.` before it: of the contact wires of a split one.
    pub group: String,
    /// Where it is.
    pub at: DVec3,
}

/// A device put together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tensioned {
    /// Its parts.
    pub parts: Vec<Placed>,
    /// Its hinges.
    pub hinges: Vec<Hinge>,
    /// The way of the rope, from where it is held to the rod.
    pub rope: Vec<DVec3>,
    /// That of the contact wires of a split one.
    pub rope2: Vec<DVec3>,
    /// The moving pulley and the bottom of the weights.
    pub b: f64,
    /// The bottom of the weights.
    pub s: f64,
    /// The least height of them.
    pub lowest: f64,
    /// The height of all weights.
    pub stack_height: f64,
    /// The axis of the pulleys.
    pub height: f64,
    /// How much the holder of the lever goes down, radians.
    pub lever_tilt: f64,
    /// How far the sheaves are turned from where they are at +10 °C, radians: the fixed ones, the moving ones.
    pub turns: [[f64; 2]; 2],
    /// How many weights hang.
    pub weights: usize,
    /// The tension, daN.
    pub tension: f64,
    /// That of all weights.
    pub nominal_tension: f64,
    /// How much shorter the line is for want of weights, metres.
    pub shortening: f64,
    /// The tension of the messengers and of the contact wires.
    pub tensions: [f64; 2],
    /// Where the messenger ends.
    pub messenger_end: Option<DVec3>,
    /// Where the second one does.
    pub messenger2_end: Option<DVec3>,
    /// Where the contact wires do.
    pub contact_ends: Vec<DVec3>,
    /// The weights stand on the ground or on the end of their guide.
    pub grounded: bool,
    /// What doesn't fit; the parts are there all the same.
    pub warnings: Vec<String>,
}

impl Tensioned {
    fn warn_once(&mut self, text: &str) {
        if !self.warnings.iter().any(|warning| warning == text) {
            self.warnings.push(text.to_owned());
        }
    }
}

/// Puts a device together. False when something it needs isn't in the catalogue.
pub fn solve(devices: &Devices, device: &DeviceCard, input: &Input) -> (bool, Tensioned) {
    let mut out = Tensioned {
        lowest: -0.5,
        ..Tensioned::default()
    };
    let Some(setting) = device.setting(input.code) else {
        out.warnings.push(format!(
            "device {} has no data for network type {}",
            device.name, input.code
        ));
        return (false, out);
    };
    if device.fixed {
        fixed::solve(device, setting, input, &mut out);
        return (true, out);
    }
    if let Some(split) = &device.split {
        return solve_split(devices, device, split, input);
    }
    let good = solve::solve(devices, device, setting, input, &mut out).is_some();
    (good, out)
}

/// The device for one kind of wires, or another execution of it which has the type of the line.
fn of_split<'a>(devices: &'a Devices, name: &str, code: i32) -> Option<&'a DeviceCard> {
    let exact = devices
        .device(name)
        .filter(|device| device.setting(code).is_some());
    let start = format!("{name}-");
    exact.or_else(|| {
        // a split device would come back here
        let mut all = devices.devices.iter().filter(|device| device.split.is_none());
        all.find(|device| device.name.starts_with(&start) && device.setting(code).is_some())
    })
}

fn solve_split(
    devices: &Devices,
    device: &DeviceCard,
    split: &[String; 2],
    input: &Input,
) -> (bool, Tensioned) {
    let found = split
        .each_ref()
        .map(|name| of_split(devices, name, input.code).filter(|device| device.split.is_none()));
    let [Some(upper), Some(lower)] = found else {
        let what = format!(
            "device {} has no messenger / contact device for network type {}",
            device.name, input.code
        );
        return (
            false,
            Tensioned {
                lowest: -0.5,
                warnings: vec![what],
                ..Tensioned::default()
            },
        );
    };
    // the weights which are gone are those of the messenger
    let mut below = Input {
        missing: 0,
        ..input.clone()
    };
    if input.height > 0.0
        && let Some((upper, lower)) = devices.table(&upper.table).zip(devices.table(&lower.table))
    {
        below.height = input.height - (upper.height - lower.height);
    }
    let (good, mut out) = solve(devices, upper, input);
    if !good {
        return (false, out);
    }
    let (good, wires) = solve(devices, lower, &below);
    if !good {
        return (false, wires);
    }
    out.parts.extend(wires.parts.into_iter().map(|mut part| {
        part.role.insert_str(0, "contact_device.");
        part
    }));
    out.rope2 = wires.rope;
    out.hinges.extend(wires.hinges.into_iter().map(|mut hinge| {
        hinge.group.insert_str(0, "contact_device.");
        hinge
    }));
    out.contact_ends = wires.contact_ends;
    out.tensions[1] = wires.tensions[1];
    out.tension += wires.tension;
    out.nominal_tension += wires.nominal_tension;
    out.weights += wires.weights;
    out.grounded |= wires.grounded;
    for warning in &wires.warnings {
        out.warn_once(warning);
    }
    (true, out)
}
