// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! Reads the catalogue. What is wrong in an entry costs that entry, and says so.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use rsz_text::{Files, decode};

use super::catalog::{
    Arm, Beam, Catalogue, Item, Mast, Member, Mount, Part, Pole, Registration, Rules, Scheme,
};
use super::steps::Step;

/// The most words read of a file.
const MOST_WORDS: usize = 2_000_000;
/// The most numbers in a list.
const MOST_VALUES: usize = 10_000;

/// Where the skipping of a wrong entry stops: the ends...
const ENDS: [&str; 15] = [
    "endpart",
    "endregistration",
    "endscheme",
    "endrules",
    "endpole",
    "endmount",
    "endassembly",
    "endlpn",
    "endlpn_mount",
    "enddisconnector_unit",
    "endmast",
    "endbeam",
    "endearthing_line",
    "endearthing_arm",
    "endarrester",
];
/// ...and the starts. `lpn`, `arrester` and `earthing_arm` aren't here: they are words of other entries too.
const STARTS: [&str; 13] = [
    "part",
    "registration",
    "scheme",
    "rules",
    "models",
    "pole",
    "mount",
    "assembly",
    "mast",
    "beam",
    "earthing_line",
    "lpn_mount",
    "disconnector_unit",
];

/// A number, if the whole of a word is one.
pub(in crate::catenary) fn to_number(text: &str) -> Option<f64> {
    let letters = text
        .bytes()
        .any(|byte| byte.is_ascii_alphabetic() && !matches!(byte, b'e' | b'E'));
    if letters || text.starts_with(['e', 'E', '_']) {
        return None;
    }
    text.parse::<f64>().ok().filter(|value| value.is_finite())
}

/// An entry can't be used.
struct Bad;
type Read<T = ()> = Result<T, Bad>;

struct Reader<'a> {
    words: &'a [&'a str],
    at: usize,
    source: &'a str,
    entry: String,
    /// The entry has said what is wrong with it.
    said: bool,
    faults: &'a mut Vec<String>,
}

impl<'a> Reader<'a> {
    fn report(&mut self, reason: &str) {
        self.said = true;
        let of = if self.entry.is_empty() {
            String::new()
        } else {
            format!(", {}", self.entry)
        };
        self.faults.push(format!("{}{of}: {reason}", self.source));
    }

    fn peek(&self) -> Option<&'a str> {
        self.words.get(self.at).copied()
    }

    fn word(&mut self) -> Read<&'a str> {
        let word = self.peek().ok_or(Bad)?;
        self.at += 1;
        Ok(word)
    }

    fn text(&mut self) -> Read<String> {
        self.word().map(str::to_owned)
    }

    fn path(&mut self) -> Read<String> {
        self.word().map(|word| word.replace('\\', "/"))
    }

    fn number(&mut self) -> Read<f64> {
        let value = self.peek().and_then(to_number).ok_or(Bad)?;
        self.at += 1;
        Ok(value)
    }

    fn numbers<const N: usize>(&mut self) -> Read<[f64; N]> {
        let mut values = [0.0; N];
        for value in &mut values {
            *value = self.number()?;
        }
        Ok(values)
    }

    fn list(&mut self) -> Read<Vec<f64>> {
        let mut values = Vec::new();
        while let Some(value) = self.peek().and_then(to_number) {
            self.at += 1;
            if values.len() < MOST_VALUES {
                values.push(value);
            }
        }
        if values.is_empty() { Err(Bad) } else { Ok(values) }
    }

    fn skip(&mut self) {
        while let Some(word) = self.peek() {
            if ENDS.contains(&word) {
                self.at += 1;
                return;
            }
            if STARTS.contains(&word) {
                return;
            }
            self.at += 1;
        }
    }

    /// What is between here and `end`, without reading it.
    fn pass(&mut self, end: &str) {
        let rest = &self.words[self.at..];
        self.at += rest
            .iter()
            .position(|word| *word == end)
            .map_or(rest.len(), |at| at + 1);
    }

    /// The keys of an entry up to `end`. An unknown one spoils it.
    fn block<T>(
        &mut self,
        end: &str,
        item: &mut T,
        key: impl Fn(&mut Self, &str, &mut T) -> Read<bool>,
    ) -> bool {
        loop {
            let good = match self.word() {
                Ok(word) if word == end => return true,
                Ok(word) => match key(self, word, item) {
                    Ok(true) => Ok(()),
                    Ok(false) => {
                        self.report(&format!("unknown keyword \"{word}\""));
                        self.at -= 1;
                        Err(Bad)
                    }
                    Err(bad) => Err(bad),
                },
                Err(_) => {
                    self.report(&format!("missing \"{end}\""));
                    Err(Bad)
                }
            };
            if good.is_err() {
                if !self.said {
                    self.report("bad or missing value");
                }
                self.skip();
                return false;
            }
        }
    }

    /// The first one of a name stays.
    fn store<K: Ord, V>(&mut self, into: &mut BTreeMap<K, V>, name: K, item: V) {
        match into.entry(name) {
            Entry::Vacant(place) => {
                place.insert(item);
            }
            Entry::Occupied(_) => self.report("defined more than once, the first definition stays"),
        }
    }
}

