// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_network.cpp
//! The types of overhead lines: the wires, their tensions, and how the droppers are spread over a span.
//!
//! They come from `data/traction_tables.txt` and `data/traction_<symbol>.txt` of an installation. Those which no installation
//! has yet are known to RuSzyna itself (`types.txt` beside this file).

use std::collections::{BTreeMap, HashMap, HashSet};

use rsz_text::{Files, decode};
use serde::{Deserialize, Serialize};

use super::cable::LOW_HEIGHT;
use super::read::number;
use crate::num::clamp;

/// Tensions are written in decanewtons, as the catalogues have them.
const DECANEWTON: f64 = 10.0;
/// The most lines read of a file.
const MOST_LINES: usize = 100_000;
/// The most gaps between droppers in a span.
const MOST_GAPS: usize = 1000;

/// A wire or a rope of the tables.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WireData {
    /// Kilograms for a metre.
    pub mass: f64,
    /// Its diameter, metres. 0: not known.
    pub diameter: f64,
    /// The section of its metal, square metres. 0: not known.
    pub area: f64,
    /// The modulus of elasticity, pascals. 0: not known.
    pub modulus: f64,
}

impl WireData {
    /// Its diameter, told or worked out of the mass as of a stranded copper rope, metres.
    pub fn width(&self) -> f64 {
        if self.diameter > 0.0 {
            return self.diameter;
        }
        if self.mass <= 0.0 {
            return 0.004;
        }
        (4.0 * (self.mass / 8900.0) / (std::f64::consts::PI * 0.76)).sqrt()
    }
}

/// What a rope is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Metal {
    /// Copper.
    #[default]
    Copper,
    /// Steel.
    Steel,
    /// Bronze.
    Bronze,
}

/// A type of an overhead line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineType {
    /// Its symbol, as `YwsC120-2C`.
    pub symbol: String,
    /// Its number in the catalogue.
    pub code: i32,
    /// How many contact wires there are, 1 or 2.
    pub contacts: usize,
    /// The tension of all of them, newtons. 0: not known.
    pub contact_tension: f64,
    /// How far they are from each other, metres. 0: as the scenery has it.
    pub contact_spacing: f64,
    /// A contact wire.
    pub contact: WireData,
    /// How many messengers there are, 1 or 2.
    pub messengers: usize,
    /// The tension of all of them, newtons.
    pub messenger_tension: f64,
    /// A messenger.
    pub messenger: WireData,
    /// What the messengers are made of.
    pub metal: Metal,
    /// How far under the upper messenger the lower one is, metres.
    pub stack: f64,
    /// The tension of the stitch wire, newtons; of two messengers, that of the lower one. 0: there is none.
    pub stitch_tension: f64,
    /// The stitch wire.
    pub stitch: WireData,
    /// The length of the stitch wire: the least span and the length, metres, the longest span first.
    pub stitch_lengths: Vec<(f64, f64)>,
    /// How far the clamp of the stitch wire is under the messenger, metres.
    pub stitch_drop: f64,
    /// By how much the droppers of the stitch wire are shorter, metres.
    pub stitch_hanger_drop: f64,
    /// How the stitch wire goes in plan on a curve: 0 through the axis of the support, 1 straight from clamp to clamp.
    pub stitch_plan: f64,
    /// The rope of the droppers.
    pub hanger: WireData,
    /// The mass of a dropper with its clamps, kilograms.
    pub hanger_mass: f64,
    /// The name of the table of the distances of the droppers.
    pub hangers: String,
    /// The height of the messenger over the contact wire at a support, metres.
    pub height: f64,
}

