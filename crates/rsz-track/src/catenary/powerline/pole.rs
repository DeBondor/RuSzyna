// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_model.cpp, world/powerline_poleentry.cpp
//! The poles of power lines: what holds the conductors, and the lamps on their arms, each with its light.
//!
//! In the axes of a pole `y` goes up from the ground and the line runs along `x`, so a crossarm stands along `z`.

use std::fmt;

use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::math;
use rsz_text::leading_f64;

use super::catalog::{Arm, Catalog, Family, Lamp, Mount, Profile, Section};
use super::lattice;
use crate::catenary::look::Detail;
use crate::catenary::solid::{Builder, Material, Shape};
use crate::words::{Words, shown};

/// How much of the part in the ground is made: the ground may be lower than the foot.
const BURIED: f64 = 0.5;
/// The plate of a pole on a flange reaches so far past its bolts, and is so thick, metres.
const PLATE: [f64; 2] = [0.05, 0.02];
/// The foundation stands so much over the ground.
const PROUD: f64 = 0.02;
/// An arm of a pole of a line is so far under its top.
const ARM_UNDER: f64 = 0.6;
/// The part of its side a branch of a ZN pole takes.
const BRANCH: f64 = 0.3;
/// The steepest a lamp is with its arm, and the most it can be rolled or turned on it, degrees.
const STEEPEST: f64 = 45.0;
const SLACK: f64 = 10.0;
/// The beam of a lamp whose sheet gives none, degrees.
const USUAL_BEAM: f64 = 120.0;
/// How many lamps a pole may have.
const MOST_LAMPS: usize = 32;

/// What holds the conductors.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Fitting {
    /// Nothing.
    #[default]
    None,
    /// A bracket for a bundle, by its code.
    Clamp(String),
    /// A crossarm with insulators, by its code.
    Crossarm(String),
}

/// A lamp on its arm.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LampSpec {
    /// The code of the arm.
    pub arm: String,
    /// The code of the lamp.
    pub lamp: String,
    /// Where the arm reaches to, degrees from `+z` towards `+x`.
    pub heading: f64,
    /// How steep the lamp is set on the arm, degrees. None: as flat as it can be.
    pub tilt: Option<f64>,
    /// Rolled about the arm, degrees.
    pub roll: f64,
    /// Turned aside, degrees.
    pub turn: f64,
}

/// `powerpole`: a pole.
#[derive(Clone, Debug, PartialEq)]
pub struct PoleSpec {
    /// Its foot on the ground.
    pub at: DVec3,
    /// Its turn, degrees.
    pub yaw: f64,
    /// It leans about its `x` and `z`, degrees.
    pub lean: DVec2,
    /// What it is.
    pub family: Family,
    /// Its code.
    pub code: String,
    /// Metres in the ground. None: as others of its family.
    pub depth: Option<f64>,
    /// What holds the conductors.
    pub fitting: Fitting,
    /// The lamps.
    pub lamps: Vec<LampSpec>,
    /// The texture of its concrete; empty for none.
    pub material: String,
    /// How the lamps are lit, as the lights of a model: 3 at dusk.
    pub lights: f64,
}

impl Default for PoleSpec {
    fn default() -> Self {
        Self {
            at: DVec3::ZERO,
            yaw: 0.0,
            lean: DVec2::ZERO,
            family: Family::Spun,
            code: String::new(),
            depth: None,
            fitting: Fitting::None,
            lamps: Vec::new(),
            material: String::new(),
            lights: 3.0,
        }
    }
}

/// The cone of a light, degrees across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// Where it ends.
    pub falloff: f64,
    /// Where it is of the full power.
    pub hotspot: f64,
}

/// The light of a lamp, in the axes of the pole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Where it is.
    pub at: DVec3,
    /// Where it shines, a unit vector.
    pub direction: DVec3,
    /// Its colour, 0 to 255.
    pub colour: [f64; 3],
    /// Its cone.
    pub cone: Cone,
    /// Its power, percent of the light the catalogue takes as 100.
    pub power: f64,
}

/// A pole made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    /// Its shapes.
    pub shapes: Vec<Shape>,
    /// Metres in the ground.
    pub depth: f64,
    /// Its top over the ground, metres.
    pub height: f64,
    /// Where the conductors are fixed.
    pub fixings: Vec<DVec3>,
    /// Where the arms stand on it.
    pub feet: Vec<DVec3>,
    /// The lights of the lamps.
    pub lights: Vec<Light>,
}

