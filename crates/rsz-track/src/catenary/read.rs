// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_suspension.cpp
//! Reads the entries of a line made by types:
//!
//! ```text
//! node <max> <min> <name> suspension|chain|gantry|anchor|earthing|disconnector|substation <property> <values>... end<kind>
//! ```
//!
//! An entry with a fault is left out and told; the next one is read as if nothing had happened.

use std::collections::HashSet;
use std::fmt::Write as _;

use rsz_core::glam::DVec3;

use super::entry::{Anchor, Fallen, Gantry, Guy, Head, Plan, PlateNumber, Wreck};
use crate::num::clamp;
use crate::words::shown;

mod chain;
mod earthing;
mod electric;
mod suspension;

/// The most stays of a pole.
const MOST_GUYS: usize = 4;
/// The most samples of the ground on one side of a middle anchor.
const MOST_SAMPLES: f64 = 60.0;
/// The most faults told of one text.
const MOST_FAULTS: usize = 1000;

const GUY: &str = "\"guy\" needs six values: direction in degrees, distance in metres (2 to 15), foundation height in metres (-3 to 3), load 22 or 35, insulated 0 or 1, point on the pole 0 to 4; a pole takes up to 4 guys";
const GANTRY_GUY: &str = "\"guy\" of a gantry needs the mast (1 or 2) and then six values: direction in degrees, distance in metres (2 to 15), foundation height in metres (-3 to 3), load 22 or 35, insulated 0 or 1, point on the pole 0 to 4; a mast takes up to 4 guys";
const FOUNDATION: &str = "\"foundation\" needs two whole numbers 0-4: the execution and the texture of the cast foundation (0 - as the pole has it)";

const PLATE: &str = "\"number\" needs the km of the line (0-9999) and the number of the support on it (1-999), then optionally \"manual\"";

/// The values of a `number`.
fn plate_number(values: &[&str]) -> Option<PlateNumber> {
    let (numbers, manual) = match values {
        [km, sequence] => ([km, sequence], false),
        [km, sequence, "manual"] => ([km, sequence], true),
        _ => return None,
    };
    let whole = |word: &str| word.parse::<u32>().ok().filter(|_| !word.starts_with('+'));
    let (km, sequence) = (whole(numbers[0])?, whole(numbers[1])?);
    (km <= 9999 && (1..=999).contains(&sequence)).then_some(PlateNumber { km, sequence, manual })
}

/// A whole word which is a number.
pub(super) fn number(word: &str) -> Option<f64> {
    word.parse().ok().filter(|value: &f64| value.is_finite())
}

fn point(words: &[&str]) -> Option<DVec3> {
    let [x, y, z] = words else { return None };
    Some(DVec3::new(number(x)?, number(y)?, number(z)?))
}

/// The words of a text and what is wrong with them.
struct Source<'a> {
    words: &'a [&'a str],
    next: usize,
    name: &'a str,
    faults: &'a mut Vec<String>,
}

impl<'a> Source<'a> {
    fn fault(&mut self, entry: &str, reason: &str) {
        if self.faults.len() >= MOST_FAULTS {
            return;
        }
        let mut text = format!("Bad catenary file \"{}\"", self.name);
        if !entry.is_empty() {
            let _ = write!(text, ", suspension \"{entry}\"");
        }
        let _ = write!(text, ": {reason}");
        self.faults.push(text);
    }

    fn peek(&self) -> Option<&'a str> {
        self.words.get(self.next).copied()
    }

    fn take(&mut self) -> Option<&'a str> {
        let word = self.peek()?;
        self.next += 1;
        Some(word)
    }
}

/// An entry being read.
struct Reader<'s, 'a> {
    source: &'s mut Source<'a>,
    /// The word which ends it.
    end: &'static str,
    name: String,
    key: &'a str,
    good: bool,
}

