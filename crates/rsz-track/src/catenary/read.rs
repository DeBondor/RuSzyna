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

use super::entry::{
    Anchor, Chain, Condition, Connection, Disconnector, Gantry, Guy, Head, Isolation, Outlet, Plan, Pole,
    SectionInsulator, Substation, Suspension, Switch, Wreck,
};
use crate::words::shown;

mod earthing;

/// The most stays of a pole.
const MOST_GUYS: usize = 4;
/// The most samples of the ground on one side of a middle anchor.
const MOST_SAMPLES: f64 = 60.0;
/// The most faults told of one text.
const MOST_FAULTS: usize = 1000;

const GUY: &str = "\"guy\" needs six values: direction in degrees, distance in metres (2 to 15), foundation height in metres (-3 to 3), load 22 or 35, insulated 0 or 1, point on the pole 0 to 4; a pole takes up to 4 guys";
const GANTRY_GUY: &str = "\"guy\" of a gantry needs the mast (1 or 2) and then six values: direction in degrees, distance in metres (2 to 15), foundation height in metres (-3 to 3), load 22 or 35, insulated 0 or 1, point on the pole 0 to 4; a mast takes up to 4 guys";
const FOUNDATION: &str = "\"foundation\" needs two whole numbers 0-4: the execution and the texture of the cast foundation (0 - as the pole has it)";

/// The properties of a suspension: its values go up to the next one of these.
const KEYWORDS: [&str; 43] = [
    "support",
    "scheme",
    "messenger",
    "contact",
    "insulators",
    "override",
    "skin",
    "pole_skin",
    "at",
    "attach",
    "rope",
    "pole",
    "umbrella",
    "spread",
    "shared_pole",
    "above_pole",
    "no_y",
    "stay_shift",
    "strut_shift",
    "turn_by_hand",
    "lean",
    "pull_from",
    "stay_gap",
    "arms_spread",
    "rope_shift",
    "cord_shift",
    "cord_band",
    "stay_hole",
    "arrester",
    "arrester_away",
    "arrester_earth_at",
    "arrester_lead_at",
    "dismantled",
    "dismantled_steady",
    "dismantled_insulators",
    "dismantled_turn",
    "dismantled_tilt",
    "sign",
    "pole_lift",
    "guy",
    "foundation",
    "endsuspension",
    "node",
];

/// The signs a bracket can carry.
const SIGNS: [&str; 11] = [
    "we1", "we2a", "we3a", "we4a", "we4b", "we4c", "we8a", "we8b", "we8c", "we9a", "we9b",
];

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

