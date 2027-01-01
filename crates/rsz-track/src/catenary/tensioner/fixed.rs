// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! A device without weights: a hinge in a pair of brackets at the height of the messenger and another one at that of the contact
//! wires, with chains to the wires which aim at the last support.

use rsz_core::glam::DVec3;

use super::catalog::{Brackets, DeviceCard, Equalizer, Holds, Link, Setting};
use super::chain::{Structure, place_back, place_chain, place_front, placed, placed_along, turn_to, unit};
use super::{Hinge, Input, Tensioned};

/// What an anchor says when its wires come from behind it.
pub(super) const BEHIND: &str =
    "the last suspension is behind or too close to the anchor, the wires are pulled level";

/// From the contact wires up to the messenger when nothing says it, and the height of the contact wires, metres.
const USUAL: [f64; 2] = [1.70, 5.60];

/// The way from a place to where the wires go. Level when this isn't known, or it is behind: then the second value is true.
pub(super) fn aim(from: DVec3, target: Option<DVec3>) -> (DVec3, bool) {
    match target.map(|target| target - from) {
        None => (DVec3::X, false),
        Some(way) if way.x < 1.0 => (DVec3::X, true),
        Some(way) => (unit(way), false),
    }
}

/// The way across a chain upwards.
pub(super) fn up_from(way: DVec3) -> DVec3 {
    unit(DVec3::new(
        -way.x * way.z,
        -way.y * way.z,
        way.x * way.x + way.y * way.y,
    ))
}

impl DeviceCard {
    /// The end clamp of the messenger: that of the type of the line, or of the device.
    pub(super) fn messenger_clamp(&self, setting: &Setting) -> Link {
        let own = &self.clamps[0];
        let name = if setting.clamp.is_empty() {
            &own.name
        } else {
            &setting.clamp
        };
        let replaced = !setting.clamp.is_empty() && setting.clamp_length > 0.0;
        Link::new(
            name,
            if replaced {
                setting.clamp_length
            } else {
                own.length
            },
        )
    }

    /// Those of the contact wires.
    pub(super) fn contact_clamp(&self, old: bool) -> &Link {
        if old && !self.clamps[2].name.is_empty() {
            &self.clamps[2]
        } else {
            &self.clamps[1]
        }
    }
}

/// The wires of one kind.
struct Wires<'a> {
    role: &'a str,
    height: f64,
    target: Option<DVec3>,
    links: &'a [Link],
    equalizer: &'a Equalizer,
    count: u32,
    each: &'a [Link],
    clamp: &'a Link,
    /// They are one over the other.
    upright: bool,
}

struct Fixed<'a> {
    device: &'a DeviceCard,
    input: &'a Input,
    structure: Structure,
    brackets: Option<&'a Brackets>,
    /// The eye of the clamp under a beam.
    eye: Option<DVec3>,
}

pub(super) fn solve(device: &DeviceCard, setting: &Setting, input: &Input, out: &mut Tensioned) {
    let [target, wires_target] = [0, 1].map(|which| input.aim.map(|aim| aim[which]));
    let mut contact = match wires_target {
        _ if input.height > 0.0 => input.height,
        Some(target) => target.z,
        None => USUAL[1],
    };
    let mut messenger = match (target, wires_target) {
        _ if input.rope_height > 0.0 => input.rope_height,
        (Some(rope), Some(wires)) => {
            rope.z
                + if input.height > 0.0 {
                    input.height - wires.z
                } else {
                    0.0
                }
        }
        _ => contact + USUAL[0],
    };
    contact += input.shift;
    messenger += input.shift;
    out.height = contact;
    let eye = input.beam.map(|reach| {
        let mut clamp = placed("bracket_beam", &device.beam.0, DVec3::ZERO);
        turn_to(&mut clamp, -DVec3::Y, DVec3::X, DVec3::Z);
        out.parts.push(clamp);
        DVec3::X * if reach > 0.0 { reach } else { device.beam.1 }
    });
    let hangs = input.pole.is_empty() || eye.is_some();
    let brackets = if hangs {
        None
    } else {
        device.brackets_for(&input.pole)
    };
    let fixed = Fixed {
        device,
        input,
        structure: Structure::new(input.turn),
        brackets,
        eye,
    };
    let clamp = device.messenger_clamp(setting);
    if device.only != Holds::Contact {
        let ends = fixed.wires(
            &Wires {
                role: "messenger",
                height: messenger,
                target,
                links: &device.chains.messenger,
                equalizer: &device.messenger_equalizer,
                count: input.messengers,
                each: &device.chains.messenger_each,
                clamp: &clamp,
                upright: true,
            },
            out,
        );
        // the messenger of the span is the upper one
        out.messenger_end = ends.last().copied();
        out.messenger2_end = ends.first().copied().filter(|_| ends.len() >= 2);
    }
    if device.only != Holds::Messenger {
        out.contact_ends = fixed.wires(
            &Wires {
                role: "contact",
                height: contact,
                target: wires_target,
                links: &device.chains.contact,
                equalizer: &device.equalizer,
                count: input.contacts,
                each: &device.chains.contact_each,
                clamp: device.contact_clamp(input.old_fittings),
                upright: false,
            },
            out,
        );
    }
    out.b = fixed.out() + device.chains.mount.first().map_or(0.0, |link| link.length);
    out.s = contact;
}