impl<'a> Reader<'_, 'a> {
    fn fail(&mut self, reason: &str) {
        let name = std::mem::take(&mut self.name);
        self.source.fault(&name, reason);
        self.name = name;
        self.good = false;
    }

    /// The next property. None at the end of the entry, and before the next one, which stays to be read.
    fn key(&mut self) -> Option<&'a str> {
        match self.source.peek() {
            Some(word) if word == self.end => {
                self.source.next += 1;
                None
            }
            Some(word) if word != "node" => {
                self.source.next += 1;
                self.key = word;
                Some(word)
            }
            _ => {
                let missing = format!("missing \"{}\"", self.end);
                self.fail(&missing);
                None
            }
        }
    }

    /// A value of a property.
    fn value(&mut self) -> Option<&'a str> {
        let word = self.source.peek().filter(|word| *word != self.end);
        if word.is_none() {
            let reason = format!("\"{}\" needs a value", self.key);
            self.fail(&reason);
            return None;
        }
        self.source.take()
    }

    fn text(&mut self, to: &mut String) {
        if let Some(word) = self.value() {
            word.clone_into(to);
        }
    }

    fn number(&mut self) -> Option<f64> {
        let word = self.value()?;
        let value = number(word);
        if value.is_none() {
            let reason = format!("\"{}\" needs a number", self.key);
            self.fail(&reason);
        }
        value
    }

    fn set(&mut self, to: &mut f64) {
        if let Some(value) = self.number() {
            *to = value;
        }
    }

    /// Passes over a word, if it is the next one.
    fn optional(&mut self, word: &str) -> bool {
        let there = self.source.peek() == Some(word);
        self.source.next += usize::from(there);
        there
    }

    /// Up to `most` words of this entry.
    fn list(&mut self, most: usize) -> Vec<&'a str> {
        let mut list = Vec::new();
        while list.len() < most {
            match self.source.peek() {
                Some(word) if word != self.end && word != "node" => {
                    list.push(word);
                    self.source.next += 1;
                }
                _ => break,
            }
        }
        list
    }

    fn unexpected(&mut self, of: &str) {
        let reason = format!("unexpected token \"{}\" in {of}", shown(self.key));
        self.fail(&reason);
    }
}

/// A stay by its six values.
fn guy(values: &[&str]) -> Option<Guy> {
    let values: Vec<f64> = values.iter().map(|word| number(word)).collect::<Option<_>>()?;
    let [heading, distance, height, load, insulated, at] = values[..] else {
        return None;
    };
    let good = (2.0..=15.0).contains(&distance)
        && height.abs() <= 3.0
        && [22.0, 35.0].contains(&load)
        && [0.0, 1.0].contains(&insulated)
        && (0.0..=4.0).contains(&at)
        && at == at.floor();
    good.then(|| Guy {
        heading: heading.rem_euclid(360.0),
        distance,
        height,
        heavy: load == 35.0,
        insulated: insulated == 1.0,
    })
}

/// The values of a `foundation`.
fn foundation(values: &[&str]) -> Option<[u32; 2]> {
    let whole = |word: &str| {
        let value = number(word).filter(|value| (0.0..=4.0).contains(value))?;
        ((value - value.round()).abs() < 1e-9).then(|| value.round() as u32)
    };
    match values {
        [execution, texture] => Some([whole(execution)?, whole(texture)?]),
        _ => None,
    }
}

impl Plan {
    /// Reads the words of a text. `name` is what the faults call it. With `whole`, a chain which names a suspension there isn't is
    /// left out; the entries of a scenery come one by one, so there it is [`Plan::check_chains`] which does it once all are read.
    pub fn read(words: &[&str], name: &str, whole: bool, faults: &mut Vec<String>) -> Self {
        let mut plan = Self::default();
        let mut names = HashSet::new();
        let mut source = Source {
            words,
            next: 0,
            name,
            faults,
        };
        while let Some(word) = source.take() {
            match word {
                "skin" => match source.take() {
                    Some(skin) => skin.clone_into(&mut plan.skin),
                    None => source.fault("", "\"skin\" without a texture name"),
                },
                "node" if source.next + 4 > words.len() => {
                    source.fault("", "incomplete \"node\" entry at the end of the file");
                    break;
                }
                "node" => plan.node(&mut source, &mut names),
                _ => source.fault("", &format!("unexpected token \"{}\"", shown(word))),
            }
        }
        if whole {
            plan.check_chains(name, faults);
        }
        plan
    }

    /// Leaves out the chains which name a suspension there isn't.
    pub fn check_chains(&mut self, name: &str, faults: &mut Vec<String>) {
        let known: HashSet<&str> = self.suspensions.iter().map(|entry| &*entry.head.name).collect();
        self.chains.retain(|chain| {
            let missing = chain.suspensions.iter().find(|name| !known.contains(name.as_str()));
            if let Some(missing) = missing {
                faults.push(format!(
                    "Bad catenary file \"{name}\", suspension \"{}\": chain refers to suspension \"{missing}\" which isn't in the file; the chain is left out",
                    chain.head.name
                ));
            }
            missing.is_none()
        });
    }

    /// Adds what another text has.
    pub fn append(&mut self, mut other: Self) {
        if !other.skin.is_empty() {
            self.skin = other.skin;
        }
        self.suspensions.append(&mut other.suspensions);
        self.chains.append(&mut other.chains);
        self.gantries.append(&mut other.gantries);
        self.anchors.append(&mut other.anchors);
        self.earthings.append(&mut other.earthings);
        self.disconnectors.append(&mut other.disconnectors);
        self.substations.append(&mut other.substations);
    }

