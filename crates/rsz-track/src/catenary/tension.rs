// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! The devices which hold the ends of the wires tensioned: weights on a rope over pulleys which pull with four times their weight, or
//! a fixed anchor.
//!
//! When it gets warmer the wires get longer, the moving pulley comes nearer to the pole and the weights go down four times as far.
//! With some weights gone the line is shorter, as it is stretched less and hangs lower, and the weights stand higher; with the
//! weights on the ground nothing tensions it.

use rsz_core::glam::DVec3;
use rsz_core::math;

use super::types::LineType;

/// Gravity as the tables of the devices have it, m/s^2.
const GRAVITY: f64 = 9.81;
/// The temperature the devices are set at, degrees.
pub const SET_AT: f64 = 10.0;
/// How much copper stretches, 1/K.
pub const COPPER: f64 = 17e-6;
/// The same of aluminium.
pub const ALUMINIUM: f64 = 23e-6;
/// The mass and the height of a weight, kilograms and metres.
const WEIGHT: [f64; 2] = [27.0, 0.0777];
/// The moving pulley from the face of the pole, and the bottom of the weights over the rail head, at that temperature.
const SET: [f64; 2] = [1.75, 2.25];
/// The axis of the pulleys over the rail head.
pub(super) const PULLEYS: f64 = 6.70;
/// The least distance of the pulleys, metres.
const NEAREST: f64 = 0.35;
/// The fixed pulley from the face of the pole.
pub(super) const FIXED_PULLEY: f64 = 0.35;
/// From the moving pulley to the lever, and from the lever or a fixed anchor to the end of a wire: links, an insulator, a
/// turnbuckle and a clamp.
pub(super) const TO_LEVER: f64 = 0.35;
const TO_END: f64 = 2.02;
const FIXED_TO_END: f64 = 1.35;
/// The hinge of a fixed anchor from the face of the pole.
pub(super) const HINGE: f64 = 0.11;
/// Half the height of the lever between the messenger and the contact wires.
const LEVER: f64 = 0.33;

/// How a device stands.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tension {
    /// It has no weights.
    pub fixed: bool,
    /// The axis of the pulleys, or of the contact wires on a fixed one, over the rail head, metres.
    pub height: f64,
    /// The moving pulley from the face of the pole, metres.
    pub pulley: f64,
    /// The bottom of the weights over the rail head, metres.
    pub weights_at: f64,
    /// How many weights there are.
    pub weights: u32,
    /// The height of all of them, metres.
    pub stack: f64,
    /// The part of the full tension it gives, 0 to 1.
    pub share: f64,
    /// How much shorter the line is for want of weights, metres.
    pub shortening: f64,
    /// The weights stand on the ground.
    pub grounded: bool,
}

/// What a device is set up with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TensionInput {
    /// A fixed one.
    pub fixed: bool,
    /// Which wires end at it: the messengers, the contact wires.
    pub holds: [bool; 2],
    /// Degrees.
    pub temperature: f64,
    /// Metres to the place the wires are held fast at.
    pub distance: f64,
    /// The lasting stretch of the wires, metres.
    pub elongation: f64,
    /// How many weights are gone.
    pub missing: u32,
    /// The least height of the weights over the rail head, metres.
    pub ground: f64,
    /// The axis of the pulleys over the rail head, metres. 0: the usual one.
    pub height: f64,
    /// The mean span of the line, metres. 0: not known.
    pub span: f64,
    /// The wires are of aluminium.
    pub aluminium: bool,
}

impl Tension {
    /// Works it out for a type of line.
    pub fn new(line: &LineType, input: &TensionInput) -> Self {
        let height = if input.height > 0.0 { input.height } else { PULLEYS };
        if input.fixed {
            return Self {
                fixed: true,
                height,
                share: 1.0,
                ..Self::default()
            };
        }
        let alpha = if input.aluminium { ALUMINIUM } else { COPPER };
        let stretched = input.distance * alpha * (input.temperature - SET_AT) + input.elongation;
        let held = [line.messenger_tension, line.contact_tension];
        let full: f64 = (0..2)
            .filter(|which| input.holds[*which])
            .map(|which| held[which])
            .sum();
        let all = (full / (4.0 * GRAVITY * WEIGHT[0])).round().max(1.0) as u32;
        let weights = all.saturating_sub(input.missing);
        let share = f64::from(weights) / f64::from(all);
        let mut tension = Self {
            fixed: false,
            height,
            pulley: SET[0] - stretched,
            weights_at: SET[1] - 4.0 * stretched + (height - PULLEYS),
            weights,
            stack: f64::from(weights) * WEIGHT[1],
            share,
            shortening: 0.0,
            grounded: false,
        };
        if weights > 0 && share < 1.0 {
            tension.shortening = shortening(line, input, share);
            tension.pulley += tension.shortening;
            tension.weights_at += 4.0 * tension.shortening;
        }
        if tension.weights_at < input.ground {
            // the rope doesn't let the pulley nearer to the pole
            tension.pulley += (input.ground - tension.weights_at) / 4.0;
            tension.weights_at = input.ground;
            tension.grounded = true;
            tension.share = 0.0;
        }
        tension.pulley = tension.pulley.max(FIXED_PULLEY + NEAREST);
        tension
    }
}

