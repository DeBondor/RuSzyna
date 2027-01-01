// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.h, world/catenary_scene.cpp
//! The poles, the legs and beams of portals, and the cards of brackets: only their sizes, as their shapes are made in code.
//!
//! The sizes come from `data/traction_supports.txt` and `data/traction_cantilevers.txt` where an installation has them. What they
//! don't have is told by the number of the type, as they are numbered in the catalogues.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_text::{Files, decode};

use super::cantilever::Catalogue;
use super::entry::Gantry;
use super::read::number;
use super::tensioner::Devices;
use crate::num::{clamp, lerp};

/// The most words read of a file.
const MOST_WORDS: usize = 1_000_000;

/// The hinges of a bracket from the face of the pole, metres.
pub(super) const HINGE: f64 = 0.17;

/// What a pole is made as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PoleShape {
    /// Two steel channels joined by a lattice.
    Lattice,
    /// Two branches of concrete.
    Concrete,
    /// A steel beam.
    Beam,
    /// A round tapering one of concrete.
    #[default]
    Round,
    /// It hangs under the beam of a portal.
    Drop,
}

/// The sizes of a type of a pole, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoleSize {
    /// What it is made as.
    pub shape: PoleShape,
    /// Its top over the rail head.
    pub top: f64,
    /// How far down from the top it tapers.
    pub length: f64,
    /// Across the track, at the top and at the end of the taper.
    pub depth: [f64; 2],
    /// Along the track.
    pub width: f64,
    /// The highest place for a mount.
    pub mount_max: f64,
}

impl PoleSize {
    /// Its size across the track at a height over the rail head.
    pub fn depth_at(&self, height: f64) -> f64 {
        let t = clamp((self.top - height) / self.length.max(0.1), 0.0, 1.0);
        lerp(self.depth[0], self.depth[1], t)
    }

    /// By the number of its type.
    pub fn guess(kind: &str) -> Self {
        let size = |shape, top: f64, depth, width| Self {
            shape,
            top,
            length: top,
            depth,
            width,
            mount_max: top - 0.15,
        };
        let digits: String = kind.chars().take_while(char::is_ascii_digit).collect();
        match digits.get(..digits.len().min(3)).unwrap_or_default() {
            "161" | "160" => size(PoleShape::Lattice, 8.2, [0.23, 0.33], 0.18),
            "170" | "171" => size(PoleShape::Concrete, 8.0, [0.175, 0.385], 0.21),
            "166" => size(PoleShape::Beam, 7.8, [0.2, 0.2], 0.2),
            "190" => size(PoleShape::Lattice, 9.8, [0.38, 0.38], 0.58),
            "484" | "485" | "486" => Self::drop(1.65),
            _ if kind.starts_with("ESN") => Self::drop(1.65),
            _ => size(PoleShape::Round, 8.0, [0.22, 0.34], 0.0),
        }
    }

    fn drop(length: f64) -> Self {
        Self {
            shape: PoleShape::Drop,
            top: 0.0,
            length,
            depth: [0.16; 2],
            width: 0.16,
            mount_max: -0.05,
        }
    }
}

/// The sizes of a leg of a portal, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegSize {
    /// Along the track.
    pub width: f64,
    /// Along the beam.
    pub length: f64,
    /// Its height over the rail head.
    pub height: f64,
    /// The bottom of the beam on the lower and on the upper mount, over the rail head.
    pub mounts: [f64; 2],
    /// From its axis to the end of the beam.
    pub offset: f64,
    /// The length of the beam of a leg which has its own.
    pub semi: f64,
    /// That beam goes both ways.
    pub both: bool,
}

impl Default for LegSize {
    fn default() -> Self {
        Self {
            width: 0.4,
            length: 0.6,
            height: 8.66,
            mounts: [7.35, 7.75],
            offset: 0.12,
            semi: 0.0,
            both: false,
        }
    }
}

