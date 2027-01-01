// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! The state of an assembly and its steps: lines, points, clamps, chains of a length in steps.

use std::collections::BTreeMap;

use super::catalog::{Catalogue, Part, Registration, Scheme};
use super::plane::{Flat, place, roll_quarter};
use super::solve::Input;
use super::steps::{Op, Step, Term, Word};
use super::{Placed, Solved, to_number};

/// The assembly can't go on; the reason is among the warnings.
pub(super) struct Failed;
pub(super) type Done<T = ()> = Result<T, Failed>;

/// A straight line in the plane, with named places along it.
#[derive(Clone, Debug)]
pub(super) struct Line {
    pub axis: Axis,
    pub stations: BTreeMap<String, f64>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Axis {
    pub origin: Flat,
    pub direction: Flat,
    pub normal: Flat,
}

impl Axis {
    pub fn at(&self, distance: f64) -> Flat {
        self.origin + self.direction * distance
    }
}

/// A bracket while it is put together.
pub(super) struct Builder<'a> {
    pub catalogue: &'a Catalogue,
    pub scheme: &'a Scheme,
    pub input: &'a Input<'a>,
    pub registration: Option<&'a Registration>,
    pub out: Solved,
    pub label: String,
    pub points: BTreeMap<String, Flat>,
    pub lines: BTreeMap<String, Line>,
    /// A set of arms on a rope, and whether it goes away from the pole.
    pub hung: Option<(&'a str, bool)>,
}

pub(super) fn text_of(value: f64) -> String {
    format!("{value:.3}")
}

/// A named number of a part.
fn field_of(part: &Part, field: &str) -> Option<f64> {
    Some(match field {
        "length" => part.length,
        "clearance" => part.clearance,
        "pin" => part.pin,
        "radius" => part.radius,
        "eye" => part.eye,
        "hook.y" => part.hook[0],
        "hook.z" => part.hook[1],
        "end.y" => part.end[0],
        "end.z" => part.end[1],
        _ => return None,
    })
}

fn is_field(field: &str) -> bool {
    matches!(
        field,
        "length" | "clearance" | "pin" | "radius" | "eye" | "hook.y" | "hook.z" | "end.y" | "end.z"
    )
}

impl<'a> Builder<'a> {
    pub fn new(
        catalogue: &'a Catalogue,
        scheme: &'a Scheme,
        input: &'a Input<'a>,
        registration: Option<&'a Registration>,
    ) -> Self {
        let mut points: BTreeMap<String, Flat> = [
            ("wire", Flat::default()),
            ("messenger", input.messenger),
            ("strut_mount", input.strut_mount),
            ("stay_mount", input.stay_mount),
            ("steady_mount", input.steady_mount),
        ]
        .into_iter()
        .map(|(name, at)| (name.to_owned(), at))
        .collect();
        if let Some(set) = registration {
            points.insert("registration".to_owned(), Flat::new(set.clamp, set.tube));
        }
        points.extend(input.points.iter().map(|(name, at)| ((*name).to_owned(), *at)));
        let mut builder = Self {
            catalogue,
            scheme,
            input,
            registration,
            out: Solved::default(),
            label: format!("cantilever {}-{}: ", scheme.card, scheme.execution),
            points,
            lines: BTreeMap::new(),
            hung: None,
        };
        // the clamp of the cord moved along the registration tube
        if let Some(shift) = builder.given("#cord_shift")
            && let Some(at) = builder.points.get_mut("registration")
        {
            at.y += shift;
        }
        builder
    }

    /// A number among the overrides of the entry.
    pub fn given(&self, name: &str) -> Option<f64> {
        let text = self.input.overrides.get(name)?;
        Some(to_number(text).unwrap_or_default())
    }

    pub fn fail<T>(&mut self, reason: &str) -> Done<T> {
        self.warn(reason);
        Err(Failed)
    }

    pub fn warn(&mut self, text: &str) {
        self.out.warnings.push(format!("{}{text}", self.label));
    }

    pub fn run(&mut self, steps: &'a [Step]) -> Done {
        self.run_part(steps, 0, steps.len())
    }

    fn run_part(&mut self, steps: &'a [Step], begin: usize, end: usize) -> Done {
        let mut at = begin;
        while at < end {
            let step = &steps[at];
            if step.op == Op::Repeat {
                self.repeat(steps, at)?;
                at = step.end;
            } else {
                self.step(step)?;
                at += 1;
            }
        }
        Ok(())
    }

