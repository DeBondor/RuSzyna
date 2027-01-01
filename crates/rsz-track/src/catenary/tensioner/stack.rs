// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! The rope over the pulleys, and the weights on their rod with what guides them.

use std::f64::consts::{FRAC_PI_2, PI};

use rsz_core::glam::DVec3;
use rsz_core::math::{cos, sin};

use super::Tensioned;
use super::catalog::{Brackets, Frame, Guide, OldGuide, Ring, Weight, colour};
use super::chain::{place_back, place_chain, placed, placed_along, turn_half, turn_to, unit};
use super::solve::Work;
use crate::catenary::cantilever::Placed;

/// What guides the weights.
enum Guided<'a> {
    /// Nothing.
    Free,
    /// A tube on brackets, or on frames.
    Tube {
        guide: &'a Guide,
        ring: &'a Ring,
        brackets: &'a Brackets,
        frame: Option<&'a Frame>,
    },
    /// Rings which stand still, with rods in them.
    Old {
        guide: &'a OldGuide,
        brackets: &'a Brackets,
    },
}

/// An arc of the rope in the plane of the device, from +X towards +Z: a point for every 5 degrees or less, without the first.
fn arc(rope: &mut Vec<DVec3>, middle: DVec3, y: f64, radius: f64, from: f64, to: f64) {
    let steps = ((to - from).abs() / (PI / 36.0) - 1e-9).ceil().max(1.0) as usize;
    rope.extend((1..=steps).map(|step| {
        let angle = from + (to - from) * step as f64 / steps as f64;
        DVec3::new(middle.x + radius * cos(angle), y, middle.z + radius * sin(angle))
    }));
}

/// A part turned about the weights: its -X goes to the guide.
fn turned(role: &str, part: &str, at: DVec3, toward: DVec3) -> Placed {
    let mut placed = placed(role, part, at);
    turn_to(
        &mut placed,
        -toward,
        DVec3::new(toward.y, -toward.x, 0.0),
        DVec3::Z,
    );
    placed
}

