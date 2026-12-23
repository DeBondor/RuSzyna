// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_line.cpp, world/powerline_poleentry.cpp
//! Power lines beside the railway, as decoration: `node ... powerline` and `node ... powerpole`.
//!
//! ```text
//! node <max> <min> <name> powerline
//!   conductor <code> diameter <mm> mass <kg/km> cores <n> section <mm2> modulus <MPa> expansion <1/K> stress <MPa>
//!     temperature <C> [load <factor>]
//!   [colour <r> <g> <b>]
//!   point <x> <y> <z> [pole <name>] [anchor] ...
//! endpowerline
//! node <max> <min> <name> powerpole <x> <y> <z> <yaw> family <spun|zn|lighting|steel> code <code> [depth <m>]
//!   [fitting <clamp|crossarm> <code>] [lamp <arm> <luminaire> <heading> [tilt <deg>] [roll <deg>] [turn <deg>]] ...
//!   [material <texture>] [lean <x> <z>] [lights <state>]
//! endpowerpole
//! ```
//!
//! A scenery gives them as [`Item::Other`]; [`PowerLine::of`] and [`PowerPole::of`] make values of its words. A line has its conductor in
//! full, so [`PowerLine::span`] tells how it hangs without any catalogue. What a pole looks like is in the catalogue of the
//! original, which isn't read here.

mod span;

use rsz_core::glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

pub use span::{Conductor, Tube, span_curve, tube};

use crate::input::shown;
use crate::{Item, Node, Place};

/// Why a line or a pole can't be read. What is written in the entry is left out as a whole then, as in the original.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PowerLineError(String);

/// A point a conductor is fixed at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinePoint {
    /// Where it is, in the world.
    pub position: DVec3,
    /// The name of the pole it is on, as written.
    pub pole: Option<String>,
    /// The conductor is tied there: a tension section ends. The first and the last point always are.
    pub anchor: bool,
}

/// A conductor, or a bundle of them, hung from point to point.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PowerLine {
    /// Its name, and from where it is seen.
    pub node: Node,
    /// The conductor.
    pub conductor: Conductor,
    /// Its colour.
    pub colour: [u8; 3],
    /// Where it is fixed, two points at least.
    pub points: Vec<LinePoint>,
}

/// What a pole is made as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PoleFamily {
    /// A round one of spun concrete.
    #[default]
    Spun,
    /// One of two concrete branches (ZN).
    Zn,
    /// A lamp post of concrete.
    Lighting,
    /// A lamp post of steel.
    Steel,
}

/// What the conductors hang on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fitting {
    /// A bracket with a clamp for a bundle, by its code.
    Clamp(String),
    /// A crossarm with insulators, by its code.
    Crossarm(String),
}

/// A lamp on a pole. Angles are in degrees.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PoleLamp {
    /// The code of its arm.
    pub arm: String,
    /// The code of the luminaire.
    pub luminaire: String,
    /// Where the arm reaches to around the pole, from +z towards +x.
    pub heading: f64,
    /// How far the luminaire is set up on its arm. `None`: as little as it can be.
    pub tilt: Option<f64>,
    /// How far it is rolled about the arm.
    pub roll: f64,
    /// How far it is turned aside.
    pub turn: f64,
}

/// A pole of a power line, or a lamp post.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PowerPole {
    /// Its name, and from where it is seen.
    pub node: Node,
    /// Its foot on the ground, in the world.
    pub position: DVec3,
    /// How it is turned, degrees, as models are.
    pub yaw: f64,
    /// How far it leans round its own x and z axes, degrees.
    pub lean: DVec2,
    /// What it is made as.
    pub family: PoleFamily,
    /// Its code in the catalogue.
    pub code: String,
    /// Metres of it in the ground. `None`: as is usual for its family.
    pub depth: Option<f64>,
    /// What the conductors hang on.
    pub fitting: Option<Fitting>,
    /// Its lamps.
    pub lamps: Vec<PoleLamp>,
    /// Its texture. `None`: plain concrete.
    pub material: Option<String>,
    /// The state of its lights, see [`LampState`](crate::LampState). On in the dark, unless told otherwise.
    pub lights: f64,
}

struct Words<'w> {
    words: &'w [String],
}

type Read<T> = Result<T, PowerLineError>;

fn fault<T>(message: impl Into<String>) -> Read<T> {
    Err(PowerLineError(message.into()))
}