/// Why a pole can't be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoleError(pub String);

impl fmt::Display for PoleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PoleError {}

fn error<T>(text: String) -> Result<T, PoleError> {
    Err(PoleError(text))
}

/// The number a whole word is.
pub(super) fn number(word: Option<&str>) -> Option<f64> {
    let (value, rest) = leading_f64(word?)?;
    (rest.is_empty() && value.is_finite()).then_some(value)
}

impl PoleSpec {
    /// Reads what an entry has between `powerpole` and `endpowerpole`, in the world moved by `offset`.
    pub(crate) fn read(words: &mut Words<'_>, offset: DVec3) -> Result<Self, String> {
        let place = [(); 4].map(|()| number(words.next_kept()));
        let [Some(x), Some(y), Some(z), Some(yaw)] = place else {
            return Err("the place and the yaw aren't four numbers".to_owned());
        };
        let mut pole = Self {
            at: DVec3::new(x, y, z) + offset,
            yaw,
            ..Self::default()
        };
        let mut next = words.next_kept();
        while let Some(word) = next {
            let mut text = |what: &str| {
                let word = words.next_kept().map(str::to_owned);
                word.ok_or_else(|| format!("{what} is missing"))
            };
            let value = |text: String, what: &str| {
                number(Some(&text)).ok_or_else(|| format!("{what} isn't a number"))
            };
            match word.to_ascii_lowercase().as_str() {
                "model" => {
                    text("the model")?;
                }
                "family" => {
                    let name = text("the family")?.to_ascii_lowercase();
                    pole.family = Family::named(&name).ok_or_else(|| {
                        let name = shown(&name);
                        format!("the family is spun, zn, lighting, steel or lattice, not \"{name}\"")
                    })?;
                }
                "code" => pole.code = text("the code")?,
                "depth" => pole.depth = Some(value(text("depth")?, "depth")?),
                "fitting" => {
                    let kind = text("the kind of the fitting")?.to_ascii_lowercase();
                    let code = text("the code of the fitting")?;
                    pole.fitting = match kind.as_str() {
                        "clamp" => Fitting::Clamp(code),
                        "crossarm" => Fitting::Crossarm(code),
                        _ => {
                            let kind = shown(&kind);
                            return Err(format!("the fitting is clamp or crossarm, not \"{kind}\""));
                        }
                    };
                }
                "lamp" => {
                    let mut lamp = LampSpec {
                        arm: text("the arm of the lamp")?,
                        lamp: text("the luminaire of the lamp")?,
                        heading: value(text("the heading of the lamp")?, "the heading of the lamp")?,
                        ..LampSpec::default()
                    };
                    next = loop {
                        let word = words.next_kept();
                        let key = word.map(str::to_ascii_lowercase).unwrap_or_default();
                        let to = match key.as_str() {
                            "tilt" => lamp.tilt.insert(0.0),
                            "roll" => &mut lamp.roll,
                            "turn" => &mut lamp.turn,
                            _ => break word,
                        };
                        *to = number(words.next_kept()).ok_or_else(|| {
                            format!("the {key} of the lamp {} isn't a number", shown(&lamp.lamp))
                        })?;
                    };
                    if pole.lamps.len() < MOST_LAMPS {
                        pole.lamps.push(lamp);
                    }
                    continue;
                }
                "material" => pole.material = text("the material")?.replace('\\', "/"),
                "lights" => pole.lights = value(text("lights")?, "lights")?,
                "lean" => {
                    pole.lean = DVec2::new(value(text("lean")?, "lean")?, value(text("lean")?, "lean")?);
                }
                other => return Err(format!("\"{}\" isn't known", shown(other))),
            }
            next = words.next_kept();
        }
        if pole.code.is_empty() {
            return Err("the code is missing".to_owned());
        }
        Ok(pole)
    }

    /// How it is turned where it stands: about the upright, and then as it leans.
    pub fn turn(&self) -> DQuat {
        DQuat::from_rotation_y(self.yaw.to_radians())
            * DQuat::from_rotation_x(self.lean.x.to_radians())
            * DQuat::from_rotation_z(self.lean.y.to_radians())
    }

    /// The fixing of it nearest to a place in the world.
    pub fn nearest_fixing(&self, built: &Built, to: DVec3) -> Option<DVec3> {
        let turn = self.turn();
        let places = built.fixings.iter().map(|fixing| self.at + turn * *fixing);
        places.min_by(|a, b| a.distance_squared(to).total_cmp(&b.distance_squared(to)))
    }