impl Default for LineType {
    fn default() -> Self {
        Self {
            symbol: String::new(),
            code: 0,
            contacts: 2,
            contact_tension: 0.0,
            contact_spacing: 0.0,
            contact: WireData {
                mass: 0.890,
                ..WireData::default()
            },
            messengers: 1,
            messenger_tension: 0.0,
            messenger: WireData {
                mass: 1.060,
                ..WireData::default()
            },
            metal: Metal::Copper,
            stack: 0.0,
            stitch_tension: 0.0,
            stitch: WireData::default(),
            stitch_lengths: Vec::new(),
            stitch_drop: 0.0,
            stitch_hanger_drop: 0.0,
            stitch_plan: 0.5,
            hanger: WireData::default(),
            hanger_mass: 0.0,
            hangers: String::new(),
            height: 1.70,
        }
    }
}

impl LineType {
    /// The length of the stitch wire in a span, metres. 0: there is none.
    pub fn stitch_length(&self, span: f64) -> f64 {
        let found = self.stitch_lengths.iter().find(|(least, _)| span >= *least);
        found.map_or(0.0, |(_, length)| *length)
    }

    /// The same at a support where the messenger is so high over the contact wire: where it is low, the shortest one of the type.
    pub fn stitch_length_at(&self, span: f64, height: f64) -> f64 {
        let full = self.stitch_length(span);
        if height >= LOW_HEIGHT {
            return full;
        }
        let lengths = self.stitch_lengths.iter().map(|(_, length)| *length);
        lengths.fold(full, f64::min)
    }

    /// The weight of all the wires, newtons for a metre.
    pub fn weight(&self) -> f64 {
        (self.contact.mass * self.contacts as f64 + self.messenger.mass * self.messengers as f64)
            * super::cable::GRAVITY
    }
}

/// How the droppers are spread where the table has no row for a span.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rule {
    end: f64,
    most: f64,
}

/// The tables of the wires and of the distances of the droppers.
#[derive(Clone, Debug, Default)]
struct Tables {
    wires: HashMap<String, WireData>,
    spacing: HashMap<String, BTreeMap<i32, Vec<f64>>>,
    rules: HashMap<String, Rule>,
}

/// The types of a session.
#[derive(Clone, Debug)]
pub struct Types {
    tables: Tables,
    own: Tables,
    types: HashMap<String, LineType>,
    missing: HashSet<String>,
}

/// The text without what comes after `//`, and without spaces around.
fn bare(line: &str) -> &str {
    line.split("//").next().unwrap_or_default().trim()
}

/// A number at the start of a text, as a stream reads it.
fn first_number(text: &str) -> Option<f64> {
    number(text.split_whitespace().next()?)
}

impl Tables {
    fn read(text: &str, name: &str, faults: &mut Vec<String>) -> Self {
        let mut tables = Self::default();
        for (index, line) in text.lines().take(MOST_LINES).enumerate() {
            let mut words = bare(line).split_whitespace();
            let kind = words.next().unwrap_or_default();
            let key = words.next().unwrap_or_default().to_owned();
            // a number which isn't one ends the row, as it does in the original
            let numbers: Vec<f64> = words.map_while(number).take(MOST_GAPS).collect();
            let bad = |what: &str| format!("Catenary: bad {what} in \"{name}\" (line {})", index + 1);
            match kind {
                "wire" => match numbers[..] {
                    [mass, diameter, ref rest @ ..] if mass > 0.0 => {
                        let more = |index: usize| rest.get(index).copied().unwrap_or(0.0).max(0.0);
                        let wire = WireData {
                            mass,
                            diameter: diameter * 0.001,
                            area: more(0) * 1e-6,
                            modulus: more(1) * 1e9,
                        };
                        tables.wires.insert(key, wire);
                    }
                    _ => faults.push(bad("wire entry")),
                },
                "spacing" => {
                    let (span, gaps) = numbers.split_first().map_or((0.0, &[][..]), |(a, b)| (*a, b));
                    let good = span > 0.0
                        && gaps.len() >= 2
                        && (gaps.iter().sum::<f64>() - span).abs() <= 0.01
                        && gaps.iter().all(|gap| *gap >= 0.0);
                    if good {
                        let table = tables.spacing.entry(key).or_default();
                        table.insert(span as i32, gaps.to_vec());
                    } else {
                        faults.push(bad("spacing entry") + ", gaps don't add up to the span length");
                    }
                }
                "rule" => match numbers[..] {
                    [end, most] if end > 0.0 && most > 0.0 => {
                        tables.rules.insert(key, Rule { end, most });
                    }
                    _ => faults.push(bad("rule entry")),
                },
                _ => {}
            }
        }
        tables
    }

