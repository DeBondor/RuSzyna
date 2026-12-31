// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_catalog.cpp, world/powerline_pole.cpp (besideCatalogues),
// application/editormodepower.cpp (strength_of)
//! The catalogue of the game with those which lie beside the models of a set, and what of them the poles alone don't need.

use std::collections::{HashMap, HashSet};
use std::fmt;

use rsz_scenery::world::Listing;
use rsz_text::{Files, decode, leading_f64};

use super::fit::{FitAxis, LampFit};
use crate::catenary::powerline::{Catalog, Family, Mount, PoleSpec, Remark};

/// The catalogue of the game.
const MAIN: &str = "data/powerline_catalog.txt";
/// The name of one beside the models, and how many folders deep in `models/` it is looked for.
const BESIDE: &str = "powerline_catalog.txt";
const DEPTH: usize = 6;
/// The most catalogues beside the models, and the most folders looked in.
const MOST_FILES: usize = 1000;
const MOST_FOLDERS: usize = 200_000;
/// A millimetre in metres, a kilonewton and a decanewton in newtons.
const MM: f64 = 0.001;
const KN: f64 = 1000.0;
const DAN: f64 = 10.0;
/// Poles nearer than that in length are as long, and forces nearer than that as strong, metres and newtons.
const SAME_LENGTH: f64 = 0.01;
const SAME_FORCE: f64 = 1.0;

/// What a lamp is drawn with in place of a box of its size.
#[derive(Clone, Debug, PartialEq)]
pub struct LampLook {
    /// The model in `models/`, without its extension.
    pub model: String,
    /// The texture it takes; empty for its own.
    pub skin: String,
    /// How a model which wasn't made for a pole is hung on the arm.
    pub fit: Option<LampFit>,
}

/// What a pole bears at its top as its maker gives it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strength {
    /// Along the line, N.
    pub along: f64,
    /// Across it, N.
    pub across: f64,
    /// Where the force is given, metres over the ground.
    pub height: f64,
    /// It is the same every way.
    pub round: bool,
}

/// A spun pole to be picked for a line.
#[derive(Clone, Debug, PartialEq)]
pub struct SpunPole {
    /// Its code.
    pub code: String,
    /// Metres.
    pub length: f64,
    /// The force it bears at its top, N.
    pub force: f64,
    /// Kilograms.
    pub mass: f64,
}

/// A remark with the file it is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRemark {
    /// The file.
    pub file: String,
    /// What is wrong there.
    pub remark: Remark,
}

impl fmt::Display for FileRemark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}, line {}: {}",
            self.file, self.remark.line, self.remark.text
        )
    }
}

/// The catalogues together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerCatalog {
    /// The parts the poles are made of.
    pub catalog: Catalog,
    /// What was wrong in them.
    pub remarks: Vec<FileRemark>,
    looks: HashMap<String, LampLook>,
    /// Without the height, which depends on how deep the pole stands.
    strengths: HashMap<(Family, String), [f64; 2]>,
    spun: Vec<SpunPole>,
}

/// The words of a line. None where a quote is left open; the catalogue itself tells of that.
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

fn number(text: &str) -> Option<f64> {
    let text = text.replace(',', ".");
    let (value, rest) = leading_f64(&text)?;
    (rest.is_empty() && value.is_finite()).then_some(value)
}

/// The catalogues beside the models, in the order of their paths.
fn beside(files: &dyn Files, listing: &dyn Listing) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut waiting = vec![("models".to_owned(), 0)];
    let mut looked = 0;
    while let Some((folder, depth)) = waiting.pop() {
        looked += 1;
        if looked > MOST_FOLDERS {
            break;
        }
        if listing
            .files(&folder)
            .iter()
            .any(|name| name.eq_ignore_ascii_case(BESIDE))
        {
            found.push(format!("{folder}/{BESIDE}"));
        }
        if depth < DEPTH {
            let folders = listing.folders(&folder).into_iter();
            waiting.extend(folders.map(|name| (format!("{folder}/{name}"), depth + 1)));
        }
    }
    // folder by folder, as paths are compared: of a code which is there twice the first one stays
    found.sort_by(|a, b| a.split('/').cmp(b.split('/')));
    let read = found.into_iter().take(MOST_FILES).filter_map(|path| {
        let bytes = files.open(&path).ok()?;
        let text = decode(bytes.as_slice()).into_owned();
        Some((path, text))
    });
    read.collect()
}