/// Whether the two values of a foundation are good. What they choose is a model of the original, so they aren't kept.
fn is_foundation(values: &[&str]) -> bool {
    let whole = |word: &&str| {
        number(word).is_some_and(|value| (0.0..=4.0).contains(&value) && (value - value.round()).abs() < 1e-9)
    };
    values.len() == 2 && values.iter().all(whole)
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
            name: if name == "none" { String::new() } else { name.to_owned() },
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
                source.fault(name, &format!("node type \"{kind}\" isn't supported in a catenary file"));
                while source.peek().is_some_and(|word| word != "node") {
                    source.next += 1;
                }
                return;
            }
        };
        let mut reader = Reader {
            // a suspension is called as it is written, the others not at all when they have no name
            name: if kind == "suspension" { name.to_owned() } else { head.name.clone() },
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
    fn chain(&mut self, head: Head) -> Chain {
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
                        "\"dismantled\" needs one of: intact, wires, looted, poles, construction, messenger_only",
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
                "suspensions" => {
                    let names = self.list(usize::MAX);
                    chain.suspensions.extend(names.into_iter().map(str::to_owned));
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

    fn pair(&mut self) -> Option<(&'a str, &'a str)> {
        Some((self.value()?, self.value()?))
    }

    /// For each side a count and as many heights. They tell how a cut rope lies on the ground, which isn't drawn.
    fn middle_ground(&mut self) {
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

    fn section_insulator(&mut self) -> Option<SectionInsulator> {
        let (after, kind) = self.pair()?;
        let power = self.value()?;
        if kind != "resin" && kind != "ceramic" {
            let reason = format!("insulator kind \"{kind}\" isn't \"resin\" or \"ceramic\"");
            self.fail(&reason);
        }
        let mut insulator = SectionInsulator {
            after: after.to_owned(),
            ceramic: kind == "ceramic",
            power: if power == "-" { String::new() } else { power.to_owned() },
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

    fn connection(&mut self) -> Option<Connection> {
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
                "skin" => self.text(&mut gantry.skin),
                "mast" if masts >= 2 => {
                    self.fail("a gantry has two masts");
                    stopped = true;
                    break;
                }
                "mast" => {
                    self.text(&mut gantry.masts[masts]);
                    self.leg(&mut gantry.points[masts], "\"mast\" needs a type and three numbers");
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
                "distance" => self.set(&mut anchor.distance),
                "color" => self.text(&mut anchor.colours[0]),
                "top_color" => self.text(&mut anchor.colours[1]),
                "elongation" => self.set(&mut anchor.elongation),
                "missing" => anchor.missing = self.number().unwrap_or(0.0) as u32,
                "ground" => self.set(&mut anchor.ground),
                "height" => self.set(&mut anchor.height),
                "rope_height" => self.set(&mut anchor.rope_height),
                "insulators" => {
                    self.text(&mut anchor.insulators);
                    if !["new", "old", "messenger", "contact"].contains(&&*anchor.insulators) {
                        self.fail("\"insulators\" takes new, old, messenger or contact");
                    }
                }
                "guide" => {
                    if !matches!(self.value(), Some("old" | "new")) {
                        self.fail("\"guide\" takes new or old");
                    }
                }
                "dismantled" => {
                    anchor.wreck = self.value().and_then(Wreck::named);
                    if anchor.wreck.is_none() {
                        self.fail(
                            "\"dismantled\" takes intact, cut, looted, gone, construction or working",
                        );
                    }
                }
                "dismantled_weights" => {
                    if !matches!(self.value(), Some("guide" | "scattered" | "scrapped")) {
                        self.fail("\"dismantled_weights\" takes guide, scattered or scrapped");
                    }
                }
                "dismantled_lift" => {
                    self.number();
                }
                "skin" => self.text(&mut anchor.skin),
                "pole_lift" => {
                    self.set(&mut anchor.pole_lift);
                    if anchor.pole_lift.abs() > 3.0 {
                        self.fail("\"pole_lift\" goes up to 3 m either way");
                    }
                }
                "foundation" => {
                    let list = self.list(2);
                    if !is_foundation(&list) {
                        self.fail(FOUNDATION);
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

    fn suspension(&mut self, head: Head, names: &mut HashSet<String>) -> Suspension {
        let mut entry = Suspension {
            head,
            ..Suspension::default()
        };
        while let Some(key) = self.key() {
            if !KEYWORDS.contains(&key) {
                let reason = format!("unexpected token \"{}\"", shown(key));
                self.fail(&reason);
                continue;
            }
            let mut list = Vec::new();
            while let Some(word) = self.source.peek().filter(|word| !KEYWORDS.contains(word)) {
                list.push(word);
                self.source.next += 1;
            }
            self.property(key, &list, &mut entry);
        }
        if self.good {
            self.check(&mut entry, names);
        }
        entry
    }

    fn property(&mut self, key: &str, list: &[&str], entry: &mut Suspension) {
        let single = |to: &mut String| match list {
            [word] => {
                (*word).clone_into(to);
                true
            }
            _ => false,
        };
        let within = |low: f64, high: f64| match list {
            [word] => number(word).filter(|value| (low..=high).contains(value)),
            _ => None,
        };
        // the number of a property between two limits
        let mut limited = |to: &mut f64, limit: [f64; 2], reason: &str| match within(limit[0], limit[1]) {
            Some(value) => *to = value,
            None => self.fail(reason),
        };
        /// What is read only to know whether it is right: how the parts of the brackets of the original are put together.
        let mut unused = 0.0;
        const FREE: f64 = 1e-9;
        let good = match key {
            "support" => (single(&mut entry.support), "\"support\" needs exactly one node name"),
            "scheme" => {
                let values = match list {
                    [card, execution] => number(card).zip(number(execution)),
                    _ => None,
                };
                if let Some((card, execution)) = values {
                    entry.card = card as i32;
                    entry.execution = execution as i32;
                }
                (values.is_some(), "\"scheme\" needs two numbers: catalogue card and variant")
            }
            "messenger" | "contact" => {
                let held = &mut entry.holds[usize::from(key == "contact")];
                held.extend(list.iter().map(|word| (*word).to_owned()));
                return;
            }
            "insulators" => (single(&mut entry.insulators), "\"insulators\" needs exactly one set name"),
            "override" => {
                if let [role, part] = list {
                    entry.overrides.push(((*role).to_owned(), (*part).to_owned()));
                }
                (list.len() == 2, "\"override\" needs a role and a part")
            }
            "skin" => (single(&mut entry.skin), "\"skin\" needs exactly one texture name"),
            "pole_skin" => (single(&mut entry.pole_skin), "\"pole_skin\" needs exactly one texture name"),
            "at" | "attach" | "rope" => {
                let place = point(list);
                let to = match key {
                    "at" => &mut entry.at,
                    "attach" => &mut entry.attach,
                    _ => &mut entry.rope,
                };
                *to = place.or(*to);
                if place.is_none() {
                    let reason =
                        format!("\"{key}\" needs three numbers: a point in scenery coordinates");
                    self.fail(&reason);
                }
                return;
            }
            "spread" => {
                entry.spread = point(list).or(entry.spread);
                (point(list).is_some(), "\"spread\" needs three numbers: the point on the console in the plane of the cantilever")
            }
            "pole" => {
                let place = list.split_first().and_then(|(kind, rest)| {
                    Some(Pole {
                        kind: (*kind).to_owned(),
                        at: point(rest)?,
                    })
                });
                let there = place.is_some();
                entry.pole = place.or_else(|| entry.pole.take());
                (there, "\"pole\" needs a pole type and three numbers: the pole axis at the rail head in scenery coordinates")
            }
            "umbrella" => (single(&mut entry.umbrella), "\"umbrella\" needs exactly one name"),
            "pull_from" => (
                single(&mut entry.pull_from),
                "\"pull_from\" needs exactly one name: the pull-off on the next track this one goes on from",
            ),
            "shared_pole" => {
                entry.shared_pole |= list.is_empty();
                (list.is_empty(), "\"shared_pole\" takes no values")
            }
            "above_pole" => {
                entry.above_pole |= list.is_empty();
                (list.is_empty(), "\"above_pole\" takes no values")
            }
            "no_y" => {
                entry.no_stitch |= list.is_empty();
                (list.is_empty(), "\"no_y\" takes no values")
            }
            "arrester_away" => (list.is_empty(), "\"arrester_away\" takes no values"),
            "arrester" => {
                entry.arrester = within(0.0, 5.0);
                (entry.arrester.is_some(), "\"arrester\" needs one number: metres below the default place, 0-5")
            }
            "arrester_lead_at" => {
                let good = within(-10.0, 10.0).is_some_and(|value| value.abs() >= 0.3);
                (good, "\"arrester_lead_at\" needs one number: metres from the pole to the clamp on the messenger, 0.3-10, negative - in the span on the other side of the pole")
            }
            "arrester_earth_at" => (within(0.1, 5.0).is_some(), "\"arrester_earth_at\" needs one number: metres from the pole along the earthing rope, 0.1-5"),
            "dismantled" => {
                entry.condition = match list {
                    [word] => Condition::named(word),
                    _ => None,
                };
                (entry.condition.is_some(), "\"dismantled\" needs one of: intact, wires, looted, poles, construction, messenger_only")
            }
            "dismantled_steady" => (matches!(list, ["hang" | "off"]), "\"dismantled_steady\" needs \"hang\" or \"off\""),
            "dismantled_insulators" => (
                matches!(list, ["strut" | "stay" | "both"]),
                "\"dismantled_insulators\" needs \"strut\", \"stay\" or \"both\"",
            ),
            "dismantled_turn" => (within(-75.0, 75.0).is_some(), "\"dismantled_turn\" needs one number of degrees, -75 to 75"),
            "dismantled_tilt" => (within(-75.0, 75.0).is_some(), "\"dismantled_tilt\" needs one number of degrees, -75 to 75"),
            "sign" => {
                let good = list.split_first().is_some_and(|(sign, rest)| {
                    let variant = |word: &&&str| !["back", "above"].contains(*word);
                    SIGNS.contains(sign)
                        && rest.len() <= 3
                        && rest.iter().skip(1).all(|word| ["back", "above"].contains(word))
                        && rest.first().iter().all(|word| !variant(word) || ["1", "2", "3"].contains(*word))
                });
                entry.sign = if good { list[0].to_owned() } else { String::new() };
                (good, "\"sign\" needs an indicator (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), then optionally the texture variant, \"back\" and \"above\"")
            }
            "foundation" => (is_foundation(list), FOUNDATION),
            "guy" => {
                let guy = guy(list).filter(|_| entry.guys.len() < MOST_GUYS);
                entry.guys.extend(guy);
                (guy.is_some(), GUY)
            }
            "stay_hole" => (within(0.0, 50.0).is_some(), "\"stay_hole\" needs one number: the hole of the stay end the pin goes through, from the eye, from 1"),
            "cord_band" => {
                let good = matches!(list, [_, at] if number(at).is_some_and(|at| at.abs() <= 3.0 + FREE));
                (good, "\"cord_band\" needs a part and a number from -3 to 3: the band on the strut the cord goes to and its distance from the head clamp (+ towards the pole), metres")
            }
            "lean" => return limited(&mut entry.lean, [-10.0, 10.0], "\"lean\" needs one number of degrees, up to 10"),
            "pole_lift" => return limited(&mut entry.pole_lift, [-3.0, 3.0], "\"pole_lift\" needs one number of metres, up to 3: the pole raised (+) or lowered (-) against the rail head"),
            "stay_shift" => return limited(&mut entry.stay_shift, [-2.5 - FREE, 2.5 + FREE], "\"stay_shift\" needs one number from -2.5 to 2.5: the top mount moved up (+) or down (-), metres"),
            "strut_shift" => return limited(&mut entry.strut_shift, [-2.5 - FREE, 2.5 + FREE], "\"strut_shift\" needs one number from -2.5 to 2.5: the bottom (strut) mount moved up (+) or down (-), metres"),
            "rope_shift" => return limited(&mut entry.rope_shift, [-2.5 - FREE, 2.5 + FREE], "\"rope_shift\" needs one number from -2.5 to 2.5: the messenger moved along the cantilever, towards the pole (+), metres"),
            "turn_by_hand" => return limited(&mut entry.turn, [-30.0 - FREE, 30.0 + FREE], "\"turn_by_hand\" needs one number of degrees, up to 30: the cantilever turned on its hinge"),
            "stay_gap" => return limited(&mut unused, [0.0, 2.5 + FREE], "\"stay_gap\" needs one number from 0 to 2.5: the stay clamp from the head clamp along the strut, metres"),
            "arms_spread" => return limited(&mut unused, [0.0, 2.5 + FREE], "\"arms_spread\" needs one number from 0 to 2.5: half the spacing of the arms of the set along the track, metres"),
            "cord_shift" => return limited(&mut unused, [-2.5 - FREE, 2.5 + FREE], "\"cord_shift\" needs one number from -2.5 to 2.5: the cord clamp moved along the steady arm tube, towards the pole (+), metres"),
            _ => return,
        };
        if !good.0 {
            self.fail(good.1);
        }
    }

    fn check(&mut self, entry: &mut Suspension, names: &mut HashSet<String>) {
        if entry.at.is_some() || entry.attach.is_some() || entry.rope.is_some() || entry.pole.is_some() {
            if entry.at.is_none() || (entry.attach.is_none() && entry.pole.is_none()) {
                self.fail("explicit points need \"at\" and either \"attach\" or \"pole\"");
            }
            if entry.attach.is_some() && entry.pole.is_some() {
                self.fail("\"attach\" and \"pole\" can't be used together");
            }
            if entry.card == 0 {
                self.fail("explicit points need a \"scheme\"");
            }
            let needs = [
                (!entry.umbrella.is_empty(), "umbrella"),
                (entry.shared_pole, "shared_pole"),
                (entry.spread.is_some(), "spread"),
            ];
            for (there, key) in needs {
                if there && entry.pole.is_none() {
                    self.fail(&format!("\"{key}\" needs a \"pole\""));
                }
            }
        } else {
            if entry.support.is_empty() {
                self.fail("missing \"support\"");
            }
            if entry.holds.iter().all(Vec::is_empty) {
                self.fail("no spans listed under \"messenger\" or \"contact\"");
            }
        }
        if entry.holds[0].len() > 2 {
            self.fail("more than two spans listed under \"messenger\"");
        }
        if !entry.head.name.is_empty() && !names.insert(entry.head.name.clone()) {
            self.fail("duplicate suspension name");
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

    fn disconnector(&mut self, head: Head) -> Disconnector {
        let mut entry = Disconnector {
            head,
            ..Disconnector::default()
        };
        while let Some(key) = self.key() {
            match key {
                "number" => self.next().unwrap_or_default().clone_into(&mut entry.number),
                "card" => self.next().unwrap_or_default().clone_into(&mut entry.card),
                "on" => self.next().unwrap_or_default().clone_into(&mut entry.on),
                "height" => entry.height = self.next().and_then(number).unwrap_or(entry.height),
                "other_side" => entry.other_side = true,
                "state" => match self.next() {
                    Some("closed") => entry.state = Switch::Closed,
                    Some("open") => entry.state = Switch::Open,
                    Some("earthed") => entry.state = Switch::Earthed,
                    Some(word) => {
                        let word = shown(word);
                        self.fail(&format!(
                            "unknown state \"{word}\" of a disconnector (closed, open or earthed)"
                        ));
                    }
                    None => {}
                },
                "from_at" | "to_at" => {
                    let at = self.next().and_then(number).filter(|at| at.abs() <= 200.0);
                    match at {
                        Some(at) => entry.leads[usize::from(key == "to_at")] = at,
                        None => self.fail(&format!(
                            "\"{key}\" needs a number of metres from the pole, up to a span either way"
                        )),
                    }
                }
                "from" | "to" => {
                    let place = [self.next(), self.next()].map(|word| word.unwrap_or_default().to_owned());
                    if key == "from" {
                        entry.from = place;
                    } else {
                        entry.to = place;
                    }
                }
                _ => self.unexpected("a disconnector"),
            }
        }
        if entry.head.name.is_empty() {
            self.fail("a disconnector needs a name (events switch it by the name)");
        }
        if entry.from[0].is_empty() || entry.to[0].is_empty() {
            self.fail(
                "a disconnector needs \"from <chain> <suspension>\" and \"to <chain> <suspension>\"",
            );
        }
        entry
    }

    fn substation(&mut self, head: Head) -> Substation {
        let mut entry = Substation {
            head,
            ..Substation::default()
        };
        let mut placed = false;
        while let Some(key) = self.key() {
            match key {
                "cabin" => entry.cabin = true,
                "recuperation" => entry.recuperation = true,
                "at" => {
                    let place = [self.next(), self.next(), self.next()].map(|word| word.unwrap_or_default());
                    placed = point(&place).is_some();
                    match point(&place) {
                        Some(place) => entry.at = place,
                        None => self.fail("\"at\" needs three numbers"),
                    }
                }
                "voltage" => match self.next().and_then(number) {
                    Some(voltage) => entry.voltage = voltage,
                    None => self.fail("bad \"voltage\""),
                },
                "internal" => match self.next().and_then(number).filter(|ohms| *ohms > 0.0) {
                    Some(ohms) => entry.internal = ohms,
                    None => self.fail("bad \"internal\""),
                },
                "outlet" => {
                    let outlet = self.outlet();
                    entry.outlets.push(outlet);
                }
                _ => self.unexpected("a substation"),
            }
        }
        if entry.head.name.is_empty() {
            self.fail("a substation needs a name (the chains name it as their power source)");
        }
        if !placed {
            self.fail("a substation needs \"at <x> <y> <z>\"");
        }
        entry
    }

    fn outlet(&mut self) -> Outlet {
        let mut outlet = Outlet {
            name: self.next().unwrap_or_default().to_owned(),
            disconnector: String::new(),
            trip: 0.0,
            reclose: 1.0,
            repeat: 3,
            lockout: 60.0,
            partner: String::new(),
        };
        while let Some(item) = self.source.peek() {
            if !["disconnector", "partner", "trip", "reclose", "lockout", "repeat"].contains(&item) {
                break;
            }
            self.source.next += 1;
            let word = self.next().unwrap_or_default();
            match (item, number(word)) {
                ("disconnector", _) => word.clone_into(&mut outlet.disconnector),
                ("partner", _) => word.clone_into(&mut outlet.partner),
                ("trip", Some(value)) => outlet.trip = value,
                ("reclose", Some(value)) => outlet.reclose = value,
                ("lockout", Some(value)) => outlet.lockout = value,
                (_, Some(value)) => outlet.repeat = value as i32,
                (_, None) => {
                    let reason = format!("bad \"{item}\" of outlet {}", outlet.name);
                    self.fail(&reason);
                    break;
                }
            }
        }
        outlet
    }
}