impl Catalogue {
    /// The one of an installation: both of its files in `folder` (as `data/`), and what was wrong in them.
    pub fn read(files: &dyn Files, folder: &str) -> (Self, Vec<String>) {
        let mut catalogue = Self::default();
        let mut faults = Vec::new();
        for name in ["traction_cantilevers.txt", "traction_supports.txt"] {
            if let Ok(file) = files.open(&format!("{folder}{name}")) {
                catalogue.add(&decode(file.as_slice()), name, &mut faults);
            }
        }
        catalogue.check(&mut faults);
        (catalogue, faults)
    }

    /// Adds the entries of a file.
    pub(in crate::catenary) fn add(&mut self, text: &str, source: &str, faults: &mut Vec<String>) {
        let lines = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default());
        let words: Vec<&str> = lines.flat_map(str::split_whitespace).take(MOST_WORDS).collect();
        let mut reader = Reader {
            words: &words,
            at: 0,
            source,
            entry: String::new(),
            said: false,
            faults,
        };
        while let Ok(kind) = reader.word() {
            reader.entry.clear();
            reader.said = false;
            self.entry(&mut reader, kind);
        }
    }

    fn entry(&mut self, reader: &mut Reader<'_>, kind: &str) {
        match kind {
            "rules" => {
                reader.entry = kind.to_owned();
                let mut rules = self.rules.clone();
                if reader.block("endrules", &mut rules, rules_key) {
                    self.rules = rules;
                }
                return;
            }
            "earthing_line" | "lpn" | "lpn_mount" | "disconnector_unit" => {
                // lines beside the contact wire, which the brackets don't need
                return reader.pass(&format!("end{kind}"));
            }
            "part" | "registration" | "scheme" | "earthing_arm" | "arrester" | "pole" | "mount" | "mast"
            | "beam" | "assembly" | "models" => {}
            _ => return reader.report(&format!("unexpected token \"{kind}\"")),
        }
        let Ok(name) = reader.text() else {
            return reader.report(&format!("\"{kind}\" without a name"));
        };
        reader.entry = format!("{kind} \"{name}\"");
        match kind {
            "models" => {
                self.models = name.replace('\\', "/");
                if !self.models.ends_with('/') {
                    self.models.push('/');
                }
            }
            "part" => {
                let mut part = Part {
                    name: name.clone(),
                    ..Part::default()
                };
                if reader.block("endpart", &mut part, part_key) {
                    reader.store(&mut self.parts, name, part);
                }
            }
            "registration" => {
                let mut set = Registration::default();
                if reader.block("endregistration", &mut set, registration_key) {
                    reader.store(&mut self.registrations, name, set);
                }
            }
            "scheme" => self.scheme(reader, &name),
            "earthing_arm" | "arrester" => {
                let mut arm = Arm::default();
                if !reader.block(&format!("end{kind}"), &mut arm, arm_key) {
                    return;
                }
                if arm.mounts.is_empty() && arm.profiles.is_empty() {
                    return reader.report("needs at least one \"mount\" or \"profile\"");
                }
                arm.mounts.sort_by(|a, b| a.1.total_cmp(&b.1));
                let into = if kind == "arrester" {
                    &mut self.arresters
                } else {
                    &mut self.earthing_arms
                };
                reader.store(into, name, arm);
            }
            "pole" => {
                let mut pole = Pole {
                    name: name.clone(),
                    ..Pole::default()
                };
                if !reader.block("endpole", &mut pole, pole_key) {
                    return;
                }
                if pole.length <= 0.0 || pole.depth_top <= 0.0 || pole.depth_base <= 0.0 {
                    return reader.report("needs \"length\" and both \"depth\" values above zero");
                }
                reader.store(&mut self.poles, name, pole);
            }
            "mount" => {
                let mut mount = Mount {
                    name: name.clone(),
                    ..Mount::default()
                };
                if reader.block("endmount", &mut mount, mount_key) {
                    reader.store(&mut self.mounts, name, mount);
                }
            }
            "mast" => self.mast(reader, name),
            "beam" => {
                let mut beam = Beam::default();
                if !reader.block("endbeam", &mut beam, beam_key) {
                    return;
                }
                if beam.model.is_empty() || beam.span <= 0.0 {
                    return reader.report("needs \"model\" and \"span\"");
                }
                reader.store(&mut self.beams, name, beam);
            }
            _ => self.assembly(reader, name),
        }
    }

    fn scheme(&mut self, reader: &mut Reader<'_>, name: &str) {
        reader.entry = format!("scheme \"{name} {}\"", reader.peek().unwrap_or_default());
        let (Some(card), Ok(execution)) = (to_number(name), reader.number()) else {
            reader.report("bad or missing value");
            return reader.skip();
        };
        let (card, execution) = (card as i32, execution as i32);
        let mut scheme = Scheme {
            card,
            execution,
            ..Scheme::default()
        };
        if reader.block("endscheme", &mut scheme, scheme_key) {
            reader.store(&mut self.schemes, (card, execution), scheme);
        }
    }

    fn mast(&mut self, reader: &mut Reader<'_>, name: String) {
        let mut mast = Mast::default();
        if !reader.block("endmast", &mut mast, mast_key) {
            return;
        }
        if mast.model.is_empty() || mast.mounts[0] <= 0.0 {
            return reader.report("needs \"model\" and \"mount\"");
        }
        if self.masts.contains_key(&name) {
            return reader.report("defined more than once, the first definition stays");
        }
        if mast.semi > 0.0 && !self.beams.contains_key(&name) {
            // its beam is in its own model
            let beam = Beam {
                span: mast.semi,
                drop: mast.drop.clone(),
                single: true,
                semi: true,
                ..Beam::default()
            };
            self.beams.insert(name.clone(), beam);
        }
        if !mast.brackets[0].is_empty() && !mast.brackets[1].is_empty() {
            let pole = pole_of_mast(&name, &mast);
            if let Entry::Vacant(place) = self.poles.entry(name.clone()) {
                place.insert(pole);
            } else {
                reader.report("has the name of a pole, it can't carry cantilevers");
            }
        }
        self.masts.insert(name, mast);
    }

    fn assembly(&mut self, reader: &mut Reader<'_>, name: String) {
        let mut steps: Vec<Step> = Vec::new();
        let mut open = Vec::new();
        loop {
            let fault = match reader.word() {
                Ok("endassembly") if open.is_empty() => {
                    return reader.store(&mut self.assemblies, name, steps);
                }
                Ok("endassembly") => return reader.report("\"repeat\" without \"endrepeat\""),
                Err(_) => "missing \"endassembly\"".to_owned(),
                Ok(op) => match Step::read(op, &reader.words[reader.at..]) {
                    Err(fault) => fault,
                    Ok((step, taken)) => {
                        reader.at += taken;
                        let next = steps.len();
                        steps.push(step);
                        match op {
                            "repeat" => open.push(next),
                            "endrepeat" => {
                                let Some(start) = open.pop() else {
                                    reader.report("\"endrepeat\" without \"repeat\"");
                                    return reader.skip();
                                };
                                steps[start].end = next + 1;
                            }
                            _ => {}
                        }
                        continue;
                    }
                },
            };
            reader.report(&fault);
            return reader.skip();
        }
    }

    /// Whether what the cards name is there.
    pub(in crate::catenary) fn check(&self, faults: &mut Vec<String>) {
        for scheme in self.schemes.values() {
            let entry = format!("scheme \"{} {}\"", scheme.card, scheme.execution);
            if !scheme.registration.is_empty() && !self.registrations.contains_key(&scheme.registration) {
                faults.push(format!(
                    "{entry}: unknown registration \"{}\"",
                    scheme.registration
                ));
            }
            if !self.assemblies.contains_key(&scheme.assembly) {
                faults.push(format!("{entry}: unknown assembly \"{}\"", scheme.assembly));
            }
            for (role, part) in scheme
                .roles
                .iter()
                .filter(|(_, part)| !self.parts.contains_key(*part))
            {
                faults.push(format!("{entry}: role \"{role}\" uses unknown part \"{part}\""));
            }
        }
        for part in self.parts.values() {
            for member in part
                .members
                .iter()
                .filter(|member| !self.parts.contains_key(&member.part))
            {
                faults.push(format!(
                    "part \"{}\": member uses unknown part \"{}\"",
                    part.name, member.part
                ));
            }
        }
    }
}

