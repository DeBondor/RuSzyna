// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_line.cpp, world/powerline_node.cpp
//! A power line: its conductor from point to point, each of its sections under one stress.

use std::collections::HashMap;

use rsz_core::glam::DVec3;
use rsz_core::math;
use rsz_scenery::{Entry, Item};
use rsz_text::Diagnostics;

use super::catalog::{Catalog, Conductor};
use super::pole::{Built, PoleSpec, number};
use super::span::{catenary_parameter, ruling_span, span_curve, stress_at};
use crate::catenary::look::{Detail, WireLine};
use crate::catenary::solid::{Builder, Material, Shape};
use crate::num::clamp;
use crate::words::{Described, Words, describe, shown};

/// Points nearer than that, on the level, are on one pole: nothing hangs between them, metres.
const SHORTEST: f64 = 0.1;
/// A fixing farther than that from what the line says is told, metres.
const FAR: f64 = 5.0;
/// A span no longer than that is drawn with as many points as ever, a longer one with as many more, up to the length of the second,
/// metres.
const PLAIN_SPAN: f64 = 100.0;
const LONGEST_DRAWN: f64 = 1000.0;
/// The most points of a line.
const MOST_POINTS: usize = 100_000;

/// A point of a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinePoint {
    /// Where it is.
    pub at: DVec3,
    /// The pole it is fixed to; empty for none.
    pub pole: String,
    /// The conductor is held fast here, so that each side has a stress of its own.
    pub anchor: bool,
}

/// `powerline`: a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Its conductor.
    pub wire: Conductor,
    /// Its colour, sRGB.
    pub colour: [u8; 3],
    /// Its points.
    pub points: Vec<LinePoint>,
}

fn level(a: DVec3, b: DVec3) -> f64 {
    math::hypot(b.x - a.x, b.z - a.z)
}

/// How many points a span of a length is drawn along, where one of [`PLAIN_SPAN`] has `plain`. Of entry 206 of the newer original, as
/// [`span_reach`] is.
fn span_samples(length: f64, plain: usize) -> usize {
    (plain as f64 * clamp(length, PLAIN_SPAN, LONGEST_DRAWN) / PLAIN_SPAN).ceil() as usize
}

/// How much farther from its middle a span of a length is to be seen, metres: a long one is near its ends and far from its middle.
pub fn span_reach(length: f64) -> f64 {
    0.5 * (length.max(PLAIN_SPAN) - PLAIN_SPAN)
}

impl Line {
    /// Its length from end to end of a span, metres.
    pub fn span_length(&self, span: usize) -> f64 {
        let ends = self.points.get(span..span + 2);
        ends.map_or(0.0, |two| two[0].at.distance(two[1].at))
    }

    /// Reads what an entry has between `powerline` and `endpowerline`, in the world moved by `offset`.
    pub(crate) fn read(words: &mut Words<'_>, offset: DVec3) -> Result<Self, String> {
        let mut line = Self {
            wire: Conductor {
                reference_load: 1.0,
                ..Conductor::default()
            },
            colour: [40; 3],
            points: Vec::new(),
        };
        let mut next = words.next_kept();
        while let Some(word) = next {
            next = match word.to_ascii_lowercase().as_str() {
                "conductor" => line.conductor(words)?,
                "point" => {
                    let count = line.points.len() + 1;
                    let place = [(); 3].map(|()| number(words.next_kept()));
                    let [Some(x), Some(y), Some(z)] = place else {
                        return Err(format!("point {count} isn't three numbers"));
                    };
                    let mut point = LinePoint {
                        at: DVec3::new(x, y, z) + offset,
                        ..LinePoint::default()
                    };
                    let is = |word: Option<&str>, key: &str| {
                        word.is_some_and(|word| word.eq_ignore_ascii_case(key))
                    };
                    let mut word = words.next_kept();
                    if is(word, "pole") {
                        let pole = words.next_kept();
                        point.pole = pole
                            .ok_or_else(|| format!("the pole of point {count} is missing"))?
                            .to_owned();
                        word = words.next_kept();
                    }
                    if is(word, "anchor") {
                        point.anchor = true;
                        word = words.next_kept();
                    }
                    if count <= MOST_POINTS {
                        line.points.push(point);
                    }
                    word
                }
                "colour" => {
                    let parts = [(); 3].map(|()| number(words.next_kept()));
                    let [Some(red), Some(green), Some(blue)] = parts else {
                        return Err("colour isn't three numbers".to_owned());
                    };
                    line.colour = [red, green, blue].map(|part| part.round().clamp(0.0, 255.0) as u8);
                    words.next_kept()
                }
                other => return Err(format!("\"{}\" isn't known", shown(other))),
            };
        }
        if line.wire.code.is_empty() {
            return Err("the conductor is missing".to_owned());
        }
        if line.points.len() < 2 {
            return Err("a line takes two points or more".to_owned());
        }
        Ok(line)
    }