/// A card of a bracket.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Card {
    /// The height of the messenger over the contact wire, metres.
    pub height: f64,
    /// The height of the mounts of the stay and of the strut over the contact wire, metres.
    pub mounts: [f64; 2],
}

/// How a card puts the wires.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A tube bracket on hinges: a strut under the messenger, a stay over it and a steady arm.
    Hinged,
    /// It only pulls the wires aside.
    PullOff,
}

impl Kind {
    /// By the number of the card.
    pub fn of(card: i32) -> Self {
        match card {
            311..=326 => Self::PullOff,
            _ => Self::Hinged,
        }
    }
}

/// The sizes of all which stands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Supports {
    poles: HashMap<String, PoleSize>,
    legs: HashMap<String, LegSize>,
    beams: HashMap<String, f64>,
    cards: HashMap<(i32, i32), Card>,
    parts: Option<Arc<Parts>>,
}

/// What lines are put together from where an installation has the models of their parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    /// The brackets, the poles and the portals.
    pub catalogue: Arc<Catalogue>,
    /// The tensioning devices.
    pub devices: Devices,
}

/// The words of an entry after its name: each key with the numbers behind it.
struct Entry<'a>(&'a [&'a str]);

impl Entry<'_> {
    fn has(&self, key: &str) -> bool {
        self.0.contains(&key)
    }

    fn numbers<const N: usize>(&self, key: &str) -> Option<[f64; N]> {
        let at = self.0.iter().position(|word| *word == key)?;
        let mut values = [0.0; N];
        for (value, word) in values.iter_mut().zip(self.0.get(at + 1..at + 1 + N)?) {
            *value = number(word)?;
        }
        Some(values)
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.numbers::<1>(key).map(|[value]| value)
    }
}

impl Supports {
    /// Those of an installation, if it has them. `folder` is that of the data, as `data/`.
    pub fn read(files: &dyn Files, folder: &str) -> Self {
        let mut supports = Self::default();
        for name in ["traction_supports.txt", "traction_cantilevers.txt"] {
            let Ok(file) = files.open(&format!("{folder}{name}")) else {
                continue;
            };
            supports.add(&decode(file.as_slice()));
        }
        supports
    }

    /// Reads what the lines are put together from, too, and tells what is wrong in it. It is large, and only lines made by types need it.
    pub fn read_parts(&mut self, files: &dyn Files, folder: &str) -> Vec<String> {
        let (catalogue, mut faults) = Catalogue::read(files, folder);
        if catalogue.is_empty() {
            return Vec::new();
        }
        let (mut devices, wrong) = Devices::read(files, folder);
        devices.add_halves();
        faults.extend(wrong);
        self.parts = Some(Arc::new(Parts {
            catalogue: Arc::new(catalogue),
            devices,
        }));
        faults
    }

    /// What the lines are put together from, if it was read and is there.
    pub fn parts(&self) -> Option<&Parts> {
        self.parts.as_deref()
    }