impl PowerCatalog {
    /// Reads that of an installation and those beside its models. None: it has none.
    pub fn open(files: &dyn Files, listing: &dyn Listing) -> Option<Self> {
        let main = files.open(MAIN).ok()?;
        Some(Self::parse(&decode(main.as_slice()), &beside(files, listing)))
    }

    /// Reads the text of the main one and those beside the models, each with its name.
    pub fn parse(main: &str, beside: &[(String, String)]) -> Self {
        let mut read = Self::default();
        let (mut sources, mut remarks) = (HashSet::new(), Vec::new());
        // all of them as one text, each line in a line of its own, so that the numbers tell the file
        let mut all = String::new();
        let mut starts = Vec::new();
        let mut count = 0;
        let main = [(MAIN.to_owned(), main)].into_iter();
        let texts = main.chain(beside.iter().map(|(name, text)| (name.clone(), &**text)));
        for (index, (file, text)) in texts.enumerate() {
            starts.push((count, file.clone()));
            for (number, line) in text.lines().enumerate() {
                count += 1;
                let mut remark = |text: String, is_fault: bool| {
                    let remark = Remark {
                        line: number + 1,
                        text,
                        is_fault,
                    };
                    let file = file.clone();
                    remarks.push(FileRemark { file, remark });
                };
                let words = words(line).unwrap_or_default();
                let kind = words.first().map_or("", |word| &**word);
                let code = words.get(1).map_or("", |word| &**word);
                let mut keep = true;
                if index > 0 && !matches!(kind, "source" | "luminaire" | "") {
                    let what = "a catalogue beside the models holds sources and luminaires only";
                    remark(format!("{what}: \"{kind}\" is skipped"), false);
                    keep = false;
                } else if kind == "source" && !sources.insert(code.to_owned()) {
                    remark(format!("source {code} is there twice"), true);
                    keep = false;
                } else if let Err(fault) = read.line(kind, code, &words) {
                    remark(format!("{kind} {code}: {fault}"), true);
                    keep = false;
                }
                if keep {
                    all.push_str(line);
                }
                all.push('\n');
            }
        }
        read.remarks = remarks;
        read.catalog = Catalog::parse(&all);
        for remark in &read.catalog.remarks {
            let place = starts.iter().rev().find(|(start, _)| remark.line > *start);
            let (start, file) = place.map_or((0, MAIN), |(start, file)| (*start, &**file));
            let mut remark = remark.clone();
            remark.line -= start;
            let file = file.to_owned();
            read.remarks.push(FileRemark { file, remark });
        }
        // what the catalogue has refused isn't there
        let catalog = &read.catalog;
        read.looks.retain(|code, _| catalog.lamp(code).is_some());
        read.strengths
            .retain(|(family, code), _| catalog.pole(*family, code).is_some());
        read.spun
            .retain(|pole| catalog.pole(Family::Spun, &pole.code).is_some());
        read
    }

