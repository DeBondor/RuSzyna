// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_catalog.cpp, world/powerline_profile.cpp
//! The catalogue of what power lines are made of: poles, arms, lamps and fittings, one entry a line, `<kind> <code> key=value ...`,
//! as `data/powerline_catalog.txt` tells itself. The numbers are kept in metres, newtons and kilograms.

use std::collections::{HashMap, HashSet};

use rsz_text::{Files, decode};

use crate::num::{clamp, lerp};

mod entry;
mod tower;

use entry::{Entry, MM};
pub(super) use tower::reach;
pub use tower::{Tower, TowerPoint, TowerWindow};

/// Gravity as the original has it here, m/s^2.
const GRAVITY: f64 = 9.80665;
/// The steepest an arm or a lamp is, degrees.
const STEEPEST: f64 = 45.0;
/// The most lines read, and the most faults told.
const MOST_LINES: usize = 100_000;
const MOST_REMARKS: usize = 1000;

/// What a pole is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// Of spun concrete, round.
    Spun,
    /// Of two branches of concrete.
    Zn,
    /// A lighting pole of spun concrete.
    Lighting,
    /// A lighting pole of steel.
    Steel,
    /// A lattice tower of a line of high voltage.
    Lattice,
}

impl Family {
    /// By its word in a scenery.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "spun" => Self::Spun,
            "zn" => Self::Zn,
            "lighting" => Self::Lighting,
            "steel" => Self::Steel,
            "lattice" => Self::Lattice,
            _ => return None,
        })
    }
}

/// How a pole stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mount {
    /// As deep in the ground as others of its family.
    Usual,
    /// So deep in the ground, metres.
    Buried(f64),
    /// Bolted to a foundation: the side of the top of that and the distance of the bolts, metres.
    Flange {
        /// The side of the square top of the foundation.
        plinth: f64,
        /// The distance of the bolts.
        bolts: f64,
    },
}

/// A cut through a pole, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Across the line.
    pub across: f64,
    /// Along it.
    pub along: f64,
    /// There is an opening between two branches.
    pub open: bool,
}

/// The shape of a pole from its butt to its top.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// Its whole length, metres.
    pub length: f64,
    /// Across the line and along it, at the butt and at the top.
    ends: [[f64; 2]; 2],
    /// The height of the step of a lighting pole, and its diameters under and over it.
    step: Option<[f64; 3]>,
    /// The openings between the branches, from and to a height over the butt.
    openings: Vec<[f64; 2]>,
}

impl Profile {
    /// The cut at a height over the butt.
    pub fn at(&self, height: f64) -> Section {
        let height = clamp(height, 0.0, self.length);
        let share = if self.length > 0.0 {
            height / self.length
        } else {
            0.0
        };
        let [butt, top] = self.ends;
        let round = |across: f64| Section {
            across,
            along: across,
            open: false,
        };
        match self.step {
            Some([step, lower, _]) if height < step => round(lerp(butt[0], lower, height / step)),
            Some([step, _, upper]) => round(lerp(upper, top[0], (height - step) / (self.length - step))),
            None => Section {
                across: lerp(butt[0], top[0], share),
                along: lerp(butt[1], top[1], share),
                open: self
                    .openings
                    .iter()
                    .any(|opening| height > opening[0] && height < opening[1]),
            },
        }
    }

    /// The heights at which its shape changes, with its ends.
    pub fn breaks(&self) -> Vec<f64> {
        let step = self.step.map(|[step, ..]| step);
        let openings = self.openings.iter().flatten().copied();
        [0.0]
            .into_iter()
            .chain(step)
            .chain(openings)
            .chain([self.length])
            .collect()
    }
}

/// A pole of the catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct PoleBody {
    /// Its shape.
    pub profile: Profile,
    /// How it stands.
    pub mount: Mount,
}

/// An arm of a lamp: up the head of the pole, round a bend, and out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    /// How far it reaches, metres.
    pub reach: f64,
    /// Over the level, degrees.
    pub tilt: f64,
    /// The diameter of its tube, metres.
    pub tube: f64,
    /// The straight part on the head, metres.
    pub vertical: f64,
    /// The radius of the bend, metres.
    pub bend: f64,
}