    /// Makes it, against its foot and not turned.
    pub fn build(&self, catalog: &Catalog, detail: Detail) -> Result<Built, PoleError> {
        let code = &self.code;
        if self.family == Family::Lattice {
            return self.build_tower(catalog, detail);
        }
        let Some(body) = catalog.pole(self.family, code) else {
            return error(format!("the pole {code} isn't in the catalogue"));
        };
        // to the centimetre and to the degree, as the original makes its models
        let depth = self.depth.map(|depth| (depth * 100.0).round() / 100.0);
        let depth = match body.mount {
            Mount::Flange { .. } if depth.is_some_and(|depth| depth.abs() >= 0.005) => {
                return error(format!(
                    "the pole {code} stands on a flange: it isn't set in the ground"
                ));
            }
            Mount::Flange { .. } => 0.0,
            mount => {
                let usual = match mount {
                    Mount::Buried(depth) => Some(depth),
                    _ => catalog.depth(self.family),
                };
                let depth = depth
                    .or(usual)
                    .filter(|depth| *depth > 0.0 && *depth < body.profile.length);
                let Some(depth) = depth else {
                    return error(format!("how deep the pole {code} is set isn't known"));
                };
                depth
            }
        };
        let mut maker = Maker {
            builder: Builder::new(DVec3::ZERO),
            profile: &body.profile,
            detail,
            built: Built {
                depth,
                height: body.profile.length - depth,
                ..Built::default()
            },
        };
        maker.shaft(self.family);
        if let Mount::Flange { plinth, bolts } = body.mount {
            maker.block(Material::Concrete, plinth, [-BURIED, PROUD]);
            maker.block(
                Material::Galvanised,
                bolts + 2.0 * PLATE[0],
                [PROUD, PROUD + PLATE[1]],
            );
        }
        maker.fitting(catalog, &self.fitting)?;
        maker.lamps(catalog, self)?;
        maker.check(catalog, self)?;
        let mut built = maker.built;
        built.shapes = maker.builder.finish();
        Ok(built)
    }
}

impl PoleSpec {
    fn build_tower(&self, catalog: &Catalog, detail: Detail) -> Result<Built, PoleError> {
        let code = &self.code;
        let Some(tower) = catalog.tower(code) else {
            return error(format!("the pole {code} isn't in the catalogue"));
        };
        let set = self.depth.is_some_and(|depth| depth.abs() >= 0.005);
        if self.fitting != Fitting::None || !self.lamps.is_empty() || set {
            return error(format!(
                "the lattice tower {code} takes no fitting, no lamp and no depth: it has its own arms and foundations"
            ));
        }
        Ok(lattice::build(tower, detail))
    }
}

/// Of a vector: turned about a unit axis by degrees, the right-hand way.
fn turned(vector: DVec3, axis: DVec3, degrees: f64) -> DVec3 {
    DQuat::from_axis_angle(axis, degrees.to_radians()) * vector
}

/// The way out of the pole by a heading.
fn way_of(heading: f64) -> DVec3 {
    let angle = heading.to_radians();
    DVec3::new(math::sin(angle), 0.0, math::cos(angle))
}

/// The axis of an arm from its foot: up the head, round the bend, and out at its tilt.
fn arm_axis(arm: &Arm, foot: DVec3, out: DVec3) -> Vec<DVec3> {
    const PIECES: u32 = 4;
    let mut points = vec![foot, foot + DVec3::Y * arm.vertical];
    let tilt = arm.tilt.to_radians();
    let quarter = std::f64::consts::FRAC_PI_2;
    let turn = quarter - tilt;
    let piece = arm.bend * turn / f64::from(PIECES);
    let mut last = points[1];
    for index in 1..=PIECES {
        // the way of a piece is that halfway through its turn
        let angle = quarter - turn * (f64::from(index) - 0.5) / f64::from(PIECES);
        last += (out * math::cos(angle) + DVec3::Y * math::sin(angle)) * piece;
        points.push(last);
    }
    let rest = arm.reach - (last - foot).dot(out);
    if rest > 0.0 {
        let way = out * math::cos(tilt) + DVec3::Y * math::sin(tilt);
        points.push(last + way * (rest / math::cos(tilt)));
    }
    points
}