/// The leg of a portal with mounts carries brackets too: without a model, as the portal puts it.
fn pole_of_mast(name: &str, mast: &Mast) -> Pole {
    let [strut, stay, steady] = mast.brackets.clone();
    let [console, steady_console] = mast.consoles.clone();
    let depth = if mast.offset > 0.0 {
        2.0 * mast.offset
    } else {
        mast.length
    };
    let [low, high] = mast.mounts;
    Pole {
        name: name.to_owned(),
        gantry: true,
        top: mast.height,
        length: mast.height,
        depth_top: depth,
        depth_base: depth,
        mast: [low, if high > 0.0 { high } else { low }],
        below_beam: mast.below_beam,
        mount_max: low - mast.below_beam,
        strut,
        stay,
        steady,
        console,
        steady_console,
        ..Pole::default()
    }
}

fn part_key(reader: &mut Reader<'_>, key: &str, part: &mut Part) -> Read<bool> {
    match key {
        "kind" => part.kind = reader.text()?,
        "length" => part.length = reader.number()?,
        "clearance" => part.clearance = reader.number()?,
        "pin" => part.pin = reader.number()?,
        "radius" => part.radius = reader.number()?,
        "model" => part.model = reader.text()?,
        "girth" => part.girth = reader.number()?,
        "solid" => part.solid = reader.number()?,
        "steel" => part.steel = true,
        "skin" => part.skin = reader.text()?,
        "skin_default" => part.skin_default = reader.text()?,
        "eye" => part.eye = reader.number()?,
        "hook" => part.hook = reader.numbers()?,
        "end" => part.end = reader.numbers()?,
        "point" => {
            let name = reader.text()?;
            part.points.insert(name, reader.numbers()?);
        }
        "pointx" => {
            let name = reader.text()?;
            part.points_x.insert(name, reader.number()?);
        }
        "member" => {
            let name = reader.text()?;
            let [x, y, z, yaw] = reader.numbers()?;
            part.members.push(Member {
                part: name,
                position: [x, y, z],
                yaw,
            });
        }
        "holes" => part.holes.extend(reader.list()?),
        _ => return Ok(false),
    }
    Ok(true)
}

