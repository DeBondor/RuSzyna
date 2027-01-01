// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_catalog.cpp, world/powerline_profile.cpp
//! An entry of the catalogue: its values, and the parts made of them.

use std::collections::{HashMap, HashSet};

use super::*;

/// A millimetre in metres.
pub(super) const MM: f64 = 0.001;

/// A line being read.
pub(super) struct Entry<'a> {
    pub(super) kind: &'a str,
    pub(super) code: &'a str,
    pub(super) values: HashMap<&'a str, &'a str>,
    pub(super) taken: HashSet<&'a str>,
    pub(super) fault: Option<String>,
}

/// The number a whole text is, with a point or a comma.
fn number(text: &str) -> Option<f64> {
    crate::catenary::read::number(&text.replace(',', "."))
}

pub(super) fn numbers(text: &str, separator: char) -> Option<Vec<f64>> {
    text.split(separator).take(100).map(number).collect()
}

impl<'a> Entry<'a> {
    pub(super) fn fail(&mut self, text: String) {
        self.fault.get_or_insert(text);
    }

    pub(super) fn find(&mut self, key: &'static str) -> Option<&'a str> {
        self.taken.insert(key);
        self.values.get(key).copied().filter(|value| !value.is_empty())
    }

    pub(super) fn text(&mut self, key: &'static str) -> &'a str {
        let value = self.find(key);
        if value.is_none() {
            self.fail(format!("{} {}: \"{key}\" is missing", self.kind, self.code));
        }
        value.unwrap_or_default()
    }

    /// A number above 0 in a unit.
    pub(super) fn positive(&mut self, key: &'static str, unit: f64) -> f64 {
        let text = self.text(key);
        match number(text).filter(|value| *value > 0.0) {
            Some(value) => value * unit,
            None => {
                self.fail(format!(
                    "{} {}: \"{key}\" isn't a number above 0: {text}",
                    self.kind, self.code
                ));
                1.0
            }
        }
    }

    pub(super) fn count(&mut self, key: &'static str, least: f64) -> u32 {
        let text = self.text(key);
        let whole = |value: &f64| *value == value.floor() && *value >= least && *value <= 1e6;
        number(text).filter(whole).unwrap_or_else(|| {
            let what = format!("isn't a whole number of at least {least}: {text}");
            self.fail(format!("{} {}: \"{key}\" {what}", self.kind, self.code));
            least
        }) as u32
    }

    pub(super) fn value(&mut self, key: &'static str, unit: f64, usual: f64) -> f64 {
        let Some(text) = self.find(key) else { return usual };
        match number(text) {
            Some(value) => value * unit,
            None => {
                self.fail(format!(
                    "{} {}: \"{key}\" isn't a number: {text}",
                    self.kind, self.code
                ));
                usual
            }
        }
    }

    pub(super) fn required(&mut self, key: &'static str) -> f64 {
        self.text(key);
        self.value(key, 1.0, 0.0)
    }

    pub(super) fn bad(&mut self, what: &str) {
        self.fail(format!("{} {}: {what}", self.kind, self.code));
    }

    /// What is only looked at for being known.
    pub(super) fn pass(&mut self, keys: &[&'a str]) {
        self.taken.extend(keys);
    }
}

pub(super) fn spun(entry: &mut Entry<'_>) -> PoleBody {
    let length = entry.positive("length", 1.0);
    let (top, base) = (entry.positive("top", MM), entry.positive("base", MM));
    for key in ["force", "break", "mass"] {
        entry.positive(key, 1.0);
    }
    entry.pass(&["mark", "transport_mass", "row"]);
    // all of them taper the same
    let taper = (base - top) / length;
    if (taper - 0.015).abs() > 0.001 {
        let told = taper * 1000.0;
        entry.bad(&format!(
            "it tapers {told:.1} mm/m, the spun poles 15 mm/m: misread?"
        ));
    }
    PoleBody {
        profile: round(length, base, top),
        mount: Mount::Usual,
    }
}

pub(super) fn zn(entry: &mut Entry<'_>) -> PoleBody {
    let length = entry.positive("length", 1.0);
    let top = [entry.positive("top_a", MM), entry.positive("top_b", MM)];
    let base = [entry.positive("base_c", MM), entry.positive("base_d", MM)];
    for key in ["force_x", "force_y", "mass"] {
        entry.positive(key, 1.0);
    }
    let (from, to) = (entry.required("openings_from"), entry.required("openings_to"));
    let count = entry.count("openings", 0.0).min(200);
    let tie = entry.required("tie") * MM;
    if from < 0.0 || to > 1.0 || tie < 0.0 || (count > 0 && from >= to) {
        entry.bad("the openings don't fit in the pole");
    }
    // they are told from the top; a tie of concrete is at both ends and between them
    let (low, high) = (length * (1.0 - to), length * (1.0 - from));
    let opening = (high - low - tie * f64::from(count + 1)) / f64::from(count.max(1));
    let openings = (0..count).map(|index| {
        let start = low + tie + f64::from(index) * (opening + tie);
        [start, start + opening]
    });
    PoleBody {
        profile: Profile {
            length,
            ends: [base, top],
            step: None,
            openings: if opening > 0.0 {
                openings.collect()
            } else {
                Vec::new()
            },
        },
        mount: Mount::Usual,
    }
}

fn door(entry: &mut Entry<'_>) {
    entry.value("door_bottom", MM, 0.0);
    if let Some(door) = entry.find("door")
        && numbers(door, 'x').is_none_or(|size| size.len() != 2)
    {
        entry.bad(&format!("door isn't <height>x<width>: {door}"));
    }
}

pub(super) fn lighting(entry: &mut Entry<'_>) -> PoleBody {
    let length = entry.positive("length", 1.0);
    let (top, base) = (entry.positive("top", MM), entry.positive("base", MM));
    let (upper, lower) = (entry.positive("upper", MM), entry.positive("lower", MM));
    let step = entry.positive("step", MM);
    for key in ["force", "break", "mass"] {
        entry.positive(key, 1.0);
    }
    door(entry);
    if step >= length || upper > lower {
        entry.bad("the step doesn't fit in the pole");
    }
    PoleBody {
        profile: Profile {
            step: Some([step, lower, upper]),
            ..round(length, base, top)
        },
        mount: Mount::Usual,
    }
}

pub(super) fn steel(entry: &mut Entry<'_>) -> PoleBody {
    let mount = match entry.text("mount") {
        "flange" => {
            entry.text("foundation");
            Mount::Flange {
                plinth: entry.positive("plinth", MM),
                bolts: entry.positive("bolts", MM),
            }
        }
        "buried" => Mount::Buried(entry.positive("depth", 1.0)),
        other => {
            entry.bad(&format!("the mount is flange or buried, not {other}"));
            Mount::Usual
        }
    };
    let height = entry.positive("height", 1.0);
    let (top, base) = (entry.positive("top", MM), entry.positive("base", MM));
    let wall = entry.positive("wall", MM);
    entry.positive("mass", 1.0);
    entry.value("moment", 1.0, 0.0);
    door(entry);
    if base < top || 2.0 * wall >= top {
        entry.bad("the tube is narrower at its foot than at its top, or its wall fills it");
    }
    let depth = match mount {
        Mount::Flange { plinth, bolts } if bolts >= plinth => {
            entry.bad("the bolts don't fit in the top of the foundation");
            0.0
        }
        Mount::Buried(depth) => depth,
        _ => 0.0,
    };
    PoleBody {
        profile: round(height + depth, base, top),
        mount,
    }
}

pub(super) fn conductor(entry: &mut Entry<'_>) -> Conductor {
    let kind = entry.text("kind");
    if !["bundle", "bare", ""].contains(&kind) {
        entry.bad(&format!("kind is bundle or bare, not {kind}"));
    }
    let wire = Conductor {
        code: entry.code.to_owned(),
        cores: entry.count("cores", 1.0),
        area: entry.positive("area", 1.0e-6),
        diameter: entry.positive("diameter", MM),
        mass: entry.positive("mass", 0.001),
        modulus: entry.positive("modulus", 1.0e6),
        expansion: entry.positive("expansion", 1.0),
        stress: entry.positive("stress", 1.0e6),
        temperature: entry.required("temperature"),
        reference_load: entry.value("load", 1.0, 1.0),
    };
    if wire.reference_load < 1.0 {
        entry.bad("load is the weight of the reference state over the bare conductor's, not below 1");
    }
    wire
}

pub(super) fn lamp(entry: &mut Entry<'_>) -> Lamp {
    entry.text("maker");
    entry.text("name");
    entry.positive("power", 1.0);
    let flux = entry.positive("flux", 1.0);
    let of_bulb = match entry.find("flux_kind") {
        Some("lamp") => true,
        None | Some("luminaire") => false,
        Some(kind) => {
            entry.bad(&format!("flux_kind is luminaire or lamp, not {kind}"));
            false
        }
    };
    let tilt = match entry.find("tilt") {
        None => [0.0; 2],
        Some(text) => {
            let range = number(text).map(|tilt| [tilt; 2]);
            let range = range.or_else(|| numbers(text, '-')?.try_into().ok());
            let good = range.filter(|[from, to]| *from >= 0.0 && *to <= STEEPEST && from <= to);
            if good.is_none() {
                entry.bad(&format!(
                    "tilt is <degrees> or <from>-<to>, from 0 to {STEEPEST}: {text}"
                ));
            }
            good.unwrap_or_default()
        }
    };
    let spigot = entry.text("spigot");
    if numbers(spigot, '-').is_none_or(|range| range.len() != 2) {
        entry.bad("spigot isn't <min>-<max>");
    }
    let beam = entry.find("beam").and_then(|text| {
        let angles = numbers(text, '/').filter(|angles| angles.len() == 2);
        let angles = angles.filter(|angles| angles.iter().all(|angle| *angle > 0.0 && *angle <= 180.0));
        if angles.is_none() {
            entry.bad(&format!(
                "beam isn't <wide>/<narrow>, each above 0 and up to 180 degrees: {text}"
            ));
        }
        angles.map(|angles| angles[0].max(angles[1]))
    });
    let ratio = entry.value("lor", 1.0, 1.0);
    if ratio <= 0.0 || ratio > 1.0 {
        entry.bad(&format!("lor is above 0 and up to 1, not {ratio}"));
    }
    let colour = entry.find("colour").and_then(|text| {
        let hex = u32::from_str_radix(text, 16)
            .ok()
            .filter(|_| text.len() == 6 && !text.starts_with('+'));
        if hex.is_none() {
            entry.bad(&format!("colour is RRGGBB in hex, not {text}"));
        }
        let [_, red, green, blue] = hex?.to_be_bytes();
        Some([red, green, blue])
    });
    // the models of an installation aren't drawn here
    entry.pass(&["model", "skin", "fit_axis", "fit_spigot", "fit_lit", "fit_unlit"]);
    Lamp {
        flux: if of_bulb { flux * ratio } else { flux },
        temperature: entry.positive("cct", 1.0),
        colour,
        tilt,
        size: [
            entry.positive("length", MM),
            entry.positive("width", MM),
            entry.positive("height", MM),
        ],
        beam,
    }
}

pub(super) fn crossarm(entry: &mut Entry<'_>) -> Crossarm {
    let length = entry.positive("length", 1.0);
    let positions = entry.text("positions");
    let places =
        numbers(positions, '/').filter(|places| places.iter().all(|place| place.abs() <= 0.5 * length));
    if places.is_none() {
        entry.bad(&format!(
            "positions isn't a list of places on the arm, a/b/c: {positions}"
        ));
    }
    Crossarm {
        drop: entry.positive("drop", 1.0),
        length,
        section: entry.positive("section", MM),
        positions: places.unwrap_or_default(),
        insulator: [
            entry.positive("insulator", MM),
            entry.positive("insulator_diameter", MM),
        ],
    }
}