    /// Gives the word after what belongs to the conductor.
    fn conductor<'a>(&mut self, words: &mut Words<'a>) -> Result<Option<&'a str>, String> {
        let wire = &mut self.wire;
        let code = words.next_kept().ok_or("the code of the conductor is missing")?;
        code.clone_into(&mut wire.code);
        let code = shown(code);
        const KEYS: [&str; 8] = [
            "diameter",
            "mass",
            "cores",
            "section",
            "modulus",
            "expansion",
            "stress",
            "temperature",
        ];
        let mut given = 0_u32;
        let mut next = words.next_kept();
        while let Some(word) = next {
            let key = word.to_ascii_lowercase();
            let place = KEYS.iter().position(|known| *known == key);
            if place.is_none() && key != "load" {
                break;
            }
            let value = number(words.next_kept())
                .ok_or_else(|| format!("the value of \"{key}\" of conductor {code} isn't a number"))?;
            given |= place.map_or(0, |place| 1 << place);
            match key.as_str() {
                "diameter" => wire.diameter = value * 0.001,
                "mass" => wire.mass = value * 0.001,
                // 2.5 cores aren't rounded to a conductor
                "cores" => {
                    wire.cores = if value == value.floor() {
                        value.clamp(0.0, 1e6) as u32
                    } else {
                        0
                    }
                }
                "section" => wire.area = value * 1.0e-6,
                "modulus" => wire.modulus = value * 1.0e6,
                "expansion" => wire.expansion = value,
                "stress" => wire.stress = value * 1.0e6,
                "temperature" => wire.temperature = value,
                _ => wire.reference_load = value,
            }
            next = words.next_kept();
        }
        let positive = [wire.diameter, wire.mass, wire.area, wire.modulus, wire.stress];
        let complete = given == (1 << KEYS.len()) - 1
            && wire.cores > 0
            && wire.reference_load >= 1.0
            && positive.iter().all(|value| *value > 0.0);
        if !complete {
            return Err(format!(
                "conductor {code} is incomplete: diameter, mass, cores, section, modulus, expansion, stress and temperature, all above 0, the cores a whole number"
            ));
        }
        Ok(next)
    }

    /// The stress of each span at a temperature, degrees, with a load on the conductor (1: none; more with ice), pascals. The spans
    /// from one anchor to the next have one. 0: nothing hangs there.
    pub fn stresses(&self, temperature: f64, load: f64) -> Vec<f64> {
        let points = &self.points;
        let count = points.len().saturating_sub(1);
        let mut stresses = Vec::with_capacity(count);
        while stresses.len() < count {
            let first = stresses.len();
            let last = (first + 1..count)
                .find(|point| points[*point].anchor)
                .unwrap_or(count);
            let lengths = points[first..=last]
                .windows(2)
                .map(|two| level(two[0].at, two[1].at));
            let lengths: Vec<f64> = lengths.filter(|length| *length >= SHORTEST).collect();
            let stress = ruling_span(&lengths).map(|ruling| stress_at(&self.wire, ruling, temperature, load));
            stresses.resize(last, stress.unwrap_or(0.0));
        }
        stresses
    }

    /// The points the conductor of a span hangs along at a stress. Empty where nothing hangs.
    pub fn curve(&self, span: usize, stress: f64, load: f64, samples: usize) -> Vec<DVec3> {
        let Some([start, end]) = self.points.get(span..span + 2).map(|two| [two[0].at, two[1].at]) else {
            return Vec::new();
        };
        let length = level(start, end);
        let parameter = catenary_parameter(&self.wire, stress, load);
        if length < SHORTEST || stress <= 0.0 {
            return Vec::new();
        }
        let way = DVec3::new(end.x - start.x, 0.0, end.z - start.z) / length;
        let curve = span_curve(length, end.y - start.y, parameter, samples);
        let points = curve
            .into_iter()
            .map(|point| start + way * point.along + DVec3::Y * point.up);
        points.collect()
    }

    /// Whether the line passes over or under a straight piece in plan.
    pub fn crosses(&self, from: DVec3, to: DVec3) -> bool {
        let way = (to - from).with_y(0.0);
        self.points.windows(2).any(|two| {
            let run = (two[1].at - two[0].at).with_y(0.0);
            let offset = (from - two[0].at).with_y(0.0);
            let cross = |a: DVec3, b: DVec3| a.x * b.z - a.z * b.x;
            let across = cross(run, way);
            if across.abs() < 1e-9 {
                return false;
            }
            let (along, other) = (cross(offset, way) / across, cross(offset, run) / across);
            (0.0..=1.0).contains(&along) && (0.0..=1.0).contains(&other)
        })
    }
}

/// The power lines of a scenery with their poles.
#[derive(Clone, Debug, Default)]
pub struct PowerLines {
    /// The lines. Their points are at the fixings of the poles they name.
    pub lines: Vec<Described<Line>>,
    /// The poles.
    pub poles: Vec<Described<PoleSpec>>,
    /// The number of the shape of each pole among [`PowerLines::models`]. None: it can't be made.
    pub shapes: Vec<Option<usize>>,
    /// The shapes: the poles which are the same have one.
    pub models: Vec<[Built; 3]>,
}