    fn knows(&self, table: &str) -> bool {
        self.spacing.contains_key(table) || self.rules.contains_key(table)
    }

    fn gaps(&self, table: &str, length: f64) -> Option<Vec<f64>> {
        let Some(rows) = self.spacing.get(table) else {
            return self.rules.get(table).map(|rule| rule.gaps(length));
        };
        let span = length.round() as i32;
        if let Some(row) = rows.get(&span) {
            // the largest gaps, those in the middle, take what is over the whole metres
            let largest = row.iter().copied().fold(0.0, f64::max);
            let is_largest = |gap: f64| (gap - largest).abs() < 1e-6;
            let count = row.iter().filter(|gap| is_largest(**gap)).count();
            let part = (length - row.iter().sum::<f64>()) / count as f64;
            return Some(
                row.iter()
                    .map(|gap| if is_largest(*gap) { gap + part } else { *gap })
                    .collect(),
            );
        }
        let below = rows.range(..span).next_back();
        let above = rows.range(span..).next();
        let (_, nearest) = match (below, above) {
            (Some(below), Some(above)) if span - below.0 < above.0 - span => below,
            (below, above) => above.or(below)?,
        };
        let rule = Rule {
            end: nearest.first().copied()?,
            most: nearest.iter().copied().fold(0.0, f64::max),
        };
        Some(rule.gaps(length))
    }
}

impl Rule {
    /// The same gap at both supports, and the middle in equal parts no longer than the largest one.
    fn gaps(self, length: f64) -> Vec<f64> {
        let end = self.end.max(0.5);
        let most = self.most.max(1.0);
        if length <= 2.0 * end + 0.5 {
            return vec![0.5 * length; 2];
        }
        let inner = length - 2.0 * end;
        let count = clamp((inner / most - 1e-9).ceil() as usize, 1, MOST_GAPS);
        let mut gaps = vec![inner / count as f64; count + 2];
        gaps[0] = end;
        gaps[count + 1] = end;
        gaps
    }
}

/// The entries of a type, and what is wrong with them.
struct TypeReader<'a> {
    values: HashMap<&'a str, &'a str>,
    tables: &'a Tables,
    faults: Vec<String>,
    good: bool,
}

impl<'a> TypeReader<'a> {
    fn new(lines: impl Iterator<Item = &'a str>, tables: &'a Tables) -> Self {
        let pairs = lines
            .take(MOST_LINES)
            .filter_map(|line| bare(line).split_once(':'));
        Self {
            values: pairs.map(|(key, value)| (key.trim(), value.trim())).collect(),
            tables,
            faults: Vec::new(),
            good: true,
        }
    }

    fn fail(&mut self, reason: impl Into<String>) {
        self.faults.push(reason.into());
        self.good = false;
    }