/// A conductor.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conductor {
    /// Its code.
    pub code: String,
    /// How many cores carry it.
    pub cores: u32,
    /// The metal of a core, square metres.
    pub area: f64,
    /// Of all of it, metres.
    pub diameter: f64,
    /// Kilograms for a metre.
    pub mass: f64,
    /// Pascals.
    pub modulus: f64,
    /// 1/K.
    pub expansion: f64,
    /// Its stress in the reference state, pascals.
    pub stress: f64,
    /// Degrees in that state.
    pub temperature: f64,
    /// Its weight in that state against that of the bare one: more with ice.
    pub reference_load: f64,
}

impl Conductor {
    /// The metal which carries the tension, square metres.
    pub fn loaded_area(&self) -> f64 {
        self.area * f64::from(self.cores)
    }

    /// The weight of a metre over the metal which carries it, N/m^3.
    pub(super) fn specific_weight(&self, load: f64) -> f64 {
        self.mass * GRAVITY * load / self.loaded_area()
    }
}

/// A lamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// The light it gives out, lumens.
    pub flux: f64,
    /// The colour of its light, kelvins.
    pub temperature: f64,
    /// That colour, 0 to 255, where it isn't of its temperature.
    pub colour: Option<[u8; 3]>,
    /// How steep it can be set on its arm, degrees.
    pub tilt: [f64; 2],
    /// Its length, width and height, metres.
    pub size: [f64; 3],
    /// The wider angle of its beam, degrees.
    pub beam: Option<f64>,
}

/// The bracket a bundle of cores hangs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clamp {
    /// Under the top of the pole, metres.
    pub drop: f64,
    /// Out of the face of the pole, metres.
    pub offset: f64,
    /// Metres.
    pub width: f64,
    /// Metres.
    pub height: f64,
}

/// A crossarm with pin insulators.
#[derive(Clone, Debug, PartialEq)]
pub struct Crossarm {
    /// Under the top of the pole, metres.
    pub drop: f64,
    /// Metres.
    pub length: f64,
    /// The side of its section, metres.
    pub section: f64,
    /// The insulators along the arm from the pole, metres.
    pub positions: Vec<f64>,
    /// The height and the diameter of an insulator, metres.
    pub insulator: [f64; 2],
}

/// A fault of the catalogue, or something in it which isn't known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remark {
    /// The line it is in.
    pub line: usize,
    /// What it is.
    pub text: String,
    /// The entry is left out; otherwise only told.
    pub is_fault: bool,
}

/// The catalogue.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Catalog {
    poles: HashMap<(Family, String), PoleBody>,
    towers: HashMap<String, Tower>,
    arms: HashMap<String, Arm>,
    conductors: HashMap<String, Conductor>,
    lamps: HashMap<String, Lamp>,
    clamps: HashMap<String, Clamp>,
    crossarms: HashMap<String, Crossarm>,
    depths: HashMap<Family, f64>,
    clearances: HashMap<String, f64>,
    /// The luminous intensity which is drawn as a light of the power 100 %, candelas.
    intensity: Option<f64>,
    /// What was wrong.
    pub remarks: Vec<Remark>,
}

