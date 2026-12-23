// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_suspension.cpp
//! Reads the ropes along the poles.

use super::{Reader, number};
use crate::catenary::entry::{Earthing, Head, Holder};
use crate::num::clamp;
use crate::words::shown;

impl Reader<'_, '_> {
    pub(super) fn earthing(&mut self, head: Head) -> Earthing {
        let mut entry = Earthing {
            head,
            ..Earthing::default()
        };
        while let Some(key) = self.key() {
            match key {
                "from" => self.next().unwrap_or_default().clone_into(&mut entry.ends[0]),
                "to" => self.next().unwrap_or_default().clone_into(&mut entry.ends[1]),
                "start" | "end" => {
                    let kind = self.next().unwrap_or_default();
                    if ["anchor", "plain", "split", "none"].contains(&kind) {
                        let kind = if kind == "none" { "" } else { kind };
                        kind.clone_into(&mut entry.kinds[usize::from(key == "end")]);
                    } else {
                        let kind = shown(kind);
                        self.fail(&format!(
                            "unknown end \"{kind}\" of an earthing (anchor, plain, split or none)"
                        ));
                    }
                }
                "poles" => {
                    let ends = ["endearthing", "node", "skin", "holder", "line", "wires"];
                    while let Some(word) = self.source.peek().filter(|word| !ends.contains(word)) {
                        entry.poles.push(word.to_owned());
                        self.source.next += 1;
                    }
                }
                "holder" => self.holder(&mut entry),
                "skin" => self.next().unwrap_or_default().clone_into(&mut entry.skin),
                "line" => self.next().unwrap_or_default().clone_into(&mut entry.line),
                "wires" => {
                    let word = self.next().unwrap_or_default();
                    let states = ["new", "worn", "black", "tarnished"];
                    entry.wires = states
                        .iter()
                        .position(|state| *state == word)
                        .map(|state| state as u8);
                    if entry.wires.is_none() {
                        let word = shown(word);
                        self.fail(&format!(
                            "unknown state of the wires \"{word}\" (new, worn, black or tarnished)"
                        ));
                    }
                }
                _ => self.unexpected("an earthing"),
            }
        }
        match entry.ends.iter().filter(|end| !end.is_empty()).count() {
            2 if !entry.poles.is_empty() => {
                self.fail("an earthing gives either \"from ... to\" or \"poles\", not both");
            }
            1 => self.fail("an earthing section needs both \"from\" and \"to\""),
            0 if entry.poles.len() < 2 => self.fail("an earthing needs at least two poles"),
            _ => {}
        }
        entry
    }

    fn holder(&mut self, entry: &mut Earthing) {
        let mut holder = Holder {
            pole: self.next().unwrap_or_default().to_owned(),
            ..Holder::default()
        };
        let (mut arm, mut long) = (false, false);
        while let Some(flag) = self.source.peek() {
            let value = self.source.words.get(self.source.next + 1).copied();
            let words = match (flag, value) {
                ("arm", _) => {
                    arm = true;
                    1
                }
                ("long", _) => {
                    long = true;
                    1
                }
                ("away", _) => {
                    holder.away = true;
                    1
                }
                ("bare", _) => {
                    holder.bare = true;
                    1
                }
                ("nojumper" | "new", _) => 1,
                ("limiter", Some("near" | "far")) => 2,
                ("feeder_arm" | "lpn_model" | "holder_skin", Some(_)) => 2,
                ("raise" | "shift" | "jumper_shift", Some(word)) => {
                    match (flag, number(word)) {
                        ("raise", Some(value)) => holder.raise = clamp(value, -20.0, 20.0),
                        ("shift", Some(value)) => holder.shift = clamp(value, -100.0, 100.0),
                        (_, Some(_)) => {}
                        (_, None) => {
                            let reason = format!(
                                "bad \"{flag}\" value \"{}\" of holder {}",
                                shown(word),
                                holder.pole
                            );
                            self.fail(&reason);
                        }
                    }
                    2
                }
                _ => break,
            };
            self.source.next += words;
        }
        holder.arm = (arm || long).then_some(long);
        // the poles of a section are known only once the chains are read
        if entry.poles.is_empty() || entry.poles.contains(&holder.pole) {
            entry.holders.retain(|other| other.pole != holder.pole);
            entry.holders.push(holder);
        } else {
            let name = self.name.clone();
            let reason = format!("holder of pole \"{}\", which isn't on the earthing", holder.pole);
            self.source.fault(&name, &reason);
        }
    }
}