    fn value(&mut self, key: &str, required: bool) -> Option<&'a str> {
        let value = self.values.get(key).copied().filter(|value| !value.is_empty());
        if value.is_none() && required {
            self.fail(format!("missing entry \"{key}\""));
        }
        value
    }

    /// A wrong number spoils the type only when the entry is needed.
    fn number(&mut self, key: &str, required: bool) -> Option<f64> {
        let value = first_number(self.value(key, required)?);
        match (value, required) {
            (None, true) => self.fail(format!("entry \"{key}\" is not a number")),
            (None, false) => {
                self.faults
                    .push(format!("entry \"{key}\" is not a number, it is left out"));
            }
            _ => {}
        }
        value
    }

    fn wire(&mut self, key: &str) -> Option<WireData> {
        let name = self.value(key, true)?;
        let wire = self.tables.wires.get(name).copied();
        if wire.is_none() {
            self.fail(format!("wire \"{name}\" isn't listed in traction_tables.txt"));
        }
        wire
    }

    fn read(&mut self, symbol: &str) -> LineType {
        let mut line = LineType {
            symbol: symbol.to_owned(),
            ..LineType::default()
        };
        line.code = self.number("traction_code", false).unwrap_or(0.0) as i32;
        let contacts = self.number("contact_wire_num", true).unwrap_or(1.0) as i32;
        let messengers = self.number("catenary_wire_num", true).unwrap_or(1.0) as i32;
        line.contact = self.wire("contact_wire").unwrap_or(line.contact);
        line.messenger = self.wire("catenary_wire").unwrap_or(line.messenger);
        match self.values.get("catenary_wire_metal").copied() {
            None | Some("copper") => {}
            Some("steel") => line.metal = Metal::Steel,
            Some("bronze") => line.metal = Metal::Bronze,
            Some(_) => self.fail("entry \"catenary_wire_metal\" has to be copper, steel or bronze"),
        }
        let tension = self.number("catenary_tension", true);
        line.messenger_tension = tension.unwrap_or(0.0) * DECANEWTON;
        let mut set = |key: &str, to: &mut f64, required: bool| {
            if let Some(value) = self.number(key, required) {
                *to = value;
            }
        };
        set("contact_wire_spacing", &mut line.contact_spacing, false);
        set("catenary_stack", &mut line.stack, false);
        set("hanger_mass", &mut line.hanger_mass, false);
        set("height", &mut line.height, true);
        set("y_hanger_correction", &mut line.stitch_hanger_drop, false);
        set("y_junction_drop", &mut line.stitch_drop, false);
        set("y_plan_offset", &mut line.stitch_plan, false);
        line.contact_tension = self.number("contact_tension", false).unwrap_or(0.0) * DECANEWTON;
        self.hanger(&mut line);
        self.stitch(&mut line);
        if let Some(table) = self.value("hanger_table", true) {
            table.clone_into(&mut line.hangers);
            if !self.tables.knows(table) {
                self.fail(format!(
                    "hanger table \"{table}\" isn't listed in traction_tables.txt"
                ));
            }
        }
        if self.good {
            if !(1..=2).contains(&contacts) {
                self.fail("\"contact_wire_num\" has to be 1 or 2");
            }
            if !(1..=2).contains(&messengers) {
                self.fail("\"catenary_wire_num\" has to be 1 or 2");
            }
            if line.messenger_tension <= 0.0 {
                self.fail("\"catenary_tension\" has to be greater than zero");
            }
        }
        line.contacts = clamp(contacts, 1, 2) as usize;
        line.messengers = clamp(messengers, 1, 2) as usize;
        line
    }

    fn hanger(&mut self, line: &mut LineType) {
        const USUAL: &str = "L10";
        let name = self.value("hanger_wire", false).unwrap_or(USUAL);
        let wire = self.tables.wires.get(name).or_else(|| {
            let instead = match name == USUAL {
                true => "the hangers have no wire data",
                false => "L10 is used",
            };
            self.faults.push(format!(
                "hanger wire \"{name}\" isn't listed in traction_tables.txt, {instead}"
            ));
            self.tables.wires.get(USUAL)
        });
        line.hanger = wire.copied().unwrap_or_default();
    }

    fn stitch(&mut self, line: &mut LineType) {
        let Some(tension) = self.number("y_tension", false).filter(|tension| *tension > 0.0) else {
            return;
        };
        line.stitch_tension = tension * DECANEWTON;
        line.stitch = self.wire("y_wire").unwrap_or_default();
        let text = self.values.get("y_length").copied().unwrap_or_default();
        let numbers: Vec<f64> = text.split_whitespace().map_while(number).collect();
        if numbers.is_empty() || !numbers.len().is_multiple_of(2) {
            self.fail("entry \"y_length\" needs pairs of numbers: minimum span and Y length");
        }
        let pairs = numbers.as_chunks().0.iter().map(|&[span, length]| (span, length));
        line.stitch_lengths = pairs.collect();
        line.stitch_lengths.sort_by(|a, b| b.0.total_cmp(&a.0));
        if line.stitch_tension >= line.messenger_tension {
            self.fail("\"y_tension\" has to be lower than \"catenary_tension\"");
        }
    }
}