    fn add(&mut self, text: &str) {
        let lines = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default());
        let words: Vec<&str> = lines.flat_map(str::split_whitespace).take(MOST_WORDS).collect();
        let mut rest = &words[..];
        while let Some((kind, after)) = rest.split_first() {
            rest = after;
            let end = match *kind {
                "pole" => "endpole",
                "mast" => "endmast",
                "beam" => "endbeam",
                "scheme" => "endscheme",
                _ => continue,
            };
            let Some(length) = after.iter().position(|word| *word == end) else {
                continue;
            };
            let (body, next) = after.split_at(length);
            rest = next;
            let Some((name, body)) = body.split_first() else {
                continue;
            };
            self.entry(kind, name, &Entry(body));
        }
    }

    fn entry(&mut self, kind: &str, name: &str, entry: &Entry<'_>) {
        match kind {
            "pole" => {
                let mut size = PoleSize::guess(name);
                if entry.has("drop") {
                    size = PoleSize::drop(size.length);
                }
                let set = |key: &str, to: &mut f64| *to = entry.number(key).unwrap_or(*to);
                set("top", &mut size.top);
                set("length", &mut size.length);
                set("width", &mut size.width);
                size.mount_max = size.top - 0.15;
                set("mount_max", &mut size.mount_max);
                size.depth = entry.numbers("depth").unwrap_or(size.depth);
                self.poles.insert(name.to_owned(), size);
            }
            "mast" => {
                let usual = LegSize::default();
                let value = |key: &str, usual: f64| entry.number(key).unwrap_or(usual);
                let size = LegSize {
                    width: value("width", usual.width),
                    length: value("length", usual.length),
                    height: value("height", usual.height),
                    mounts: entry.numbers("mount").unwrap_or(usual.mounts),
                    offset: value("offset", usual.offset),
                    semi: value("semi", 0.0),
                    both: value("sides", 1.0) > 1.0,
                };
                self.legs.insert(name.to_owned(), size);
            }
            "beam" => {
                if let Some(span) = entry.number("span") {
                    self.beams.insert(name.to_owned(), span);
                }
            }
            _ => {
                let execution = entry.0.first().and_then(|word| number(word));
                let Some((card, execution)) = number(name).zip(execution) else {
                    return;
                };
                let mount = |of: &str| {
                    let place = entry
                        .0
                        .windows(3)
                        .find(|words| words[0] == "mount" && words[1] == of);
                    place.and_then(|words| number(words[2]))
                };
                let height = entry.number("height").unwrap_or(1.7);
                let card_of = Card {
                    height,
                    mounts: [
                        mount("stay").unwrap_or(height + 0.2),
                        mount("strut").unwrap_or(-0.1),
                    ],
                };
                self.cards.insert((card as i32, execution as i32), card_of);
            }
        }
    }

    /// The sizes of a type of a pole.
    pub fn pole(&self, kind: &str) -> PoleSize {
        self.poles
            .get(kind)
            .copied()
            .unwrap_or_else(|| PoleSize::guess(kind))
    }

    /// The sizes of a type of a leg.
    pub fn leg(&self, kind: &str) -> LegSize {
        self.legs.get(kind).copied().unwrap_or_default()
    }

    /// The length of a type of a beam: told, or by its name, which has it in tenths of a metre (`E124`).
    pub fn beam(&self, kind: &str) -> f64 {
        let told = self.beams.get(kind).copied();
        told.or((kind == "none").then_some(0.0)).unwrap_or_else(|| {
            let digits: String = kind.chars().filter(char::is_ascii_digit).take(3).collect();
            digits
                .parse::<f64>()
                .map_or(3.0, |tenths| clamp(tenths * 0.1, 1.0, 60.0))
        })
    }

    /// A card.
    pub fn card(&self, card: i32, execution: i32) -> Option<Card> {
        self.cards.get(&(card, execution)).copied()
    }

    /// The bottom of the beam of a portal at its ends.
    pub fn beam_ends(&self, gantry: &Gantry) -> [DVec3; 2] {
        let [a, b] = gantry.points;
        let run = (b - a).with_y(0.0);
        let inward = run / run.length().max(1e-6);
        let first = self.leg(&gantry.masts[0]);
        let mount = |leg: &LegSize| DVec3::Y * leg.mounts[usize::from(gantry.high)];
        if first.semi > 0.0 {
            let height = DVec3::Y * first.mounts[0];
            let reach = inward * (first.offset + first.semi);
            let near = if first.both { -reach } else { inward * first.offset };
            return [a + height + near, a + height + reach];
        }
        let from = a + inward * first.offset + mount(&first);
        if gantry.masts[1].is_empty() {
            return [from, from + inward * self.beam(&gantry.beam)];
        }
        let second = self.leg(&gantry.masts[1]);
        [from, b - inward * second.offset + mount(&second)]
    }
}