impl<'w> Words<'w> {
    /// The next word as written.
    fn next(&mut self) -> Option<&'w str> {
        let (word, rest) = self.words.split_first()?;
        self.words = rest;
        Some(word)
    }

    /// The next word if it is this one.
    fn take(&mut self, word: &str) -> bool {
        let there = self
            .words
            .first()
            .is_some_and(|next| next.eq_ignore_ascii_case(word));
        if there {
            self.next();
        }
        there
    }

    fn word(&mut self, what: &str) -> Read<String> {
        self.next()
            .map(str::to_owned)
            .ok_or_else(|| PowerLineError(format!("{what} is missing")))
    }

    fn number(&mut self, what: &str) -> Read<f64> {
        let word = self.word(what)?;
        let number = word.parse::<f64>().ok().filter(|number| number.is_finite());
        number.ok_or_else(|| PowerLineError(format!("{what} isn't a number but \"{}\"", shown(&word))))
    }

    fn point(&mut self, what: &str) -> Read<DVec3> {
        Ok(DVec3::new(
            self.number(what)?,
            self.number(what)?,
            self.number(what)?,
        ))
    }
}

/// The parts of an item of that kind.
fn parts<'i>(item: &'i Item, wanted: &str) -> Option<(&'i Node, &'i Place, Words<'i>)> {
    match item {
        Item::Other {
            kind,
            node,
            place,
            words,
        } if &**kind == wanted => Some((node, place, Words { words })),
        _ => None,
    }
}

impl PowerLine {
    /// The line an item is; `None` if it is something else.
    pub fn of(item: &Item) -> Option<Read<Self>> {
        let (node, place, mut words) = parts(item, "powerline")?;
        Some(Self::read(node, place, &mut words))
    }

    fn read(node: &Node, place: &Place, words: &mut Words<'_>) -> Read<Self> {
        let mut line = Self {
            node: node.clone(),
            conductor: Conductor::default(),
            colour: [40; 3],
            points: Vec::new(),
        };
        while let Some(word) = words.next() {
            match word.to_ascii_lowercase().as_str() {
                "conductor" => line.conductor = read_conductor(words)?,
                "colour" => {
                    let mut part = || words.number("a colour of the line");
                    let colour = [part()?, part()?, part()?];
                    line.colour = colour.map(|part| part.round().clamp(0.0, 255.0) as u8);
                }
                "point" => {
                    // moved, but never turned or scaled
                    let position = place.moved(words.point("the place of a point of the line")?);
                    let pole = match words.take("pole") {
                        true => Some(words.word("the pole of a point")?),
                        false => None,
                    };
                    let anchor = words.take("anchor");
                    line.points.push(LinePoint {
                        position,
                        pole,
                        anchor,
                    });
                }
                _ => return fault(format!("\"{}\" isn't known in a power line", shown(word))),
            }
        }
        if line.conductor.code.is_empty() {
            return fault("the conductor of the power line is missing");
        }
        if line.points.len() < 2 {
            return fault("a power line takes two points or more");
        }
        Ok(line)
    }

    /// The horizontal stress of the conductor in each span at a temperature, pascals. In all spans of a tension section it is the
    /// same. 0 where the points are too near each other for anything to hang.
    pub fn stresses(&self, temperature: f64) -> Vec<f64> {
        let lengths: Vec<f64> = self
            .points
            .windows(2)
            .map(|pair| span::level(pair[0].position, pair[1].position))
            .collect();
        let mut stresses = Vec::with_capacity(lengths.len());
        let mut first = 0;
        for index in 0..lengths.len() {
            let last = index + 1 == lengths.len();
            if !last && !self.points[index + 1].anchor {
                continue;
            }
            let section = &lengths[first..=index];
            let ruling = span::ruling(section);
            let stress = ruling.map_or(0.0, |ruling| self.conductor.stress_at(ruling, temperature, 1.0));
            stresses.resize(index + 1, stress);
            first = index + 1;
        }
        stresses
    }

    /// The points the conductor goes through between a point and the next, `count` of them, at the stress
    /// [`PowerLine::stresses`] tells. Empty where nothing hangs.
    pub fn span(&self, index: usize, stress: f64, count: usize) -> Vec<DVec3> {
        match (self.points.get(index), self.points.get(index + 1)) {
            (Some(from), Some(to)) => self.conductor.hang(from.position, to.position, stress, count),
            _ => Vec::new(),
        }
    }
}