/// Splits a line at spaces; what is in quotes stays whole. None: a quote is left open.
fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for letter in line.chars() {
        match letter {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '#' if !quoted => break,
            ' ' | '\t' | '\r' if !quoted => words.extend(word.take()),
            _ => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    (!quoted).then_some(words)
}

impl Catalog {
    /// That of an installation. None: it has none.
    pub fn open(files: &dyn Files, name: &str) -> Option<Self> {
        let file = files.open(name).ok()?;
        Some(Self::parse(&decode(file.as_slice())))
    }

    /// Reads a catalogue.
    pub fn parse(text: &str) -> Self {
        let mut catalog = Self::default();
        let mut sources = HashSet::new();
        let mut named = Vec::new();
        let mut towers = Vec::new();
        for (index, line) in text.lines().take(MOST_LINES).enumerate() {
            let line_number = index + 1;
            let Some(words) = words(line) else {
                catalog.remark(line_number, "a quote is left open".to_owned(), true);
                continue;
            };
            let Some((kind, rest)) = words.split_first() else {
                continue;
            };
            let Some((code, pairs)) = rest.split_first() else {
                catalog.remark(line_number, format!("{kind}: the code is missing"), true);
                continue;
            };
            let split: Option<HashMap<&str, &str>> = pairs
                .iter()
                .map(|pair| pair.split_once('=').filter(|(key, _)| !key.is_empty()))
                .collect();
            let Some(values) = split else {
                let bad = pairs.iter().find(|pair| pair.find('=').is_none_or(|at| at == 0));
                let bad = bad.map_or("", |bad| bad);
                catalog.remark(
                    line_number,
                    format!("{kind} {code}: \"{bad}\" isn't a key=value"),
                    true,
                );
                continue;
            };
            let mut entry = Entry {
                kind,
                code,
                values,
                taken: HashSet::new(),
                fault: None,
            };
            if kind == "source" {
                entry.text("url");
                entry.text("title");
                sources.insert(code.clone());
                named.push((line_number, String::new()));
            } else {
                let source = entry.text("src").to_owned();
                named.push((line_number, source));
                entry.pass(&["check"]);
            }
            if kind != "source" && !catalog.entry(&mut entry) {
                let text = format!("an entry of an unknown kind \"{kind}\" is skipped");
                catalog.remark(line_number, text, false);
                named.pop();
                continue;
            }
            let Entry {
                fault, taken, values, ..
            } = entry;
            if kind == "pole_lattice" && fault.is_none() {
                towers.push((line_number, code.clone()));
            }
            if let Some(fault) = fault {
                catalog.remark(line_number, fault, true);
            }
            let mut unknown: Vec<&&str> = values.keys().filter(|key| !taken.contains(*key)).collect();
            unknown.sort_unstable();
            for key in unknown {
                let text = format!("{kind} {code}: \"{key}\" isn't known, skipped");
                catalog.remark(line_number, text, false);
            }
        }
        for (line, source) in named {
            if !source.is_empty() && !sources.contains(&source) {
                catalog.remark(line, format!("the source {source} isn't in the catalogue"), true);
            }
        }
        // a tower goes with its conductors, which may stand after it
        for (line, code) in towers {
            let Some(tower) = catalog.towers.get(&code) else {
                continue;
            };
            let wires = [tower.phase_wire.clone(), tower.earth_wire.clone()];
            for wire in wires {
                if !catalog.conductors.contains_key(&wire) {
                    catalog.remark(line, format!("the conductor {wire} isn't in the catalogue"), true);
                    catalog.towers.remove(&code);
                }
            }
        }
        catalog
    }

    fn remark(&mut self, line: usize, text: String, is_fault: bool) {
        if self.remarks.len() < MOST_REMARKS {
            self.remarks.push(Remark { line, text, is_fault });
        }
    }

    /// Takes an entry. False: its kind isn't known.
    fn entry(&mut self, entry: &mut Entry<'_>) -> bool {
        let code = entry.code.to_owned();
        /// Puts what was read into a list, unless it was wrong or is there already.
        fn put<K: std::hash::Hash + Eq, V>(
            list: &mut HashMap<K, V>,
            key: K,
            value: V,
            entry: &mut Entry<'_>,
        ) {
            if entry.fault.is_none() && list.contains_key(&key) {
                entry.fail(format!("{} {} is there twice", entry.kind, entry.code));
            }
            if entry.fault.is_none() {
                list.insert(key, value);
            }
        }
        match entry.kind {
            "pole_spun" => {
                let body = entry::spun(entry);
                put(&mut self.poles, (Family::Spun, code), body, entry);
            }
            "pole_zn" => {
                let body = entry::zn(entry);
                put(&mut self.poles, (Family::Zn, code), body, entry);
            }
            "pole_lighting" => {
                let body = entry::lighting(entry);
                put(&mut self.poles, (Family::Lighting, code), body, entry);
            }
            "pole_steel" => {
                let body = entry::steel(entry);
                put(&mut self.poles, (Family::Steel, code), body, entry);
            }
            "pole_lattice" => {
                let tower = tower::tower(entry);
                put(&mut self.towers, code, tower, entry);
            }
            "arm" => {
                let arm = Arm {
                    reach: entry.positive("reach", 0.01),
                    tilt: entry.required("tilt"),
                    tube: entry.positive("tube", MM),
                    vertical: entry.positive("vertical", MM),
                    bend: entry.positive("bend", MM),
                };
                entry.positive("height", 0.01);
                entry.positive("mass", 1.0);
                if !(0.0..=STEEPEST).contains(&arm.tilt) {
                    entry.bad(&format!("tilt is from 0 to {STEEPEST} degrees, not {}", arm.tilt));
                }
                put(&mut self.arms, code, arm, entry);
            }
            "conductor" => {
                let wire = entry::conductor(entry);
                put(&mut self.conductors, code, wire, entry);
            }
            "luminaire" => {
                let lamp = entry::lamp(entry);
                put(&mut self.lamps, code, lamp, entry);
            }
            "embedment" => {
                let family = Family::named(entry.code);
                let family = family.filter(|family| !matches!(family, Family::Steel | Family::Lattice));
                if family.is_none() {
                    entry.bad("the family is spun, zn or lighting");
                }
                let depth = entry.positive("depth", 1.0);
                put(&mut self.depths, family.unwrap_or(Family::Spun), depth, entry);
            }
            "clearance" => {
                let height = entry.positive("height", 1.0);
                put(&mut self.clearances, code, height, entry);
            }
            "clamp" => {
                let clamp = Clamp {
                    drop: entry.positive("drop", 1.0),
                    offset: entry.positive("offset", 1.0),
                    width: entry.positive("width", MM),
                    height: entry.positive("height", MM),
                };
                entry.positive("depth", MM);
                put(&mut self.clamps, code, clamp, entry);
            }
            "crossarm" => {
                let arm = entry::crossarm(entry);
                put(&mut self.crossarms, code, arm, entry);
            }
            "photometry" => {
                let intensity = entry.positive("reference", 1.0);
                if entry.fault.is_none() && self.intensity.is_some() {
                    entry.fail("photometry is there twice".to_owned());
                } else if entry.fault.is_none() {
                    self.intensity = Some(intensity);
                }
            }
            _ => return false,
        }
        true
    }

    /// A lattice tower.
    pub fn tower(&self, code: &str) -> Option<&Tower> {
        self.towers.get(code)
    }

    /// All lattice towers with their codes.
    pub fn towers(&self) -> impl Iterator<Item = (&str, &Tower)> {
        self.towers.iter().map(|(code, tower)| (&**code, tower))
    }

    /// A pole, but for a lattice tower.
    pub fn pole(&self, family: Family, code: &str) -> Option<&PoleBody> {
        self.poles.get(&(family, code.to_owned()))
    }

    /// An arm.
    pub fn arm(&self, code: &str) -> Option<&Arm> {
        self.arms.get(code)
    }

    /// A conductor.
    pub fn conductor(&self, code: &str) -> Option<&Conductor> {
        self.conductors.get(code)
    }

    /// All conductors.
    pub fn conductors(&self) -> impl Iterator<Item = &Conductor> {
        self.conductors.values()
    }

    /// The codes of all poles but the lattice towers.
    pub fn poles(&self) -> impl Iterator<Item = (Family, &str)> {
        self.poles.keys().map(|(family, code)| (*family, &**code))
    }

    /// A lamp.
    pub fn lamp(&self, code: &str) -> Option<&Lamp> {
        self.lamps.get(code)
    }

    /// A bracket for a bundle.
    pub fn clamp(&self, code: &str) -> Option<&Clamp> {
        self.clamps.get(code)
    }

    /// A crossarm.
    pub fn crossarm(&self, code: &str) -> Option<&Crossarm> {
        self.crossarms.get(code)
    }

    /// How deep poles of a family stand in the ground, metres.
    pub fn depth(&self, family: Family) -> Option<f64> {
        self.depths.get(&family).copied()
    }

    /// The least height of something over something, metres.
    pub fn clearance(&self, over: &str) -> Option<f64> {
        self.clearances.get(over).copied()
    }

    /// The luminous intensity which is drawn as a light of the power 100 %, candelas.
    pub fn intensity(&self) -> Option<f64> {
        self.intensity
    }
}

fn round(length: f64, butt: f64, top: f64) -> Profile {
    Profile {
        length,
        ends: [[butt; 2], [top; 2]],
        ..Profile::default()
    }
}