fn registration_key(reader: &mut Reader<'_>, key: &str, set: &mut Registration) -> Read<bool> {
    match key {
        "tube" => set.tube = reader.number()?,
        "clamp" => set.clamp = reader.number()?,
        "item" => {
            let (part, position, rotation) = (reader.text()?, reader.numbers()?, reader.numbers()?);
            set.items.push(Item {
                part,
                position,
                rotation,
            });
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn scheme_key(reader: &mut Reader<'_>, key: &str, scheme: &mut Scheme) -> Read<bool> {
    match key {
        "reach" => scheme.reach = reader.numbers()?,
        "height" => scheme.height = reader.number()?,
        "registration" => scheme.registration = reader.text()?,
        "assembly" => scheme.assembly = reader.text()?,
        "tube_steps" => {
            scheme.tube_steps.extend(reader.list()?);
            scheme.tube_steps.sort_by(f64::total_cmp);
        }
        "tube_prefer" => scheme.tube_prefer = reader.number()?,
        "mount" => match reader.word()? {
            "stay" => scheme.mount_stay = reader.number()?,
            "strut" => scheme.mount_strut = reader.number()?,
            "steady" => {
                scheme.mount_steady = reader.number()?;
                scheme.steady_mounted = true;
            }
            "upper" => {
                scheme.mount_upper = reader.number()?;
                scheme.upper_mounted = true;
            }
            which => {
                reader.report(&format!("unknown mount \"{which}\""));
                return Err(Bad);
            }
        },
        "role" => {
            let role = reader.text()?;
            scheme.roles.insert(role, reader.text()?);
        }
        "pulloff" => {
            scheme.pulloff = true;
            scheme.steady_mounted = true;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn arm_key(reader: &mut Reader<'_>, key: &str, arm: &mut Arm) -> Read<bool> {
    match key {
        "back" => arm.back = reader.text()?,
        "body" => arm.body = reader.text()?,
        "long" => arm.longer = reader.text()?,
        "wire" => arm.wire = reader.numbers()?,
        "plate" => arm.plate = reader.number()?,
        "turn" => arm.turn = reader.number()?,
        "back_turn" => arm.back_turn = reader.number()?,
        "wire_end" => arm.wire_end = Some(reader.numbers()?),
        "earth" => {
            arm.earth_end = reader.numbers()?;
            arm.earth = Some(arm.earth_end);
        }
        "earth_end" => arm.earth_end = reader.numbers()?,
        "skin" => arm.skin = reader.text()?,
        "skin_default" => arm.skin_default = reader.text()?,
        "mount" => arm.mounts.push((reader.text()?, reader.number()?)),
        "profile" => arm.profiles.push((reader.text()?, reader.number()?)),
        _ => return Ok(false),
    }
    Ok(true)
}

fn pole_key(reader: &mut Reader<'_>, key: &str, pole: &mut Pole) -> Read<bool> {
    match key {
        "model" => pole.model = reader.path()?,
        "foundation" => pole.foundation = reader.path()?,
        "skin" => pole.skin = reader.path()?,
        "foundation_skin" => pole.foundation_skin = reader.path()?,
        "top" => pole.top = reader.number()?,
        "length" => pole.length = reader.number()?,
        "depth" => [pole.depth_top, pole.depth_base] = reader.numbers()?,
        "width" => pole.width = reader.number()?,
        "mount_max" => pole.mount_max = reader.number()?,
        "mount_min" => pole.mount_min = Some(reader.number()?),
        "turn" => pole.turn = reader.number()?,
        "drop" => pole.drop = reader.text()?,
        "strut" => pole.strut = reader.text()?,
        "stay" => pole.stay = reader.text()?,
        "steady" => pole.steady = reader.text()?,
        "console" => pole.console = reader.text()?,
        "steady_console" => pole.steady_console = reader.text()?,
        "earthing" => pole.earthing[0] = reader.text()?,
        "earthing_back" => pole.earthing[1] = reader.text()?,
        "earthing_arm" => pole.earthing_arm = reader.text()?,
        "arrester" => pole.arrester = reader.text()?,
        "feeder" => pole.feeder = true,
        "arrester_earth" => pole.arrester_earth = true,
        "guy" => {
            let point = reader.numbers()?;
            if pole.guys.len() < 4 {
                pole.guys.push(point);
            } else {
                reader.report("takes up to 4 \"guy\" points, the rest are skipped");
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn mount_key(reader: &mut Reader<'_>, key: &str, mount: &mut Mount) -> Read<bool> {
    match key {
        "back" => mount.back = reader.text()?,
        "console" => mount.console = Some((reader.numbers()?, reader.number()?)),
        "hinge" => (mount.hinge, mount.hinge_eye) = (reader.text()?, reader.numbers()?),
        "rod" => mount.rod = reader.text()?,
        "twin" => mount.twin = reader.text()?,
        "axis" | "eye" => mount.point = reader.numbers()?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn mast_key(reader: &mut Reader<'_>, key: &str, mast: &mut Mast) -> Read<bool> {
    match key {
        "model" => mast.model = reader.path()?,
        "width" => mast.width = reader.number()?,
        "length" => mast.length = reader.number()?,
        "height" => mast.height = reader.number()?,
        "mount" => mast.mounts = reader.numbers()?,
        "offset" => mast.offset = reader.number()?,
        "through" => mast.through = true,
        "end" => mast.through = false,
        "strut" => mast.brackets[0] = reader.text()?,
        "stay" => mast.brackets[1] = reader.text()?,
        "steady" => mast.brackets[2] = reader.text()?,
        "console" => mast.consoles[0] = reader.text()?,
        "steady_console" => mast.consoles[1] = reader.text()?,
        "below_beam" => mast.below_beam = reader.number()?,
        "semi" => mast.semi = reader.number()?,
        "semigantry" => {}
        "beams" => drop(reader.word()?),
        "sides" => mast.both = reader.number()? > 1.5,
        "turn" => mast.turn = reader.number()?,
        "drop" => mast.drop = reader.text()?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn beam_key(reader: &mut Reader<'_>, key: &str, beam: &mut Beam) -> Read<bool> {
    match key {
        "model" => beam.model = reader.path()?,
        "span" => beam.span = reader.number()?,
        "drop" => beam.drop = reader.text()?,
        "single" => beam.single = true,
        "turn" => beam.turn = reader.number()?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn rules_key(reader: &mut Reader<'_>, key: &str, rules: &mut Rules) -> Read<bool> {
    match key {
        "stay_gap" => rules.stay_gap = reader.numbers()?,
        "clamp_margin" => rules.clamp_margin = reader.number()?,
        "cord_clamp_inset" => rules.cord_clamp_inset = reader.number()?,
        "umbrella_spread" => rules.umbrella_spread = reader.number()?,
        "pulloff_drop" => {
            let pairs = reader.number()?.clamp(0.0, MOST_VALUES as f64) as usize;
            rules.pulloff_drop = (0..pairs).map(|_| reader.numbers()).collect::<Read<_>>()?;
            rules
                .pulloff_drop
                .sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        }
        _ => return Ok(false),
    }
    Ok(true)
}