impl PowerLines {
    /// Takes the lines and the poles of a scenery.
    pub fn new<'a>(
        entries: impl IntoIterator<Item = &'a Entry>,
        catalog: &Catalog,
        diagnostics: &Diagnostics,
    ) -> Self {
        enum Either {
            Line(Line),
            Pole(PoleSpec),
        }
        let mut found = Self::default();
        for entry in entries {
            let mut fault = None;
            let described = describe(entry, diagnostics, |kind, words, offset| {
                let read = match kind {
                    "powerline" => Line::read(words, offset).map(Either::Line),
                    "powerpole" => PoleSpec::read(words, offset).map(Either::Pole),
                    _ => return None,
                };
                read.map_err(|text| fault = Some(text)).ok()
            });
            if let (Some(fault), Item::Other { kind, node, .. }) = (fault, &entry.item) {
                let broken = Described {
                    name: node.name.clone(),
                    at: Some(entry.at.clone()),
                    what: (),
                };
                broken.report(kind, &fault, diagnostics);
            }
            let Some(Described { name, at, what }) = described else {
                continue;
            };
            match what {
                Either::Line(what) => found.lines.push(Described { name, at, what }),
                Either::Pole(what) => found.poles.push(Described { name, at, what }),
            }
        }
        found.make_poles(catalog, diagnostics);
        found.fix(diagnostics);
        found
    }

    fn make_poles(&mut self, catalog: &Catalog, diagnostics: &Diagnostics) {
        let mut known: HashMap<String, Option<usize>> = HashMap::new();
        for pole in &self.poles {
            let spec = PoleSpec {
                at: DVec3::ZERO,
                yaw: 0.0,
                lean: Default::default(),
                lights: 0.0,
                ..pole.what.clone()
            };
            let shape = *known.entry(format!("{spec:?}")).or_insert_with(|| {
                let built = Detail::ALL.map(|detail| spec.build(catalog, detail));
                match built {
                    [Ok(near), Ok(middle), Ok(far)] => {
                        self.models.push([near, middle, far]);
                        Some(self.models.len() - 1)
                    }
                    [Err(fault), ..] | [_, Err(fault), _] | [.., Err(fault)] => {
                        pole.report("powerpole", &fault.0, diagnostics);
                        None
                    }
                }
            });
            self.shapes.push(shape);
        }
    }

    /// Moves the points of the lines to the fittings of the poles they name.
    fn fix(&mut self, diagnostics: &Diagnostics) {
        let mut names: HashMap<String, usize> = HashMap::new();
        for (index, pole) in self.poles.iter().enumerate() {
            names.insert(pole.name().to_lowercase(), index);
        }
        for line in &mut self.lines {
            let mut faults = Vec::new();
            for point in line.what.points.iter_mut().filter(|point| !point.pole.is_empty()) {
                let Some(pole) = names.get(&point.pole.to_lowercase()).copied() else {
                    continue;
                };
                let Some(model) = self.shapes[pole] else { continue };
                let spec = &self.poles[pole].what;
                let Some(fixing) = spec.nearest_fixing(&self.models[model][0], point.at) else {
                    continue;
                };
                let moved = fixing.distance(point.at);
                if moved > FAR {
                    faults.push(format!(
                        "it is drawn to pole \"{}\", {moved:.1} m from the point written for it",
                        point.pole
                    ));
                }
                point.at = fixing;
            }
            for fault in faults.iter().take(20) {
                line.report("powerline", fault, diagnostics);
            }
        }
    }

    /// The conductor of a span of a line as a tube against an origin.
    pub fn span_shape(
        &self,
        line: usize,
        span: usize,
        stress: f64,
        origin: DVec3,
        detail: Detail,
    ) -> Vec<Shape> {
        let line = &self.lines[line].what;
        let mut builder = Builder::new(origin);
        let samples = span_samples(line.span_length(span), detail.sides(24, 12, 8));
        let points = line.curve(span, stress, 1.0, samples);
        let sides = detail.sides(8, 4, 3);
        builder.rope(
            Material::Painted(line.colour),
            &points,
            0.5 * line.wire.diameter,
            sides,
        );
        builder.finish()
    }

    /// The same as lines.
    pub fn span_lines(&self, line: usize, span: usize, stress: f64, origin: DVec3) -> Vec<WireLine> {
        let line = &self.lines[line].what;
        let points = line.curve(span, stress, 1.0, span_samples(line.span_length(span), 10));
        let piece = |two: &[DVec3]| WireLine {
            material: Material::Painted(line.colour),
            radius: (0.5 * line.wire.diameter) as f32,
            ends: [two[0], two[1]].map(|end| (end - origin).as_vec3()),
        };
        points.windows(2).map(piece).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_spans_have_more_points_and_are_seen_from_farther() {
        for length in [0.0, 50.0, 100.0] {
            assert_eq!((span_samples(length, 24), span_reach(length)), (24, 0.0));
        }
        assert_eq!((span_samples(450.0, 24), span_reach(450.0)), (108, 175.0));
        // no more points past 1000 m, but seen from its ends still
        assert_eq!((span_samples(5000.0, 24), span_reach(5000.0)), (240, 2450.0));
    }
}
