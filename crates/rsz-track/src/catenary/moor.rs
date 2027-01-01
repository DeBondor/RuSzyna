// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! Puts up the anchors, and turns the brackets by the temperature.

use rsz_core::glam::DVec3;
use rsz_core::math;
use rsz_text::{Diagnostics, Location, Severity};

use super::entry::{Gantry, Suspension};
use super::scene::{Catenary, Held, Strung};
use super::span::plan;
use super::support::{HINGE, Kind};
use super::tension::{ALUMINIUM, COPPER, Device, Ends, PULLEYS, SET_AT, Tension, TensionInput, swing};
use super::types::LineType;

impl Catenary {
    /// The contact wires and the messenger of the support a chain begins or ends with, and the way there from its middle anchor.
    pub(super) fn last_support(&self, chain: usize, start: bool) -> Option<[DVec3; 2]> {
        let chain = &self.chains[chain];
        let names = &chain.entry.suspensions;
        let name = if start { names.first() } else { names.last() }?;
        let entry = &self.suspension(chain.file, name)?.entry;
        Some([entry.at?, entry.rope?])
    }

    /// Metres along a chain between two of its suspensions, and on to a place.
    pub(super) fn way(&self, chain: &Strung, from: usize, to: usize, on: Option<DVec3>) -> Option<f64> {
        let at = |place: usize| {
            self.suspension(chain.file, &chain.entry.suspensions[place])?
                .entry
                .at
        };
        let mut last = at(from)?;
        let mut sum = 0.0;
        let step: isize = if to >= from { 1 } else { -1 };
        let mut place = from;
        while place != to {
            place = place.checked_add_signed(step)?;
            let next = at(place)?;
            sum += plan(last, next);
            last = next;
        }
        Some(sum + on.map_or(0.0, |on| plan(last, on)))
    }

    /// A file by the name another one gives it: with slashes either way, in small or large letters.
    fn file_named(&self, name: &str) -> Option<usize> {
        let key = |name: &str| name.replace('\\', "/").to_ascii_lowercase();
        let wanted = key(name);
        self.files.iter().position(|file| key(file) == wanted)
    }

    pub(super) fn moor(&mut self, index: usize, diagnostics: &Diagnostics) {
        let anchor = &self.anchors[index];
        let entry = &anchor.entry;
        let complain = |what: String| {
            let at = Location::new(self.files[anchor.file].as_str(), 0);
            diagnostics.report(
                Severity::Error,
                at,
                format!("anchor \"{}\" {what}", entry.head.name),
            );
        };
        // the pole may stand in another file, in NEW since #1050
        let elsewhere = !entry.file.is_empty() && (!entry.on.is_empty() || entry.portal.is_some());
        let file = if elsewhere {
            let Some(file) = self.file_named(&entry.file) else {
                complain(format!(
                    "from \"{}\" is on a pole of catenary file \"{}\", which the scenery doesn't include",
                    self.files[anchor.file], entry.file
                ));
                return;
            };
            file
        } else {
            anchor.file
        };
        let (kind, foot, own) = if !entry.on.is_empty() {
            let found = self
                .suspension(file, &entry.on)
                .and_then(|held| held.entry.pole.clone());
            let Some(pole) = found else {
                let of = match &*entry.file {
                    "" => String::new(),
                    file => format!(" (file \"{file}\")"),
                };
                complain(format!(
                    "is on the pole of suspension \"{}\", which isn't in the file or has no pole{of}",
                    entry.on
                ));
                return;
            };
            (pole.kind, pole.at, false)
        } else if let Some((name, leg)) = &entry.portal {
            let named = |(of, gantry): &&(usize, Gantry)| *of == file && gantry.head.name == *name;
            let found = self.gantries.iter().find(named).map(|(_, gantry)| gantry);
            let Some(gantry) = found.filter(|gantry| !gantry.masts[*leg].is_empty()) else {
                complain(format!(
                    "is on mast {} of gantry \"{name}\", which isn't in the file or has no such mast",
                    leg + 1
                ));
                return;
            };
            (gantry.masts[*leg].clone(), gantry.points[*leg], false)
        } else {
            (entry.pole.kind.clone(), entry.pole.at, true)
        };
        let size = self.supports.pole(&kind);
        let chain = anchor.chain.map(|(chain, start)| (&self.chains[chain], start));
        let kind_of_line = chain.map_or(&*entry.kind, |(chain, _)| match chain.entry.kind.is_empty() {
            true => &*entry.kind,
            false => &*chain.entry.kind,
        });
        let usual = LineType {
            messenger_tension: 15_000.0,
            contact_tension: 15_000.0,
            ..LineType::default()
        };
        let line = self.types.find(kind_of_line).unwrap_or(&usual);
        let support = anchor
            .chain
            .and_then(|(chain, start)| self.last_support(chain, start));
        let toward = support.map_or(entry.toward, |support| support[0]);
        let run = (toward - foot).with_y(0.0);
        let toward = if run.length() > 0.5 {
            run.normalize()
        } else {
            DVec3::Z
        };
        let card = entry.device.get(..4).unwrap_or_default();
        let fixed = ["0403", "0404", "0405", "0406", "0408", "0418", "0453", "0463"].contains(&card);
        let holds = match card {
            "0404" => [false, true],
            "0405" | "0406" | "0408" | "0418" => [true, false],
            // with the contact wires at another device it holds the messenger alone
            _ => match chain {
                Some((chain, start)) => {
                    let end = usize::from(!start);
                    let name = &entry.head.name;
                    let apart = !chain.entry.contact_anchors[end].is_empty();
                    let contact = chain.entry.contact_anchors[end] == *name;
                    [
                        !apart || !contact || chain.entry.anchors[end] == *name,
                        !apart || contact,
                    ]
                }
                None => [true; 2],
            },
        };
        let count = chain.map_or(0, |(chain, _)| chain.entry.suspensions.len());
        let length = chain.and_then(|(chain, _)| self.way(chain, 0, count.checked_sub(1)?, None));
        let middle = chain.and_then(|(chain, start)| {
            let middle = chain
                .entry
                .suspensions
                .iter()
                .position(|name| *name == chain.entry.middle)?;
            self.way(chain, middle, if start { 0 } else { count - 1 }, Some(foot))
        });
        let input = TensionInput {
            fixed,
            holds,
            temperature: self.temperature,
            distance: middle.unwrap_or(entry.distance),
            elongation: entry.elongation,
            missing: entry.missing,
            ground: entry.ground,
            height: match (entry.height > 0.0, entry.shift) {
                (true, shift) => entry.height + shift,
                (false, 0.0) => 0.0,
                (false, shift) => PULLEYS + shift,
            },
            span: length.map_or(0.0, |length| length / (count.max(2) - 1) as f64),
            aluminium: chain.is_some_and(|(chain, _)| chain.entry.material == "al"),
        };
        let tension = Tension::new(line, &input);
        let across = if size.width > 0.0 {
            size.width
        } else {
            size.depth_at(tension.height)
        };
        let rope_height = match (entry.rope_height > 0.0, support) {
            (true, _) => entry.rope_height + entry.shift,
            (false, Some(support)) if holds[1] => tension.height + (support[1].y - support[0].y),
            (false, Some(support)) => support[1].y - foot.y + entry.shift,
            (false, None) => tension.height + line.height,
        };
        let mut device = Device {
            tension,
            foot,
            toward,
            face: 0.5 * across,
            rope_height,
            holds,
            ends: Ends::default(),
        };
        let far = foot + toward * 60.0 + DVec3::Y * tension.height;
        let [contact, rope] = support.unwrap_or([far, far + DVec3::Y * line.height]);
        device.aim(line, [rope, contact]);
        let anchor = &mut self.anchors[index];
        (anchor.pole, anchor.own_pole, anchor.device) = (kind, own, Some(device));
    }