/// How much shorter a line is with a part of its tension: by the elastic stretch, and as the messenger hangs lower. The droppers
/// hold the contact wires under the messenger, so both carry what hangs lower.
fn shortening(line: &LineType, input: &TensionInput, share: f64) -> f64 {
    let length = input.distance.max(0.0);
    let full = [line.messenger_tension, line.contact_tension];
    let sum: f64 = full.iter().sum();
    let now = full.map(|tension| tension * share);
    let mut sags = [0.0; 2];
    if input.span > 1.0 && now.iter().sum::<f64>() > 0.0 {
        let sag = line.weight() * input.span * input.span / (8.0 * full[0]);
        let messenger = sag * (full[0] + now[1]) / (now[0] + now[1]);
        let contact = sag * (full[0] - now[0]) / (now[0] + now[1]);
        // the length a curve is longer than its chord: 8 f^2 / 3 a for each span
        let each = length / input.span * 8.0 / (3.0 * input.span);
        sags = [
            each * (messenger * messenger - sag * sag),
            each * contact * contact,
        ];
    }
    let stiffness = [
        line.messenger.area * line.messenger.modulus * line.messengers as f64,
        line.contact.area * line.contact.modulus * line.contacts as f64,
    ];
    (0..2)
        .map(|which| {
            let part = full[which] / sum;
            let drop = full[which] - now[which];
            let elastic = if stiffness[which] > 0.0 {
                drop * length / stiffness[which]
            } else {
                0.0
            };
            part * (elastic + sags[which])
        })
        .sum()
}

/// The places the wires end at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ends {
    /// The axis of the contact wires.
    pub contact: DVec3,
    /// The upper messenger.
    pub messenger: DVec3,
    /// The lower one, if there are two.
    pub second: Option<DVec3>,
}

/// A device on a pole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Device {
    /// How it stands.
    pub tension: Tension,
    /// The axis of the pole at the rail head.
    pub foot: DVec3,
    /// The level direction to the wires, a unit vector.
    pub toward: DVec3,
    /// From the axis of the pole to its face on that side, metres.
    pub face: f64,
    /// The height of the messenger on a fixed one, over the rail head, metres.
    pub rope_height: f64,
    /// Which wires end at it: the messengers, the contact wires.
    pub holds: [bool; 2],
    /// Where they do.
    pub ends: Ends,
}

impl Device {
    /// A place so far from the face of the pole towards the wires, at a height over the rail head.
    pub fn at(&self, out: f64, height: f64) -> DVec3 {
        self.foot + self.toward * (self.face + out) + DVec3::Y * height
    }

    /// The holes the messenger and the contact wires pull at: of the lever, or of the pole.
    pub fn holes(&self) -> [DVec3; 2] {
        if self.tension.fixed {
            return [
                self.at(HINGE, self.rope_height),
                self.at(HINGE, self.tension.height),
            ];
        }
        let out = self.tension.pulley + TO_LEVER;
        // with one kind of wires there is no lever
        let arm = if self.holds == [true; 2] { LEVER } else { 0.0 };
        [
            self.at(out, self.tension.height + arm),
            self.at(out, self.tension.height - arm),
        ]
    }

    /// Finds the ends of the wires, which go to `targets`: the messenger and the contact wires at the last support.
    pub fn aim(&mut self, line: &LineType, targets: [DVec3; 2]) {
        let length = if self.tension.fixed { FIXED_TO_END } else { TO_END };
        let holes = self.holes();
        let end = |which: usize| {
            let run = targets[which] - holes[which];
            // never past the support they come from
            holes[which] + run / run.length().max(1e-6) * length.min(0.5 * run.length())
        };
        self.ends = Ends {
            messenger: end(0),
            contact: end(1),
            second: (line.messengers > 1).then(|| end(0) - DVec3::Y * line.stack.max(0.04)),
        };
    }
}

/// The turn of a bracket on its hinges where the messenger has moved along the track, radians.
pub(super) fn swing(shift: f64, reach: f64) -> f64 {
    let sine = crate::num::clamp(shift / reach.max(0.5), -0.5, 0.5);
    math::asin(sine)
}
