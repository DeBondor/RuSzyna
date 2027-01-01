// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_suspension.cpp
//! Reads the chains.

use super::{MOST_SAMPLES, Reader};
use crate::catenary::entry::{Chain, Condition, Connection, Head, SectionInsulator, Wreck};

/// The properties of a chain.
const KEYS: [&str; 30] = [
    "power",
    "voltage",
    "current",
    "resistivity",
    "material",
    "thickness",
    "state",
    "type",
    "parallel",
    "anchor_start",
    "anchor_end",
    "anchor_start_contact",
    "anchor_end_contact",
    "middle",
    "middle_device",
    "middle_height",
    "hangers",
    "middle_skin",
    "middle_ground",
    "middle_dismantled",
    "dismantled",
    "dismantled_hangers",
    "messenger_from",
    "second_net",
    "shared",
    "isolated",
    "insulator",
    "connection",
    "suspensions",
    "endchain",
];

impl<'a> Reader<'_, 'a> {
    pub(super) fn chain(&mut self, head: Head) -> Chain {
        let mut chain = Chain {
            head,
            ..Chain::default()
        };
        while let Some(key) = self.key() {
            match key {
                "power" => self.text(&mut chain.power),
                "voltage" => self.set(&mut chain.voltage),
                "current" => self.set(&mut chain.current),
                "resistivity" => self.set(&mut chain.resistivity),
                "material" => self.text(&mut chain.material),
                "thickness" => self.set(&mut chain.thickness),
                "state" => chain.state = self.number().unwrap_or(0.0) as i32,
                "type" => self.text(&mut chain.kind),
                "parallel" => self.text(&mut chain.parallel),
                "anchor_start" => self.text(&mut chain.anchors[0]),
                "anchor_end" => self.text(&mut chain.anchors[1]),
                "anchor_start_contact" => self.text(&mut chain.contact_anchors[0]),
                "anchor_end_contact" => self.text(&mut chain.contact_anchors[1]),
                "middle" => self.text(&mut chain.middle),
                "middle_device" => self.text(&mut chain.middle_device),
                "middle_height" => {
                    for height in &mut chain.middle_heights {
                        self.set(height);
                    }
                }
                "hangers" => {
                    for value in &mut chain.hangers {
                        self.set(value);
                    }
                }
                "middle_skin" => {
                    self.value();
                }
                "middle_ground" => self.middle_ground(),
                "middle_dismantled" => {
                    if self.value().is_some_and(|word| Wreck::named(word).is_none()) {
                        self.fail("\"middle_dismantled\" takes intact, cut, looted, gone or construction");
                    }
                }
                "dismantled" => match self.value().map(Condition::named) {
                    Some(Some(condition)) => chain.condition = condition,
                    Some(None) => self.fail(
                        "\"dismantled\" needs one of: intact, wires, looted, poles, construction, messenger_only, bare",
                    ),
                    None => {}
                },
                "dismantled_hangers" => match self.value() {
                    Some("on") => chain.loose_hangers = true,
                    Some("off") => chain.loose_hangers = false,
                    _ => self.fail("\"dismantled_hangers\" takes on or off"),
                },
                "messenger_from" => {
                    if let Some((listed, holder)) = self.pair() {
                        chain.messenger_from.push((listed.to_owned(), holder.to_owned()));
                    }
                }
                "second_net" => chain.second_net.extend(self.value().map(str::to_owned)),
                "shared" => match self.pair() {
                    Some((after, "on")) => chain.shared.push((after.to_owned(), true)),
                    Some((after, "off")) => chain.shared.push((after.to_owned(), false)),
                    Some(_) => {
                        self.fail("\"shared\" needs a suspension (or \"start\") and \"on\" or \"off\"");
                    }
                    None => {}
                },
                "isolated" => {
                    let Some(end) = self.value() else { continue };
                    let end = &mut chain.isolated[usize::from(end == "end")];
                    let mut isolation = end.unwrap_or_default();
                    if self.optional("at") {
                        isolation.at = self.number().filter(|at| *at >= 0.0);
                    }
                    isolation.hidden |= self.optional("hidden");
                    *end = Some(isolation);
                }
                "insulator" => chain.insulators.extend(self.section_insulator()),
                "connection" => chain.connections.extend(self.connection()),
                // a chain which has no power yet goes on behind the list, so that a property ends it (in NEW since #1050)
                "suspensions" => {
                    while let Some(name) = self.source.peek() {
                        let ends = name == self.end || name == "node";
                        if ends || (chain.power.is_empty() && KEYS.contains(&name)) {
                            break;
                        }
                        chain.suspensions.push(name.to_owned());
                        self.source.next += 1;
                    }
                }
                _ => self.unexpected("a chain"),
            }
        }
        if chain.power.is_empty() {
            self.fail("the chain has no \"power\"");
        }
        if chain.is_too_short() {
            self.fail("a chain needs at least two suspensions");
        }
        chain
    }

    pub(super) fn pair(&mut self) -> Option<(&'a str, &'a str)> {
        Some((self.value()?, self.value()?))
    }

    /// For each side a count and as many heights. They tell how a cut rope lies on the ground, which isn't drawn.
    pub(super) fn middle_ground(&mut self) {
        let mut good = true;
        for _ in 0..2 {
            let count = self.number().unwrap_or(0.0);
            if !(0.0..=MOST_SAMPLES).contains(&count) || count != count.floor() {
                good = false;
                break;
            }
            for _ in 0..count as usize {
                good &= self.number().unwrap_or(0.0).abs() <= 10.0;
            }
        }
        if !good {
            self.fail("\"middle_ground\" takes for each side (before and after the middle) a count of samples (0 to 60) and as many heights over the rail heads, up to 10 m");
        }
    }

    pub(super) fn section_insulator(&mut self) -> Option<SectionInsulator> {
        let (after, kind) = self.pair()?;
        let power = self.value()?;
        if kind != "resin" && kind != "ceramic" {
            let reason = format!("insulator kind \"{kind}\" isn't \"resin\" or \"ceramic\"");
            self.fail(&reason);
        }
        let mut insulator = SectionInsulator {
            after: after.to_owned(),
            ceramic: kind == "ceramic",
            power: if power == "-" {
                String::new()
            } else {
                power.to_owned()
            },
            at: None,
            name: String::new(),
        };
        if self.optional("at") {
            insulator.at = self.number().filter(|at| *at >= 0.0);
        }
        if self.optional("skin") {
            self.value();
        }
        if self.optional("name") {
            self.text(&mut insulator.name);
        }
        Some(insulator)
    }

    pub(super) fn connection(&mut self) -> Option<Connection> {
        let (after, card) = self.pair()?;
        let other = self.value()?;
        if !["0642", "0648", "0650", "0652"].contains(&card) {
            let reason = format!("connection card \"{card}\" isn't 0642, 0648, 0650 or 0652");
            self.fail(&reason);
        }
        let at = if self.optional("at") { self.number() } else { None };
        Some(Connection {
            after: after.to_owned(),
            feeder: card == "0650" || card == "0652",
            other: other.to_owned(),
            at: at.filter(|at| *at >= 0.0),
        })
    }
}