    /// Turns a bracket on its hinges: in a chain held fast in the middle the messenger moves along the track with the temperature,
    /// the farther from there the more.
    pub(super) fn swing(&mut self, index: usize) {
        let held = &self.suspensions[index];
        let entry = &held.entry;
        let hinge = entry.pole.as_ref().and_then(|_| self.hinge(entry));
        let (Some(at), Some(rope), Some(hinge)) = (entry.at, entry.rope, hinge) else {
            return;
        };
        let arm = (at - hinge).with_y(0.0);
        let reach = arm.length();
        if reach < 0.5 || Kind::of(entry.card) != Kind::Hinged {
            return;
        }
        // seen from above, a turn to the left moves the wires this way
        let aside = DVec3::new(arm.z, 0.0, -arm.x) / reach;
        let shift = self.shift(held).map_or(0.0, |shift| shift.dot(aside));
        let turn = swing(shift, reach) + entry.turn.to_radians();
        if turn == 0.0 {
            return;
        }
        let (sin, cos) = (math::sin(turn), math::cos(turn));
        let moved = |point: DVec3| {
            let out = (point - hinge).with_y(0.0);
            let turned = DVec3::new(out.x * cos + out.z * sin, 0.0, out.z * cos - out.x * sin);
            turned - out
        };
        let moved = [moved(at), moved(rope)];
        let held = &mut self.suspensions[index];
        (held.turn, held.moved) = (turn, moved);
    }

    /// The upright a bracket turns about, at the foot of its pole.
    pub(super) fn hinge(&self, entry: &Suspension) -> Option<DVec3> {
        let at = entry.at?;
        let Some(pole) = &entry.pole else {
            return entry.attach;
        };
        let way = (at - pole.at).with_y(0.0).try_normalize()?;
        let face = 0.5 * self.supports.pole(&pole.kind).depth_at(at.y - pole.at.y);
        Some(entry.spread.unwrap_or(pole.at).with_y(pole.at.y) + way * (face + HINGE))
    }

    /// How far the messenger has moved at a suspension. None outside of a chain held fast in the middle.
    pub(super) fn shift(&self, held: &Held) -> Option<DVec3> {
        let (chain, point) = held.chain?;
        let chain = &self.chains[chain];
        let names = &chain.entry.suspensions;
        let from = names.iter().position(|name| *name == chain.entry.middle)?;
        let place = point - chain.offset;
        if place == from {
            return Some(DVec3::ZERO);
        }
        let along = self.way(chain, from, place, None)?;
        let before = if place > from { place - 1 } else { place + 1 };
        let last = self.suspension(chain.file, &names[before])?.entry.at?;
        let run = (held.entry.at? - last).with_y(0.0);
        if run.length() < 1e-3 {
            return Some(DVec3::ZERO);
        }
        let alpha = if chain.entry.material == "al" {
            ALUMINIUM
        } else {
            COPPER
        };
        let mut shift = alpha * along * (self.temperature - SET_AT);
        // for want of weights the line is shorter on this side
        let end = usize::from(place > from);
        let device = self
            .anchor(chain.file, &chain.entry.anchors[end])
            .and_then(|anchor| anchor.device);
        if let Some(device) =
            device.filter(|device| !device.tension.grounded && device.tension.shortening > 1e-6)
        {
            let last = if end == 1 { names.len() - 1 } else { 0 };
            let total = self.way(chain, from, last, Some(device.ends.messenger))?;
            if total > 1.0 {
                shift -= device.tension.shortening * (along / total).min(1.0);
            }
        }
        Some(run.normalize() * shift)
    }
}