    fn node(&mut self, source: &mut Source<'_>, names: &mut HashSet<String>) {
        let words = source.words;
        let start = source.next;
        source.next += 4;
        let ranges = [number(words[start]), number(words[start + 1])];
        let name = words[start + 2];
        let good = ranges.iter().all(Option::is_some);
        if !good {
            source.fault(name, "visibility range isn't a number");
        }
        let head = Head {
            name: if name == "none" {
                String::new()
            } else {
                name.to_owned()
            },
            range_max: ranges[0].unwrap_or(0.0),
            range_min: ranges[1].unwrap_or(0.0),
        };
        let kind = words[start + 3];
        let end = match kind {
            "suspension" => "endsuspension",
            "chain" => "endchain",
            "gantry" => "endgantry",
            "anchor" => "endanchor",
            "earthing" => "endearthing",
            "disconnector" => "enddisconnector",
            "substation" => "endsubstation",
            _ => {
                let kind = shown(kind);
                source.fault(
                    name,
                    &format!("node type \"{kind}\" isn't supported in a catenary file"),
                );
                while source.peek().is_some_and(|word| word != "node") {
                    source.next += 1;
                }
                return;
            }
        };
        let mut reader = Reader {
            // a suspension is called as it is written, the others not at all when they have no name
            name: if kind == "suspension" {
                name.to_owned()
            } else {
                head.name.clone()
            },
            source,
            end,
            key: "",
            good,
        };
        match kind {
            "suspension" => {
                let entry = reader.suspension(head, names);
                self.suspensions.extend(reader.good.then_some(entry));
            }
            "chain" => {
                let entry = reader.chain(head);
                self.chains.extend(reader.good.then_some(entry));
            }
            "gantry" => {
                let entry = reader.gantry(head);
                self.gantries.extend(reader.good.then_some(entry));
            }
            "anchor" => {
                let entry = reader.anchor(head);
                self.anchors.extend(reader.good.then_some(entry));
            }
            "earthing" => {
                let entry = reader.earthing(head);
                self.earthings.extend(reader.good.then_some(entry));
            }
            "disconnector" => {
                let entry = reader.disconnector(head);
                self.disconnectors.extend(reader.good.then_some(entry));
            }
            _ => {
                let entry = reader.substation(head);
                self.substations.extend(reader.good.then_some(entry));
            }
        }
    }
}