fn read_conductor(words: &mut Words<'_>) -> Read<Conductor> {
    let mut conductor = Conductor {
        code: words.word("the code of the conductor")?,
        ..Conductor::default()
    };
    let mut given = 0_u32;
    loop {
        let known = [
            "diameter",
            "mass",
            "cores",
            "section",
            "modulus",
            "expansion",
            "stress",
            "temperature",
            "load",
        ];
        let Some(key) = known.iter().position(|key| words.take(key)) else {
            break;
        };
        let value = words.number(known[key])?;
        given |= 1 << key;
        match key {
            0 => conductor.diameter = value * 1e-3,
            1 => conductor.mass = value * 1e-3,
            // a half of a core is no conductor
            2 if value.fract() == 0.0 && (1.0..=1e6).contains(&value) => conductor.cores = value as u32,
            2 => conductor.cores = 0,
            3 => conductor.section = value * 1e-6,
            4 => conductor.modulus = value * 1e6,
            5 => conductor.expansion = value,
            6 => conductor.stress = value * 1e6,
            7 => conductor.temperature = value,
            _ => conductor.load = value,
        }
    }
    // all but the load have to be there
    if given & 0xff != 0xff || !conductor.is_whole() {
        return fault(
            "the conductor is incomplete: it takes a diameter, a mass, a whole number of cores, a section, a modulus, an \
             expansion and a stress, all above 0, and a temperature",
        );
    }
    Ok(conductor)
}

impl PowerPole {
    /// The pole an item is; `None` if it is something else.
    pub fn of(item: &Item) -> Option<Read<Self>> {
        let (node, place, mut words) = parts(item, "powerpole")?;
        Some(Self::read(node, place, &mut words))
    }

    fn read(node: &Node, place: &Place, words: &mut Words<'_>) -> Read<Self> {
        let mut pole = Self {
            node: node.clone(),
            position: place.moved(words.point("the place of the pole")?),
            yaw: words.number("the turn of the pole")?,
            lean: DVec2::ZERO,
            family: PoleFamily::Spun,
            code: String::new(),
            depth: None,
            fitting: None,
            lamps: Vec::new(),
            material: None,
            lights: 3.0,
        };
        while let Some(word) = words.next() {
            match word.to_ascii_lowercase().as_str() {
                // the file an earlier editor made for it
                "model" => drop(words.word("the model of the pole")?),
                "family" => {
                    let family = words.word("the family of the pole")?;
                    pole.family = match family.to_ascii_lowercase().as_str() {
                        "spun" => PoleFamily::Spun,
                        "zn" => PoleFamily::Zn,
                        "lighting" => PoleFamily::Lighting,
                        "steel" => PoleFamily::Steel,
                        _ => {
                            return fault(format!(
                                "the family of a pole is spun, zn, lighting or steel, not \"{}\"",
                                shown(&family)
                            ));
                        }
                    };
                }
                "code" => pole.code = words.word("the code of the pole")?,
                "depth" => pole.depth = Some(words.number("the depth of the pole")?),
                "fitting" => {
                    let kind = words.word("the kind of the fitting")?;
                    let code = words.word("the code of the fitting")?;
                    pole.fitting = Some(match kind.to_ascii_lowercase().as_str() {
                        "clamp" => Fitting::Clamp(code),
                        "crossarm" => Fitting::Crossarm(code),
                        _ => {
                            let kind = shown(&kind);
                            return fault(format!("the fitting is a clamp or a crossarm, not \"{kind}\""));
                        }
                    });
                }
                "lamp" => pole.lamps.push(read_lamp(words)?),
                "material" => pole.material = Some(words.word("the material of the pole")?),
                "lights" => pole.lights = words.number("the state of the lights")?,
                "lean" => {
                    let mut angle = || words.number("the lean of the pole");
                    pole.lean = DVec2::new(angle()?, angle()?);
                }
                _ => return fault(format!("\"{}\" isn't known in a pole", shown(word))),
            }
        }
        if pole.code.is_empty() {
            return fault("the code of the pole is missing");
        }
        Ok(pole)
    }
}

fn read_lamp(words: &mut Words<'_>) -> Read<PoleLamp> {
    let mut lamp = PoleLamp {
        arm: words.word("the arm of the lamp")?,
        luminaire: words.word("the luminaire of the lamp")?,
        heading: words.number("the heading of the lamp")?,
        ..PoleLamp::default()
    };
    loop {
        if words.take("tilt") {
            lamp.tilt = Some(words.number("the tilt of the lamp")?);
        } else if words.take("roll") {
            lamp.roll = words.number("the roll of the lamp")?;
        } else if words.take("turn") {
            lamp.turn = words.number("the turn of the lamp")?;
        } else {
            return Ok(lamp);
        }
    }
}

#[cfg(test)]
mod tests;