impl Work<'_> {
    /// Half of what is between the two grooves of a pulley.
    fn groove(&self) -> f64 {
        if self.pulley.grooves >= 2 {
            0.25 * self.pulley.width
        } else {
            0.0
        }
    }

    /// The rope from where it is held, around the pulleys and down.
    fn lay_rope(&self, rope: &mut Vec<DVec3>) {
        let ([fixed, before], [moving, last], height) = (self.fixed, self.moving, self.height);
        let [radius, small] = self.radii;
        let (half, right) = (PI, FRAC_PI_2);
        if let Some((series, _)) = self.series {
            rope.push(DVec3::new(fixed.x + series.dead_end, 0.0, height));
            rope.push(DVec3::new(moving.x, 0.0, height - small));
            arc(rope, moving, 0.0, small, -right, right);
            rope.push(DVec3::new(before.x, 0.0, height + small));
            arc(rope, before, 0.0, small, right, 3.0 * right);
            rope.push(DVec3::new(last.x, 0.0, height - radius));
            arc(rope, last, 0.0, radius, -right, right);
            rope.push(DVec3::new(fixed.x, 0.0, height + radius));
            arc(rope, fixed, 0.0, radius, right, half);
            return;
        }
        let groove = self.groove();
        rope.push(DVec3::new(fixed.x, 0.0, height - radius));
        for (y, to) in [(-groove, 3.0 * right), (groove, half)] {
            rope.push(DVec3::new(moving.x, y, height - radius));
            arc(rope, moving, y, radius, -right, right);
            rope.push(DVec3::new(fixed.x, y, height + radius));
            arc(rope, fixed, y, radius, right, to);
        }
    }

    fn guided(&self, out: &mut Tensioned) -> Guided<'_> {
        let device = self.device;
        if self.input.old_guide {
            let guide = device.old_guide.as_ref().filter(|guide| !guide.rings.is_empty());
            let brackets = if self.input.pole.is_empty() {
                None
            } else {
                device.ring_brackets_for(&self.input.pole)
            };
            match guide.zip(brackets) {
                Some((guide, brackets)) if device.frame.is_none() => return Guided::Old { guide, brackets },
                Some(_) => {}
                None => {
                    let who = if device.old_guide.is_none() {
                        "device has no"
                    } else {
                        "structure has no brackets for the"
                    };
                    out.warnings
                        .push(format!("the {who} old guide (0454); the tube guide is used"));
                }
            }
        }
        match (&device.guide, &device.ring, self.brackets) {
            (Some(guide), Some(ring), Some(brackets)) => Guided::Tube {
                guide,
                ring,
                brackets,
                frame: device.frame.as_ref(),
            },
            _ => Guided::Free,
        }
    }

    /// The rope, the weights and their guide. With a guide the weights are at the pole, in its axes; without one under the pulley.
    pub(super) fn hang(&self, out: &mut Tensioned) {
        self.lay_rope(&mut out.rope);
        let guided = self.guided(out);
        let turn = self.device.ring.as_ref().map_or(0.0, |ring| ring.turn) * PI / 180.0;
        let mut toward = DVec3::new(-cos(turn), sin(turn), 0.0);
        let column = match &guided {
            Guided::Free => DVec3::new(self.fixed[0].x - self.radii[0], self.groove(), 0.0),
            Guided::Old { guide, brackets } => DVec3::X * brackets.hole[0] - toward * guide.mount,
            Guided::Tube {
                guide,
                ring,
                brackets,
                frame,
            } => {
                let axis = if let Some(frame) = frame {
                    // the weights hang under the rope, so far from the guide as the arm of the ring is long
                    let along = (ring.arm * ring.arm - frame.y * frame.y).max(0.0).sqrt();
                    let guide = DVec3::new(brackets.hole[0] + frame.length, frame.y, 0.0);
                    toward = unit(DVec3::new(-frame.side * along, frame.y, 0.0));
                    guide
                } else {
                    DVec3::X * brackets.hole[0] - toward * guide.mount
                };
                axis - toward * ring.arm
            }
        };
        let from = out.parts.len();
        let ring = self.weights(column, !matches!(guided, Guided::Free), out);
        match guided {
            Guided::Free => return,
            Guided::Old { guide, brackets } => self.old_guide(guide, brackets, column, toward, out),
            Guided::Tube {
                guide,
                ring: part,
                brackets,
                frame,
            } => {
                out.parts
                    .push(turned("ring", &part.part, column + DVec3::Z * ring, toward));
                let at = column + DVec3::Z * guide.bottom + toward * part.arm;
                out.parts.push(turned("guide", &guide.part, at, toward));
                self.tube(guide, brackets, frame, at + toward * guide.mount, out);
                if ring < guide.bottom || ring > guide.bottom + guide.length {
                    out.warn_once("the guide ring is off the guide");
                }
            }
        }
        self.structure.turn(&mut out.parts[from..]);
    }

    /// The rod with the weights, and what is between it and the rope. Returns the height of the ring.
    fn weights(&self, column: DVec3, in_pole: bool, out: &mut Tensioned) -> f64 {
        let hanger = &self.device.chains.hanger;
        let (rod, length) = self.rod;
        let end = column.with_z(self.s + length + hanger.iter().map(|link| link.length).sum::<f64>());
        if end.z > self.height - 0.05 {
            out.warn_once("the weights would hang above the pulley: rod or hangers too long for the table");
        }
        out.rope.push(if in_pole { self.structure.at(end) } else { end });
        place_chain(hanger, "hanger", end, -DVec3::Z, out);
        out.parts.push(placed("rod", rod, column.with_z(self.s)));
        let mut z = self.s;
        for (index, weight) in self.stack.iter().enumerate() {
            let model = self.weight_model(weight, index + 1 == self.stack.len());
            let mut placed = placed(&format!("weight.{}", index + 1), &model, column.with_z(z));
            let angle = weight.turn * index as f64 * PI / 180.0;
            let (c, s) = (cos(angle), sin(angle));
            turn_to(
                &mut placed,
                DVec3::new(c, s, 0.0),
                DVec3::new(-s, c, 0.0),
                DVec3::Z,
            );
            out.parts.push(placed);
            z += weight.height;
        }
        if z > self.s + length {
            out.warn_once("the stack is higher than the rod");
        }
        match &self.device.ring {
            Some(ring) if ring.at >= 0.0 => self.s + ring.at.min(z - self.s),
            _ => z,
        }
    }

    /// The model of a weight in its colour; the topmost one may have its own.
    fn weight_model(&self, weight: &Weight, top: bool) -> String {
        if weight.model.is_empty() {
            return weight.name.clone();
        }
        let [usual, topmost] = &self.input.colours;
        let number = match colour(if top && !topmost.is_empty() {
            topmost
        } else {
            usual
        }) {
            0 => 2,
            number => number,
        };
        format!("{}-{:02}", weight.model, number + weight.offset)
    }

    /// What holds the tube: brackets at both ends, or frames in them, which one of the two devices on a pole puts up.
    fn tube(
        &self,
        guide: &Guide,
        brackets: &Brackets,
        frame: Option<&Frame>,
        mount: DVec3,
        out: &mut Tensioned,
    ) {
        if mount.x < 0.0 {
            out.warn_once("the guide mounts are behind the face of the structure");
        }
        let (low, high) = (mount.z, mount.z + guide.length);
        if let Some(frame) = frame {
            if !frame.owner {
                return;
            }
            for (role, z) in [("frame_low", low), ("frame_high", high)] {
                let at = DVec3::new(brackets.hole[0], 0.0, z);
                let mut placed = placed_along(role, &frame.part, at, DVec3::X);
                if role == "frame_low" {
                    turn_half(&mut placed);
                }
                out.parts.push(placed);
            }
        }
        let y = if frame.is_some() { 0.0 } else { mount.y };
        let low = DVec3::new(0.0, y, low - brackets.hole[1]);
        let high = DVec3::new(0.0, y, high + brackets.hole[1]);
        self.front("bracket_guide_low", &brackets.bottom[0], low, true, out);
        self.back("bracket_guide_low", &brackets.bottom[1], low, true, out);
        self.front("bracket_guide_high", &brackets.top[0], high, false, out);
        self.back("bracket_guide_high", &brackets.top[1], high, false, out);
    }

    fn old_guide(
        &self,
        guide: &OldGuide,
        brackets: &Brackets,
        column: DVec3,
        toward: DVec3,
        out: &mut Tensioned,
    ) {
        let lowest = guide.rings.iter().copied().fold(f64::INFINITY, f64::min);
        for (index, height) in guide.rings.iter().enumerate() {
            let tag = index + 1;
            let middle = column.with_z(*height);
            out.parts
                .push(turned(&format!("old_ring.{tag}"), &guide.ring, middle, toward));
            if !guide.rod.is_empty() {
                let (x, y) = (-toward, DVec3::new(toward.y, -toward.x, 0.0));
                for rod in 0..guide.rods {
                    let angle =
                        (guide.turn + 360.0 * f64::from(rod) / f64::from(guide.rods.max(1))) * PI / 180.0;
                    let (c, s) = (cos(angle), sin(angle));
                    let (x, y) = (x * c + y * s, x * -s + y * c);
                    let at = middle + x * guide.rod_at.x + y * guide.rod_at.y + DVec3::Z * guide.rod_at.z;
                    let mut placed = placed(&format!("old_rod.{tag}.{}", rod + 1), &guide.rod, at);
                    turn_to(&mut placed, x, y, DVec3::Z);
                    out.parts.push(placed);
                }
            }
            // the lowest ring has a bracket of its own
            let low = height.to_bits() == lowest.to_bits() && guide.rings.len() > 1;
            let pair = if low { &brackets.bottom } else { &brackets.top };
            let at = DVec3::new(0.0, column.y + toward.y * guide.mount, height + brackets.hole[1]);
            let role = format!("old_ring_bracket.{tag}");
            self.front(&role, &pair[0], at, false, out);
            if let Some(own) = self.brackets {
                place_back(
                    (&format!("{role}.back"), &pair[1]),
                    at,
                    false,
                    own.bolt,
                    self.input,
                    out,
                );
            }
        }
        if self.stack.iter().any(|weight| weight.name.starts_with("6322")) {
            out.warn_once("the Ø400 weights don't fit through the old guide rings");
        }
    }
}