impl Types {
    /// Those RuSzyna knows by itself.
    pub fn own() -> Self {
        let text = include_str!("types.txt");
        let mut faults = Vec::new();
        let own = Tables::read(text, "types.txt", &mut faults);
        let mut types = HashMap::new();
        for part in text.split("\ntype ").skip(1) {
            let mut lines = part.lines();
            let symbol = lines.next().unwrap_or_default().trim();
            let mut reader = TypeReader::new(lines, &own);
            let line = reader.read(symbol);
            if reader.good {
                types.insert(symbol.to_owned(), line);
            }
        }
        Self {
            tables: own.clone(),
            own,
            types,
            missing: HashSet::new(),
        }
    }

    /// Those of an installation for the symbols its scenery has, and RuSzyna's own. `folder` is that of the data, as `data/`. A
    /// symbol neither knows, and anything wrong with the files, is told.
    pub fn read<'a>(
        files: &dyn Files,
        folder: &str,
        symbols: impl IntoIterator<Item = &'a str>,
        faults: &mut Vec<String>,
    ) -> Self {
        let mut types = Self::own();
        let name = format!("{folder}traction_tables.txt");
        let tables = files.open(&name).ok();
        if let Some(tables) = &tables {
            types.tables = Tables::read(&decode(tables.as_slice()), &name, faults);
        }
        let mut seen = HashSet::new();
        for symbol in symbols {
            if symbol.is_empty() || !seen.insert(symbol) {
                continue;
            }
            let name = format!("{folder}traction_{symbol}.txt");
            match files.open(&name) {
                Ok(file) if tables.is_some() => {
                    let text = decode(file.as_slice());
                    let mut reader = TypeReader::new(text.lines(), &types.tables);
                    let line = reader.read(symbol);
                    let about = format!("Catenary: network type \"{symbol}\" (file \"{name}\"): ");
                    faults.extend(reader.faults.iter().map(|fault| format!("{about}{fault}")));
                    if reader.good {
                        types.types.insert(symbol.to_owned(), line);
                    } else {
                        types.types.remove(symbol);
                        types.missing.insert(symbol.to_owned());
                    }
                }
                Ok(_) => {
                    faults.push(format!(
                        "Catenary: can't open file \"{folder}traction_tables.txt\", hanger spacing and wire data unavailable"
                    ));
                }
                Err(_) if !types.types.contains_key(symbol) => {
                    types.missing.insert(symbol.to_owned());
                    faults.push(format!(
                        "Catenary: unknown network type \"{symbol}\", can't open file \"{name}\""
                    ));
                }
                Err(_) => {}
            }
        }
        types
    }

    /// The type with a symbol.
    pub fn find(&self, symbol: &str) -> Option<&LineType> {
        self.types.get(symbol)
    }

    /// The symbols which were asked for and aren't known.
    pub fn missing(&self) -> impl Iterator<Item = &str> {
        self.missing.iter().map(String::as_str)
    }

    /// The distances of the droppers in a span: from the axis of the support to the first one, between them, and from the last one
    /// to the other support.
    pub fn gaps(&self, table: &str, length: f64) -> Vec<f64> {
        let gaps = self
            .tables
            .gaps(table, length)
            .or_else(|| self.own.gaps(table, length));
        gaps.unwrap_or_else(|| Rule { end: 2.0, most: 4.0 }.gaps(length))
    }
}