    /// Takes from a line what [`Catalog`] passes over. The rest of it is checked there.
    fn line(&mut self, kind: &str, code: &str, words: &[String]) -> Result<(), String> {
        let value = |key: &str| {
            let pairs = words.iter().skip(2).filter_map(|word| word.split_once('='));
            let found = pairs.rev().find(|(known, _)| *known == key);
            found.map_or("", |(_, value)| value)
        };
        let amount = |key: &str, unit: f64| {
            number(value(key))
                .filter(|value| *value > 0.0)
                .map(|value| value * unit)
        };
        let strength = match kind {
            "luminaire" => {
                let fit = read_fit(&value)?;
                let look = LampLook {
                    model: value("model").replace('\\', "/"),
                    skin: value("skin").replace('\\', "/"),
                    fit,
                };
                if !look.model.is_empty() {
                    self.looks.entry(code.to_owned()).or_insert(look);
                }
                return Ok(());
            }
            "pole_spun" => {
                if let (Some(length), Some(force), Some(mass)) =
                    (amount("length", 1.0), amount("force", KN), amount("mass", 1.0))
                    && self.spun.iter().all(|pole| pole.code != code)
                {
                    let code = code.to_owned();
                    self.spun.push(SpunPole {
                        code,
                        length,
                        force,
                        mass,
                    });
                }
                (Family::Spun, amount("force", KN).map(|force| [force; 2]))
            }
            "pole_zn" => {
                let forces = amount("force_x", DAN).zip(amount("force_y", DAN));
                (Family::Zn, forces.map(|(along, across)| [along, across]))
            }
            "pole_lighting" => (Family::Lighting, amount("force", KN).map(|force| [force; 2])),
            // the moment it bears at its foot, as a force at its top
            "pole_steel" => {
                let moment = amount("moment", KN).zip(amount("height", 1.0));
                (Family::Steel, moment.map(|(moment, height)| [moment / height; 2]))
            }
            _ => return Ok(()),
        };
        if let (family, Some(forces)) = strength {
            self.strengths.entry((family, code.to_owned())).or_insert(forces);
        }
        Ok(())
    }

    /// What a lamp is drawn with. None: a box of its size.
    pub fn look(&self, lamp: &str) -> Option<&LampLook> {
        self.looks.get(lamp)
    }

    /// What a pole bears. None: its maker doesn't say.
    pub fn strength(&self, pole: &PoleSpec) -> Option<Strength> {
        let [along, across] = *self.strengths.get(&(pole.family, pole.code.clone()))?;
        let body = self.catalog.pole(pole.family, &pole.code)?;
        // a steel pole is told by its height over the ground, however deep it stands
        let depth = match body.mount {
            Mount::Buried(depth) => depth,
            Mount::Flange { .. } => 0.0,
            Mount::Usual => pole
                .depth
                .or_else(|| self.catalog.depth(pole.family))
                .unwrap_or(0.0),
        };
        Some(Strength {
            along,
            across,
            height: body.profile.length - depth,
            round: pole.family != Family::Zn,
        })
    }

    /// The spun pole of a length which holds a force at its top, the weakest and then the lightest of those which do.
    pub fn pick_spun(&self, length: f64, force: f64) -> Option<&SpunPole> {
        let mut best: Option<&SpunPole> = None;
        for pole in &self.spun {
            if (pole.length - length).abs() > SAME_LENGTH || pole.force < force {
                continue;
            }
            let better = best.is_none_or(|best| {
                pole.force < best.force - SAME_FORCE
                    || (pole.force - best.force).abs() <= SAME_FORCE && pole.mass < best.mass
            });
            if better {
                best = Some(pole);
            }
        }
        best
    }
}

/// How a model of its own is hung: `fit_axis` makes it one, and the others go with it.
fn read_fit<'v>(value: &impl Fn(&str) -> &'v str) -> Result<Option<LampFit>, String> {
    let [axis, spigot, lit, unlit] = ["fit_axis", "fit_spigot", "fit_lit", "fit_unlit"].map(value);
    if axis.is_empty() {
        return match [spigot, lit, unlit].iter().all(|text| text.is_empty()) {
            true => Ok(None),
            false => Err("fit_spigot, fit_lit and fit_unlit go with fit_axis".to_owned()),
        };
    }
    if value("model").is_empty() {
        return Err("fit_axis goes with the model it fits".to_owned());
    }
    let axis = FitAxis::named(axis).ok_or_else(|| format!("fit_axis is +x, -x, +y or -y, not {axis}"))?;
    let place = if spigot.is_empty() {
        [0.0; 3]
    } else {
        let numbers: Option<Vec<f64>> = spigot.split('/').take(4).map(number).collect();
        let numbers = numbers.and_then(|numbers| <[f64; 3]>::try_from(numbers).ok());
        numbers.ok_or_else(|| format!("fit_spigot is <x>/<y>/<z> in mm, not {spigot}"))?
    };
    Ok(Some(LampFit {
        axis,
        spigot: place.map(|value| value * MM).into(),
        lit: lit.to_owned(),
        unlit: unlit.to_owned(),
    }))
}