impl<'a> Reader<'_, 'a> {
    fn gantry(&mut self, head: Head) -> Gantry {
        let mut gantry = Gantry {
            head,
            side: 1,
            ..Gantry::default()
        };
        let mut masts = 0;
        let mut stopped = false;
        while let Some(key) = self.key() {
            match key {
                "beam" => self.text(&mut gantry.beam),
                "level" => gantry.high = self.value() == Some("high"),
                "side" => gantry.side = if self.value() == Some("-1") { -1 } else { 1 },
                "reversed" => gantry.reversed = true,
                "number" => gantry.number = self.plate_number(),
                "skin" => self.text(&mut gantry.skin),
                "mast" if masts >= 2 => {
                    self.fail("a gantry has two masts");
                    stopped = true;
                    break;
                }
                "mast" => {
                    self.text(&mut gantry.masts[masts]);
                    self.leg(
                        &mut gantry.points[masts],
                        "\"mast\" needs a type and three numbers",
                    );
                    masts += 1;
                }
                "tip" if masts != 1 => {
                    self.fail("\"tip\" goes after the one mast of a single beam element");
                    stopped = true;
                    break;
                }
                "tip" => {
                    self.leg(&mut gantry.points[1], "\"tip\" needs three numbers");
                    masts += 1;
                }
                "guy" => {
                    let which = self.value();
                    let list = self.list(6);
                    let mast = match which {
                        Some("1") => Some(0),
                        Some("2") => Some(1),
                        _ => None,
                    };
                    let place = mast.filter(|mast| gantry.guys[*mast].len() < MOST_GUYS);
                    match place.zip(guy(&list)) {
                        Some((mast, guy)) => gantry.guys[mast].push(guy),
                        None => self.fail(GANTRY_GUY),
                    }
                }
                _ => self.unexpected("a gantry"),
            }
        }
        if stopped {
            self.fail("missing \"endgantry\"");
        }
        if masts != 2 || gantry.beam.is_empty() {
            self.fail(
                "a gantry needs a beam and two masts (or one mast and the tip of a single beam element)",
            );
        }
        gantry
    }

    /// The two values of a `number`, and the word `manual` if it is right behind them.
    fn plate_number(&mut self) -> Option<PlateNumber> {
        let mut values = vec![self.value()?, self.value()?];
        if self.optional("manual") {
            values.push("manual");
        }
        let number = plate_number(&values);
        if number.is_none() {
            self.fail(PLATE);
        }
        number
    }

    fn leg(&mut self, to: &mut DVec3, reason: &str) {
        for axis in 0..3 {
            match self.value().and_then(number) {
                Some(value) => to[axis] = value,
                None => {
                    self.fail(reason);
                    break;
                }
            }
        }
    }

    fn anchor(&mut self, head: Head) -> Anchor {
        let mut anchor = Anchor {
            head,
            ..Anchor::default()
        };
        let (mut has_pole, mut has_toward) = (false, false);
        while let Some(key) = self.key() {
            match key {
                "device" => self.text(&mut anchor.device),
                "network" => self.text(&mut anchor.kind),
                "pole" => {
                    self.text(&mut anchor.pole.kind);
                    self.point(&mut anchor.pole.at);
                    has_pole = true;
                }
                "toward" => {
                    self.point(&mut anchor.toward);
                    has_toward = true;
                }
                "on" => self.text(&mut anchor.on),
                "gantry" => {
                    let name = self.value().unwrap_or_default().to_owned();
                    let mast = self.number().unwrap_or(1.0);
                    anchor.portal = Some((name, usize::from(mast > 1.5)));
                }
                "file" => self.text(&mut anchor.file),
                "number" => anchor.number = self.plate_number(),
                "distance" => self.set(&mut anchor.distance),
                "color" => self.text(&mut anchor.colours[0]),
                "top_color" => self.text(&mut anchor.colours[1]),
                "elongation" => self.set(&mut anchor.elongation),
                "missing" => anchor.missing = self.number().unwrap_or(0.0) as u32,
                "ground" => self.set(&mut anchor.ground),
                "height" => self.set(&mut anchor.height),
                "rope_height" => self.set(&mut anchor.rope_height),
                "shift" => self.set(&mut anchor.shift),
                // the arms which catch the weights aren't drawn
                "safety" => {
                    let way = self.value();
                    anchor.safety_up = way == Some("up");
                    if !matches!(way, Some("up" | "down")) {
                        self.fail("\"safety\" takes up or down: the way the arms 4600 of the device go");
                    }
                }
                "insulators" => {
                    self.text(&mut anchor.insulators);
                    if !["new", "old", "messenger", "contact"].contains(&&*anchor.insulators) {
                        self.fail("\"insulators\" takes new, old, messenger or contact");
                    }
                }
                "guide" => {
                    let guide = self.value();
                    anchor.old_guide = guide == Some("old");
                    if !matches!(guide, Some("old" | "new")) {
                        self.fail("\"guide\" takes new or old");
                    }
                }
                "dismantled" => {
                    anchor.wreck = self.value().and_then(Wreck::named);
                    if anchor.wreck.is_none() {
                        self.fail("\"dismantled\" takes intact, cut, looted, gone, construction or working");
                    }
                }
                "dismantled_weights" => {
                    anchor.fallen = match self.value() {
                        Some("guide") => Fallen::Guide,
                        Some("scattered") => Fallen::Scattered,
                        Some("scrapped") => Fallen::Scrapped,
                        _ => {
                            self.fail("\"dismantled_weights\" takes guide, scattered or scrapped");
                            Fallen::Guide
                        }
                    };
                }
                "dismantled_lift" => {
                    self.set(&mut anchor.fallen_lift);
                    anchor.fallen_lift = clamp(anchor.fallen_lift, -1.0, 1.0);
                }
                "skin" => self.text(&mut anchor.skin),
                "pole_lift" => {
                    self.set(&mut anchor.pole_lift);
                    if anchor.pole_lift.abs() > 3.0 {
                        self.fail("\"pole_lift\" goes up to 3 m either way");
                    }
                }
                "foundation_lift" => {
                    self.set(&mut anchor.foundation_lift);
                    if anchor.foundation_lift.abs() > 3.0 {
                        anchor.foundation_lift = 0.0;
                        self.fail("\"foundation_lift\" goes up to 3 m either way");
                    }
                }
                "foundation" => {
                    let list = self.list(2);
                    match foundation(&list) {
                        Some(chosen) => anchor.foundation = chosen,
                        None => self.fail(FOUNDATION),
                    }
                }
                "guy" => {
                    let list = self.list(6);
                    match guy(&list).filter(|_| anchor.guys.len() < MOST_GUYS) {
                        Some(guy) => anchor.guys.push(guy),
                        None => self.fail(GUY),
                    }
                }
                _ => self.unexpected("an anchor"),
            }
        }
        if !has_pole || !has_toward {
            self.fail("an anchor needs \"pole\" and \"toward\"");
        }
        anchor
    }

    fn point(&mut self, to: &mut DVec3) {
        for axis in 0..3 {
            self.set(&mut to[axis]);
        }
    }

    /// The word after a property, if there is one: these entries take whatever comes.
    fn next(&mut self) -> Option<&'a str> {
        let word = self.source.take();
        if word.is_none() {
            let reason = format!("unexpected token \"{}\" in {}", self.key, &self.end[3..]);
            self.fail(&reason);
        }
        word
    }
}