impl Fixed<'_> {
    /// The hinge from the face of the pole.
    fn out(&self) -> f64 {
        self.brackets.map_or(0.0, |brackets| brackets.hole[0])
    }

    /// The brackets over and under a hinge, the lower one upside down.
    fn pair(&self, role: &str, height: f64, out: &mut Tensioned) {
        let Some(brackets) = self.brackets else { return };
        let from = out.parts.len();
        let [top, bottom, _] = self.device.pivot;
        let [_, drop] = brackets.hole;
        for (name, upside, z) in [
            ("top", false, height + top + drop),
            ("bottom", true, height - bottom - drop),
        ] {
            let (at, role) = (DVec3::Z * z, format!("bracket_{role}_{name}"));
            place_front(&role, &brackets.top[0], at, upside, out);
            let back = (&*format!("{role}.back"), &*brackets.top[1]);
            place_back(back, at, upside, brackets.bolt, self.input, out);
        }
        self.structure.turn(&mut out.parts[from..]);
    }

    fn way(from: DVec3, target: Option<DVec3>, out: &mut Tensioned) -> DVec3 {
        let (way, behind) = aim(from, target);
        if behind {
            out.warn_once(BEHIND);
        }
        way
    }

    /// The chain from a hinge, which turns after the wires; behind an equalizer each wire by itself. Returns where they end.
    fn wires(&self, wires: &Wires, out: &mut Tensioned) -> Vec<DVec3> {
        self.pair(wires.role, wires.height, out);
        let hinge = || self.structure.at(DVec3::new(self.out(), 0.0, wires.height));
        let start = self.eye.unwrap_or_else(hinge);
        out.hinges.push(Hinge {
            group: wires.role.to_owned(),
            at: start,
        });
        let way = Self::way(start, wires.target, out);
        let first = if self.eye.is_some() {
            Some(&self.device.beam.2)
        } else {
            self.device.chains.mount.first()
        };
        let chain: Vec<Link> = first.into_iter().chain(wires.links).cloned().collect();
        let end = place_chain(&chain, wires.role, start, way, out);
        let starts = Self::equalized(wires, end, way, out);
        let mut ends = Vec::with_capacity(starts.len());
        for (index, start) in starts.iter().enumerate() {
            let mut own = way;
            if let Some(target) = wires.target.filter(|_| wires.upright && starts.len() == 2) {
                let lower = if index == 0 {
                    self.input.messenger_stack
                } else {
                    0.0
                };
                own = Self::way(*start, Some(target - DVec3::Z * lower), out);
            }
            let role = format!("{}_each.{}", wires.role, index + 1);
            let mut at = place_chain(wires.each, &role, *start, own, out);
            if !wires.clamp.name.is_empty() {
                let role = format!("{}_clamp.{}", wires.role, index + 1);
                out.parts.push(placed_along(&role, &wires.clamp.name, at, own));
                at += own * wires.clamp.length;
            }
            ends.push(at);
        }
        ends
    }

    /// Where the wires begin behind an equalizer. Contact wires are side by side, messengers one over the other.
    fn equalized(wires: &Wires, end: DVec3, way: DVec3, out: &mut Tensioned) -> Vec<DVec3> {
        let link = &wires.equalizer.link;
        if wires.count < 2 || link.name.is_empty() {
            return vec![end];
        }
        let across = if wires.upright {
            up_from(way)
        } else {
            unit(DVec3::new(-way.y, way.x, 0.0))
        };
        let mut placed = placed_along(&format!("{}_equalizer", wires.role), &link.name, end, way);
        if wires.upright {
            turn_to(&mut placed, -way, across, (-way).cross(across));
        }
        out.parts.push(placed);
        spread(
            end + way * link.length,
            across,
            wires.count,
            wires.equalizer.spread,
        )
    }
}

/// Places side by side about a middle.
pub(super) fn spread(middle: DVec3, across: DVec3, count: u32, apart: f64) -> Vec<DVec3> {
    let half = 0.5 * (f64::from(count) - 1.0);
    (0..count)
        .map(|index| middle + across * ((f64::from(index) - half) * apart))
        .collect()
}