    /// Again until a point stays; only the warnings of the last time are kept.
    fn repeat(&mut self, steps: &'a [Step], at: usize) -> Done {
        let step = &steps[at];
        let times = self.number(&step.words[0].terms)?.clamp(0.0, 1000.0) as usize;
        let warnings = self.out.warnings.len();
        for _ in 0..times {
            self.out.warnings.truncate(warnings);
            let before = self.point(&step.words[1])?;
            self.run_part(steps, at + 1, step.end.saturating_sub(1))?;
            if (self.point(&step.words[1])? - before).length() < 1e-6 {
                break;
            }
        }
        Ok(())
    }

    fn step(&mut self, step: &'a Step) -> Done {
        let w = &step.words[..];
        match step.op {
            Op::Point => {
                let at = self.point(&w[1])?;
                self.set_point(&w[0].text, at);
            }
            Op::Shift => {
                let base = self.point(&w[1])?;
                let by = Flat::new(self.number(&w[2].terms)?, self.number(&w[3].terms)?);
                self.set_point(&w[0].text, base + by);
            }
            Op::Side => {
                let line = self.axis(&w[1].text)?;
                let at = line.at(self.number(&w[2].terms)?) + line.normal * self.number(&w[3].terms)?;
                self.set_point(&w[0].text, at);
            }
            Op::Line => {
                let origin = self.point(&w[1])?;
                let direction = match w[2].text.as_str() {
                    "toward" => (self.point(&w[3])? - origin).unit(),
                    "dir" => Flat::new(self.number(&w[3].terms)?, self.number(&w[4].terms)?).unit(),
                    _ => self.axis(&w[3].text)?.direction,
                };
                self.make_line(&w[0].text, origin, direction);
            }
            Op::Hang => self.hang(w)?,
            Op::HangAt => self.hang_at(w)?,
            Op::HangTo => self.hang_to(w)?,
            Op::Tangent => self.tangent(w)?,
            Op::Level => {
                let line = self.axis(&w[0].text)?;
                if line.direction.z.abs() < 1e-6 {
                    return self.fail(&format!(
                        "line \"{}\" is level, nothing on it can be set to a height",
                        w[0].text
                    ));
                }
                let side = self.number(&w[3].terms)?;
                let target = self.point(&w[2])?;
                let at = (target.z - line.origin.z - side * line.normal.z) / line.direction.z;
                self.set_station(&w[0].text, &w[1].text, at);
            }
            Op::Across => {
                let line = self.axis(&w[0].text)?;
                if line.direction.y.abs() < 1e-6 {
                    return self.fail(&format!(
                        "line \"{}\" is vertical, nothing on it can be set across",
                        w[0].text
                    ));
                }
                let side = self.number(&w[3].terms)?;
                let target = self.point(&w[2])?;
                let at = (target.y - line.origin.y - side * line.normal.y) / line.direction.y;
                self.set_station(&w[0].text, &w[1].text, at);
            }
            Op::Project => self.project(w)?,
            Op::Limit => {
                let at = self.station(&w[0].text, &w[1].text)?;
                let over = self.number(&w[2].terms)? - at;
                let margin = self.number(&w[3].terms)?;
                self.set_value(format!("{}.overhang", w[0].text), over);
                if over < margin {
                    let (what, by) = (self.described(&w[0].text), text_of(margin - over));
                    self.warn(&format!("{what} is {by} m too short for the {}", w[1].text));
                }
            }
            Op::Export => {
                let at = self.point(&w[0])?;
                self.set_value(format!("{}.y", w[0].text), at.y);
                self.set_value(format!("{}.z", w[0].text), at.z);
            }
            Op::AtLeast => {
                let at = self.station(&w[0].text, &w[1].text)?;
                let least = self.number(&w[2].terms)?;
                self.set_station(&w[0].text, &w[1].text, at.max(least));
            }
            Op::Window => {
                let at = self.station(&w[0].text, &w[1].text)?;
                if w[2].text != "-" && at < self.number(&w[2].terms)? {
                    self.warn(&format!(
                        "the {} falls too close to the start of the {}",
                        w[1].text, w[0].text
                    ));
                }
                if w[3].text != "-" && at > self.number(&w[3].terms)? {
                    self.warn(&format!(
                        "the {} falls too close to the end of the {}",
                        w[1].text, w[0].text
                    ));
                }
            }
            Op::Anchor => self.anchor(w)?,
            Op::Chain => self.chain(w)?,
            Op::Place => {
                if w[0].optional && !self.has_role(&w[0].text) {
                    return Ok(());
                }
                let part = self.part(&w[0].text)?;
                let (at, along) = (self.point(&w[1])?, self.direction(&w[2].text)?);
                self.put(place(&w[0].text, &part.name, at, along, Flat::rest(&w[3].text)));
            }
            Op::Roll => {
                if w[1].text != "-" && !self.has_role(&w[1].text) {
                    return Ok(());
                }
                let Some(placed) = self.placed(&w[0].text) else {
                    return self.fail(&format!("\"roll\" of \"{}\", which isn't placed yet", w[0].text));
                };
                // a rope drawn out along its own Z: a turn about Y would put it across
                let [x, y, z] = placed.scale;
                if !(z != x && y == x) {
                    roll_quarter(placed);
                }
            }
            Op::Flip => {
                let Some(placed) = self.placed(&w[0].text) else {
                    return self.fail(&format!("\"flip\" of \"{}\", which isn't placed yet", w[0].text));
                };
                for at in [0, 3, 6, 2, 5, 8] {
                    placed.rotation[at] = -placed.rotation[at];
                }
            }
            Op::Snap => self.snap(w)?,
            Op::Platform => self.platform(w)?,
            Op::Tee => self.tee(w)?,
            Op::TeeBar => self.tee_bar(w)?,
            Op::Stretch => self.stretch(w)?,
            Op::Vee => self.vee(w)?,
            Op::ArmRopes => self.arm_ropes(w)?,
            Op::ArmCords => self.arm_cords(w)?,
            Op::SetArms => self.set_arms(w)?,
            Op::HangArms => self.hang_arms(w)?,
            Op::Registration => {
                let Some(set) = self.registration else {
                    return self.fail(&format!("unknown registration \"{}\"", self.scheme.registration));
                };
                for item in &set.items {
                    let mut placed = Placed::new("registration", &item.part, item.position);
                    placed.rotation = item.rotation;
                    self.out.parts.push(placed);
                }
            }
            Op::Repeat | Op::EndRepeat => {}
        }
        Ok(())
    }

