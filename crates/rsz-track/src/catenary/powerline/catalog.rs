// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_catalog.cpp, world/powerline_profile.cpp
//! The catalogue of what power lines are made of: poles, arms, lamps and fittings, one entry a line, `<kind> <code> key=value ...`,
//! as `data/powerline_catalog.txt` tells itself. The numbers are kept in metres, newtons and kilograms.

use std::collections::{HashMap, HashSet};

use rsz_text::{Files, decode};

use crate::num::{clamp, lerp};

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
}

impl Family {
    /// By its word in a scenery.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "spun" => Self::Spun,
            "zn" => Self::Zn,
            "lighting" => Self::Lighting,
            "steel" => Self::Steel,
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

/// A line being read.
struct Entry<'a> {
    kind: &'a str,
    code: &'a str,
    values: HashMap<&'a str, &'a str>,
    taken: HashSet<&'a str>,
    fault: Option<String>,
}

/// The number a whole text is, with a point or a comma.
fn number(text: &str) -> Option<f64> {
    super::super::read::number(&text.replace(',', "."))
}

fn numbers(text: &str, separator: char) -> Option<Vec<f64>> {
    text.split(separator).take(100).map(number).collect()
}

impl<'a> Entry<'a> {
    fn fail(&mut self, text: String) {
        self.fault.get_or_insert(text);
    }

    fn find(&mut self, key: &'static str) -> Option<&'a str> {
        self.taken.insert(key);
        self.values.get(key).copied().filter(|value| !value.is_empty())
    }

    fn text(&mut self, key: &'static str) -> &'a str {
        let value = self.find(key);
        if value.is_none() {
            self.fail(format!("{} {}: \"{key}\" is missing", self.kind, self.code));
        }
        value.unwrap_or_default()
    }

    /// A number above 0 in a unit.
    fn positive(&mut self, key: &'static str, unit: f64) -> f64 {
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

    fn count(&mut self, key: &'static str, least: f64) -> u32 {
        let text = self.text(key);
        let whole = |value: &f64| *value == value.floor() && *value >= least && *value <= 1e6;
        number(text).filter(whole).unwrap_or_else(|| {
            let what = format!("isn't a whole number of at least {least}: {text}");
            self.fail(format!("{} {}: \"{key}\" {what}", self.kind, self.code));
            least
        }) as u32
    }

    fn value(&mut self, key: &'static str, unit: f64, usual: f64) -> f64 {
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

    fn required(&mut self, key: &'static str) -> f64 {
        self.text(key);
        self.value(key, 1.0, 0.0)
    }

    fn bad(&mut self, what: &str) {
        self.fail(format!("{} {}: {what}", self.kind, self.code));
    }

    /// What is only looked at for being known.
    fn pass(&mut self, keys: &[&'a str]) {
        self.taken.extend(keys);
    }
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

const MM: f64 = 0.001;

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
                let body = spun(entry);
                put(&mut self.poles, (Family::Spun, code), body, entry);
            }
            "pole_zn" => {
                let body = zn(entry);
                put(&mut self.poles, (Family::Zn, code), body, entry);
            }
            "pole_lighting" => {
                let body = lighting(entry);
                put(&mut self.poles, (Family::Lighting, code), body, entry);
            }
            "pole_steel" => {
                let body = steel(entry);
                put(&mut self.poles, (Family::Steel, code), body, entry);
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
                let wire = conductor(entry);
                put(&mut self.conductors, code, wire, entry);
            }
            "luminaire" => {
                let lamp = lamp(entry);
                put(&mut self.lamps, code, lamp, entry);
            }
            "embedment" => {
                let family = Family::named(entry.code).filter(|family| *family != Family::Steel);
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
                let arm = crossarm(entry);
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

    /// A pole.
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

    /// The codes of all poles.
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

fn spun(entry: &mut Entry<'_>) -> PoleBody {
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

fn zn(entry: &mut Entry<'_>) -> PoleBody {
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

fn lighting(entry: &mut Entry<'_>) -> PoleBody {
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

fn steel(entry: &mut Entry<'_>) -> PoleBody {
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

fn conductor(entry: &mut Entry<'_>) -> Conductor {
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

fn lamp(entry: &mut Entry<'_>) -> Lamp {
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

fn crossarm(entry: &mut Entry<'_>) -> Crossarm {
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