/// How a lamp sits on the end of its arm.
struct Seat {
    end: DVec3,
    along: DVec3,
    side: DVec3,
    up: DVec3,
}

struct Maker<'a> {
    builder: Builder,
    profile: &'a Profile,
    detail: Detail,
    built: Built,
}

impl Maker<'_> {
    /// A square block about the axis of the pole.
    fn block(&mut self, material: Material, side: f64, heights: [f64; 2]) {
        let half = [DVec3::X * (0.5 * side), DVec3::Z * (0.5 * side)];
        self.builder
            .post(material, heights.map(|height| DVec3::Y * height), [half; 2]);
    }

    fn shaft(&mut self, family: Family) {
        let depth = self.built.depth;
        let lowest = depth - depth.min(BURIED);
        let mut breaks = vec![lowest];
        breaks.extend(
            self.profile
                .breaks()
                .into_iter()
                .filter(|height| *height > lowest),
        );
        if self.detail == Detail::Far {
            breaks = vec![lowest, self.profile.length];
        }
        let sides = self.detail.sides(16, 8, 5);
        let count = breaks.len();
        for index in 0..count - 1 {
            let (from, to) = (breaks[index], breaks[index + 1]);
            if to - from < 1e-4 {
                continue;
            }
            // just inside, as a step or an opening begins right at the end
            let cuts = [from + 1e-6, to - 1e-6].map(|height| self.profile.at(height));
            let ends = [from, to].map(|height| DVec3::Y * (height - depth));
            if family != Family::Zn {
                let material = if family == Family::Steel {
                    Material::Galvanised
                } else {
                    Material::Concrete
                };
                let radii = cuts.map(|cut| 0.5 * cut.across);
                let shut = [false, index + 2 == count];
                self.builder.frustum(material, ends, radii, sides, shut);
                continue;
            }
            let part = |cut: Section, share: f64| {
                [
                    DVec3::X * (0.5 * cut.along * share),
                    DVec3::Z * (0.5 * cut.across),
                ]
            };
            if self.profile.at(0.5 * (from + to)).open && self.detail != Detail::Far {
                for sign in [-1.0, 1.0] {
                    let mut foot = ends;
                    for (foot, cut) in foot.iter_mut().zip(cuts) {
                        *foot += DVec3::X * (sign * 0.5 * cut.along * (1.0 - BRANCH));
                    }
                    self.builder
                        .post(Material::Concrete, foot, cuts.map(|cut| part(cut, BRANCH)));
                }
            } else {
                self.builder
                    .post(Material::Concrete, ends, cuts.map(|cut| part(cut, 1.0)));
            }
        }
    }

    fn fitting(&mut self, catalog: &Catalog, fitting: &Fitting) -> Result<(), PoleError> {
        match fitting {
            Fitting::None => {}
            Fitting::Clamp(code) => {
                let Some(clamp) = catalog.clamp(code) else {
                    return error(format!("the clamp {code} isn't in the catalogue"));
                };
                let y = self.built.height - clamp.drop;
                let face = 0.5 * self.profile.at(y + self.built.depth).across;
                let middle = DVec3::new(0.0, y - 0.5 * clamp.height, face + 0.5 * clamp.offset);
                let half = [
                    DVec3::X * (0.5 * clamp.width),
                    DVec3::Y * (0.5 * clamp.height),
                    DVec3::Z * (0.5 * clamp.offset),
                ];
                self.builder.block(Material::Galvanised, middle, half);
                self.built
                    .fixings
                    .push(DVec3::new(0.0, y - clamp.height, face + clamp.offset));
            }
            Fitting::Crossarm(code) => {
                let Some(arm) = catalog.crossarm(code) else {
                    return error(format!("the crossarm {code} isn't in the catalogue"));
                };
                let y = self.built.height - arm.drop;
                let half = [
                    DVec3::X * (0.5 * arm.section),
                    DVec3::Y * (0.5 * arm.section),
                    DVec3::Z * (0.5 * arm.length),
                ];
                self.builder
                    .block(Material::Galvanised, DVec3::Y * (y + 0.5 * arm.section), half);
                let [height, diameter] = arm.insulator;
                let sides = self.detail.sides(8, 5, 3);
                for position in &arm.positions {
                    let foot = DVec3::new(0.0, y + arm.section, *position);
                    let top = foot + DVec3::Y * height;
                    let radii = [0.5 * diameter, 0.3 * diameter];
                    self.builder
                        .frustum(Material::Porcelain, [foot, top], radii, sides, [true; 2]);
                    self.built.fixings.push(top);
                }
            }
        }
        Ok(())
    }

    /// The lamps are on the head of the pole: one for lighting which carries no conductors.
    fn on_head(&self, spec: &PoleSpec) -> bool {
        matches!(spec.family, Family::Lighting | Family::Steel) && self.built.fixings.is_empty()
    }

    fn lamps(&mut self, catalog: &Catalog, spec: &PoleSpec) -> Result<(), PoleError> {
        if spec.lamps.is_empty() {
            return Ok(());
        }
        let Some(intensity) = catalog.intensity() else {
            return error("the photometry isn't in the catalogue".to_owned());
        };
        let on_head = self.on_head(spec);
        // an arm with its lamp stays clear under the lowest conductor
        let lowest = self.built.fixings.iter().map(|fixing| fixing.y).reduce(f64::min);
        let limit = match lowest {
            Some(lowest) => Some(lowest - clearance(catalog, "arm_conductors")?),
            None => None,
        };
        for lamp_spec in &spec.lamps {
            let (Some(arm), Some(lamp)) = (catalog.arm(&lamp_spec.arm), catalog.lamp(&lamp_spec.lamp)) else {
                return error(format!(
                    "the arm {} or the luminaire {} isn't in the catalogue",
                    lamp_spec.arm, lamp_spec.lamp
                ));
            };
            let tilt = set_on_arm(arm, lamp, lamp_spec)?;
            let out = way_of(lamp_spec.heading.rem_euclid(360.0).round());
            let mut y = self.built.height - if on_head { 0.0 } else { ARM_UNDER };
            if let Some(limit) = limit {
                y = y.min(limit - rise(arm, lamp, lamp_spec, tilt, out));
            }
            let face = if on_head {
                0.0
            } else {
                face(self.profile.at(y + self.built.depth), out, spec.family)
            };
            let foot = out * face + DVec3::Y * y;
            self.built.feet.push(foot);
            self.lamp(arm, lamp, lamp_spec, tilt, foot, out, intensity);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn lamp(
        &mut self,
        arm: &Arm,
        lamp: &Lamp,
        spec: &LampSpec,
        tilt: f64,
        foot: DVec3,
        out: DVec3,
        intensity: f64,
    ) {
        let axis = arm_axis(arm, foot, out);
        let sides = self.detail.sides(8, 5, 3);
        self.builder
            .rope(Material::Galvanised, &axis, 0.5 * arm.tube, sides);
        let seat = seat(arm, spec, tilt, axis[axis.len() - 1], out);
        let [length, width, height] = lamp.size;
        let middle = seat.end + seat.along * (0.5 * length) - seat.up * (0.5 * height);
        let half = [
            seat.along * (0.5 * length),
            seat.up * (0.5 * height),
            seat.side * (0.5 * width),
        ];
        self.builder.block(Material::PaintedSteel, middle, half);
        // the glass under it, a hair lower so that it isn't in the same plane
        let glass = middle - seat.up * (0.5 * height + 0.002);
        let half = [
            seat.along * (0.4 * length),
            seat.up * 0.002,
            seat.side * (0.4 * width),
        ];
        let colour = match lamp.colour {
            Some(colour) => colour.map(f64::from),
            None => colour_of(lamp.temperature),
        };
        let bytes = colour.map(|part| part.round() as u8);
        self.builder.block(Material::LampGlass(bytes), glass, half);
        let falloff = lamp.beam.unwrap_or(USUAL_BEAM);
        // the light spread evenly over its cone
        let angle = (0.5 * falloff).to_radians();
        let solid = std::f64::consts::TAU * (1.0 - math::cos(angle));
        self.built.lights.push(Light {
            at: seat.end + seat.along * (0.5 * length) - seat.up * (height + 0.01),
            direction: -seat.up,
            colour,
            cone: Cone {
                falloff,
                hotspot: 0.5 * falloff,
            },
            power: 100.0 * lamp.flux / solid / intensity.max(1e-3),
        });
    }

    /// Nothing beside a pole is lower over the ground than the catalogue allows. A lamp on the head of a low pole in a park is
    /// something else.
    fn check(&self, catalog: &Catalog, spec: &PoleSpec) -> Result<(), PoleError> {
        let built = &self.built;
        if built.fixings.is_empty() && (built.feet.is_empty() || self.on_head(spec)) {
            return Ok(());
        }
        let least = clearance(catalog, "fittings_ground")?;
        if built
            .fixings
            .iter()
            .chain(&built.feet)
            .any(|place| place.y < least)
        {
            return error(format!(
                "the pole {} set {} m deep has its fittings lower than {least} m over the ground",
                spec.code, built.depth
            ));
        }
        Ok(())
    }
}

fn clearance(catalog: &Catalog, over: &str) -> Result<f64, PoleError> {
    let found = catalog.clearance(over);
    found.ok_or_else(|| PoleError(format!("the clearance {over} isn't in the catalogue")))
}

/// How steep a lamp is set on its arm, if that can be.
fn set_on_arm(arm: &Arm, lamp: &Lamp, spec: &LampSpec) -> Result<f64, PoleError> {
    let code = &spec.lamp;
    let [low, high] = lamp.tilt;
    let tilt = spec.tilt.map_or(low, f64::round);
    if !(low..=high).contains(&tilt) {
        return error(format!(
            "the luminaire {code} is set at {low} to {high} degrees on its arm, not {tilt}"
        ));
    }
    if arm.tilt + tilt > STEEPEST {
        let sum = arm.tilt + tilt;
        return error(format!(
            "the luminaire {code} on the arm {} is tilted {sum} degrees, more than {STEEPEST}",
            spec.arm
        ));
    }
    if spec.roll.round().abs() > SLACK || spec.turn.round().abs() > SLACK {
        return error(format!(
            "the luminaire {code} is rolled {} and turned {} degrees, more than the {SLACK} of its mounting",
            spec.roll, spec.turn
        ));
    }
    Ok(tilt)
}

/// Tilted up by the arm and by itself, then turned aside about the upright and rolled about its own axis.
fn seat(arm: &Arm, spec: &LampSpec, tilt: f64, end: DVec3, out: DVec3) -> Seat {
    let pitch = (arm.tilt + tilt).to_radians();
    let along = turned(
        out * math::cos(pitch) + DVec3::Y * math::sin(pitch),
        DVec3::Y,
        spec.turn.round(),
    );
    let side = turned(DVec3::Y.cross(out), DVec3::Y, spec.turn.round());
    let side = turned(side, along, spec.roll.round());
    Seat {
        end,
        along,
        side,
        up: along.cross(side),
    }
}

/// How high an arm with its lamp reaches over its foot.
fn rise(arm: &Arm, lamp: &Lamp, spec: &LampSpec, tilt: f64, out: DVec3) -> f64 {
    let axis = arm_axis(arm, DVec3::ZERO, out);
    let seat = seat(arm, spec, tilt, axis[axis.len() - 1], out);
    let [length, width, height] = lamp.size;
    let mut top = axis
        .iter()
        .fold(0.0, |top: f64, point| top.max(point.y + 0.5 * arm.tube));
    for corner in 0..8 {
        let on = |bit: i32| if corner & bit != 0 { 1.0 } else { 0.0 };
        let at = seat.end + seat.along * (length * on(1)) + seat.side * (width * (on(2) - 0.5))
            - seat.up * (height * on(4));
        top = top.max(at.y);
    }
    top
}

/// From the axis of a pole to its face on the way out.
fn face(cut: Section, out: DVec3, family: Family) -> f64 {
    if family != Family::Zn {
        return 0.5 * cut.across;
    }
    let limit = |size: f64, part: f64| {
        if part > 1e-9 {
            0.5 * size / part
        } else {
            f64::INFINITY
        }
    };
    limit(cut.along, out.x.abs()).min(limit(cut.across, out.z.abs()))
}

/// The colour of a black body so hot, kelvins, 0 to 255: the fit of Tanner Helland.
pub fn colour_of(kelvins: f64) -> [f64; 3] {
    let t = kelvins.clamp(1000.0, 40_000.0) / 100.0;
    let colour = if t > 66.0 {
        [
            329.698_727_446 * math::pow(t - 60.0, -0.133_204_759_2),
            288.122_169_528_3 * math::pow(t - 60.0, -0.075_514_849_2),
            255.0,
        ]
    } else {
        let blue = if t <= 19.0 {
            0.0
        } else {
            138.517_731_223_1 * math::ln(t - 10.0) - 305.044_792_730_7
        };
        [255.0, 99.470_802_586_1 * math::ln(t) - 161.119_568_166_1, blue]
    };
    colour.map(|part| part.clamp(0.0, 255.0))
}