    // ---- names

    fn part_name(&self, role: &str) -> Option<&'a str> {
        let name = self
            .input
            .overrides
            .get(role)
            .or_else(|| self.scheme.roles.get(role))?;
        (!name.is_empty()).then_some(name.as_str())
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.part_name(role).is_some()
    }

    pub fn part(&mut self, role: &str) -> Done<&'a Part> {
        let Some(name) = self.part_name(role) else {
            return self.fail(&format!("the scheme has no part for the role \"{role}\""));
        };
        match self.catalogue.parts.get(name) {
            Some(part) => Ok(part),
            None => self.fail(&format!("unknown part \"{name}\" for the role \"{role}\"")),
        }
    }

    pub fn point_of(&mut self, part: &Part, name: &str) -> Done<Flat> {
        match part.points.get(name) {
            Some(at) => Ok((*at).into()),
            None => self.fail(&format!("part \"{}\" has no point \"{name}\"", part.name)),
        }
    }

    pub fn described(&self, role: &str) -> String {
        self.part_name(role)
            .map_or_else(|| role.to_owned(), |name| format!("{role} \"{name}\""))
    }

    pub fn axis(&mut self, name: &str) -> Done<Axis> {
        match self.lines.get(name) {
            Some(line) => Ok(line.axis),
            None => self.fail(&format!("unknown line \"{name}\"")),
        }
    }

    pub fn station(&mut self, line: &str, name: &str) -> Done<f64> {
        self.axis(line)?;
        match self.lines.get(line).and_then(|line| line.stations.get(name)) {
            Some(at) => Ok(*at),
            None => self.fail(&format!("line \"{line}\" has no position \"{name}\"")),
        }
    }

    pub fn set_station(&mut self, line: &str, name: &str, at: f64) {
        if let Some(line) = self.lines.get_mut(line) {
            line.stations.insert(name.to_owned(), at);
        }
    }

    pub fn set_point(&mut self, name: &str, at: Flat) {
        self.points.insert(name.to_owned(), at);
    }

    pub fn set_value(&mut self, name: String, value: f64) {
        self.out.values.insert(name, value);
    }

    pub fn make_line(&mut self, name: &str, origin: Flat, direction: Flat) {
        let axis = Axis {
            origin,
            direction,
            normal: direction.normal(),
        };
        self.lines.insert(
            name.to_owned(),
            Line {
                axis,
                stations: BTreeMap::new(),
            },
        );
    }

    pub fn wire(&self) -> Flat {
        self.points.get("wire").copied().unwrap_or_default()
    }

    // ---- values

    fn rule(&mut self, name: &str) -> Done<f64> {
        let rules = &self.catalogue.rules;
        // told by the entry: the least, the best and the most at once
        if name.starts_with("stay_gap")
            && let Some(gap) = self.given("#stay_gap")
        {
            return Ok(gap);
        }
        Ok(match name {
            "stay_gap_min" => rules.stay_gap[0],
            "stay_gap" => rules.stay_gap[1],
            "stay_gap_max" => rules.stay_gap[2],
            "clamp_margin" => rules.clamp_margin,
            "cord_clamp_inset" => rules.cord_clamp_inset,
            _ => return self.fail(&format!("unknown rule \"{name}\"")),
        })
    }

    pub fn value(&mut self, text: &str) -> Done<f64> {
        if let Some((head, tail)) = text.split_once('.') {
            if head == "rules" {
                return self.rule(tail);
            }
            if let Some(at) = self.lines.get(head).and_then(|line| line.stations.get(tail)) {
                return Ok(*at);
            }
            if is_field(tail) {
                let part = self.part(head)?;
                return Ok(field_of(part, tail).unwrap_or_default());
            }
            let of = |at: Flat, axis: &str| match axis {
                "y" => Some(at.y),
                "z" => Some(at.z),
                _ => None,
            };
            if self.has_role(head)
                && let Some((name, axis)) = tail.rsplit_once('.')
            {
                let part = self.part(head)?;
                let at = part.points.get(name).map(|at| Flat::from(*at));
                if let Some(value) = at.and_then(|at| of(at, axis)) {
                    return Ok(value);
                }
            }
            if let Some(value) = self.out.values.get(text) {
                return Ok(*value);
            }
            if let Some((name, axis)) = text.rsplit_once('.')
                && let Some(value) = self.points.get(name).and_then(|at| of(*at, axis))
            {
                return Ok(value);
            }
        }
        self.fail(&format!("unknown value \"{text}\""))
    }

    pub fn number(&mut self, terms: &[Term]) -> Done<f64> {
        let mut sum = None;
        for term in terms {
            let value = match term.number {
                Some(number) => number,
                None => self.value(&term.name)?,
            };
            let value = if term.minus { -value } else { value };
            sum = Some(sum.map_or(value, |sum| sum + value));
        }
        match sum {
            Some(sum) => Ok(sum),
            None => self.fail("an empty expression"),
        }
    }

    pub fn point(&mut self, word: &Word) -> Done<Flat> {
        if let Some(line) = &word.line {
            let axis = self.axis(line)?;
            return Ok(axis.at(self.number(&word.terms)?));
        }
        match self.points.get(&word.text) {
            Some(at) => Ok(*at),
            None => self.fail(&format!("unknown point \"{}\"", word.text)),
        }
    }

    /// Along a line, against it (`-name`), or across it (`name.up`, `name.down`).
    pub fn direction(&mut self, text: &str) -> Done<Flat> {
        let (name, back) = text.strip_prefix('-').map_or((text, false), |name| (name, true));
        let whole = self.lines.contains_key(name);
        let across = |ending| {
            name.strip_suffix(ending)
                .filter(|line| !whole && !line.is_empty())
        };
        let result = if let Some(line) = across(".up") {
            self.axis(line)?.normal
        } else if let Some(line) = across(".down") {
            self.axis(line)?.normal * -1.0
        } else {
            self.axis(name)?.direction
        };
        Ok(if back { result * -1.0 } else { result })
    }

    // ---- what is placed

    /// Puts a part; one of the same role, from an earlier time of a repeat, gives its place.
    pub fn put(&mut self, mut placed: Placed) {
        if placed.model.is_empty()
            && let Some(part) = self.catalogue.parts.get(&placed.part)
            && !part.model.is_empty()
        {
            placed.model = format!("{}{}", self.catalogue.models, part.model);
        }
        let former = self.out.parts.iter_mut().find(|other| other.role == placed.role);
        match former.filter(|_| placed.role != "registration") {
            Some(former) => *former = placed,
            None => self.out.parts.push(placed),
        }
    }

    fn placed(&mut self, role: &str) -> Option<&mut Placed> {
        self.out.parts.iter_mut().find(|placed| placed.role == role)
    }
}
