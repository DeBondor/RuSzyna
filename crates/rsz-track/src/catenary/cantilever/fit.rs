// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! The steps of an assembly which fit one part to another: what hangs, touches, reaches by a chain, or is drawn out between points.

use rsz_core::math::{asin, cos, sin};

use super::Placed;
use super::build::{Builder, Done, text_of};
use super::catalog::Part;
use super::plane::{Flat, place};
use super::steps::Word;

fn range_of(least: f64, most: f64) -> String {
    if !least.is_finite() {
        format!("at most {most:.2}")
    } else if !most.is_finite() {
        format!("at least {least:.2}")
    } else {
        format!("{least:.2}-{most:.2}")
    }
}

/// A part drawn out to a length along its axis at rest, and thicker across it.
fn stretch(placed: &mut Placed, part: &Part, rest: &str, span: f64) {
    let along = if rest.ends_with('y') { 1 } else { 2 };
    for (axis, scale) in placed.scale.iter_mut().enumerate() {
        if axis != along {
            *scale *= part.girth;
        } else if part.length > 1e-6 {
            *scale = span / part.length;
        }
    }
}

impl<'a> Builder<'a> {
    /// The hook and the end of what hangs on a rope.
    fn hanging(&mut self, role: &str) -> Done<(&'a Part, Flat, Flat)> {
        let part = self.part(role)?;
        let (hook, end) = (Flat::from(part.hook), Flat::from(part.end));
        if (hook - end).length() < 1e-4 {
            return self.fail(&format!(
                "part \"{}\" has no \"hook\" and \"end\" points",
                part.name
            ));
        }
        Ok((part, hook, end))
    }

    fn hung_part(&mut self, role: &str, part: &Part, origin: Flat, pull: Flat, turn: f64) {
        let (hook, end) = (Flat::from(part.hook), Flat::from(part.end));
        self.set_point(&format!("{role}.hook"), origin + hook.turned(turn));
        self.set_point(&format!("{role}.end"), origin + end.turned(turn));
        self.make_line(role, origin, pull);
        self.put(place(role, &part.name, origin, pull, (hook - end).unit()));
    }

    /// A part in line with the cord: its zero at a point, from its end to its hook along the pull.
    pub(super) fn hang(&mut self, w: &[Word]) -> Done {
        let role = &w[0].text;
        let (part, hook, end) = self.hanging(role)?;
        let origin = self.point(&w[1])?;
        // with the cord on a band of the strut the clamp of the messenger hangs down by its own weight
        let loose = role == "messenger_clamp" && self.input.overrides.contains_key("#cord_band");
        let pull = if loose {
            Flat::UP
        } else {
            (origin - self.point(&w[2])?).unit()
        };
        let turn = pull.angle() - (hook - end).unit().angle();
        self.hung_part(role, part, origin, pull, turn);
        Ok(())
    }

    /// A part hanging straight down by its hook.
    pub(super) fn hang_at(&mut self, w: &[Word]) -> Done {
        let role = &w[0].text;
        let (part, hook, end) = self.hanging(role)?;
        let turn = Flat::UP.angle() - (hook - end).unit().angle();
        let origin = self.point(&w[1])? - hook.turned(turn);
        self.set_point(role, origin);
        self.hung_part(role, part, origin, Flat::UP, turn);
        Ok(())
    }

    /// A part with its zero on a rope, its hook on the eye of a clamp on a line: the higher of the two places where it reaches.
    pub(super) fn hang_to(&mut self, w: &[Word]) -> Done {
        let role = &w[0].text;
        let (part, hook, end) = self.hanging(role)?;
        let rope = self.point(&w[1])?;
        let line = self.axis(&w[2].text)?;
        let side = self.number(&w[4].terms)?;
        let base = line.origin + line.normal * side - rope;
        let radius = hook.length();
        let b = base.dot(line.direction);
        let c = base.dot(base) - radius * radius;
        let delta = b * b - c;
        if delta < 0.0 {
            return self.fail(&format!("the {role} can't reach the {} from the rope", w[2].text));
        }
        let places = [-b - delta.sqrt(), -b + delta.sqrt()];
        let eyes = places.map(|at| line.at(at) + line.normal * side);
        let pick = usize::from(eyes[0].z < eyes[1].z);
        let eye = eyes[pick];
        self.set_station(&w[2].text, &w[3].text, places[pick]);
        let turn = (eye - rope).angle() - hook.angle();
        let axis = (hook - end).unit();
        let pull = axis.turned(turn);
        self.set_point(role, rope);
        self.hung_part(role, part, rope, pull, turn);
        self.set_point(&format!("{role}.hook"), eye);
        Ok(())
    }

    /// A line from a point which touches a circle lying under it.
    pub(super) fn tangent(&mut self, w: &[Word]) -> Done {
        let from = self.point(&w[1])?;
        let center = self.point(&w[2])?;
        let radius = self.number(&w[3].terms)?;
        let toward = center - from;
        let distance = toward.length();
        if distance <= radius + 1e-6 {
            return self.fail(&format!(
                "line \"{}\" starts inside the circle it should touch",
                w[0].text
            ));
        }
        let along = (distance * distance - radius * radius).sqrt();
        let offset = asin(radius / distance);
        let mut heading = Flat::TO_TRACK;
        for sign in [1.0, -1.0] {
            let angle = toward.angle() + sign * offset;
            heading = Flat::new(cos(angle), sin(angle));
            if (from + heading * along - heading.normal() * radius - center).length() < 1e-6 {
                break;
            }
        }
        self.make_line(&w[0].text, from, heading);
        self.set_station(&w[0].text, &w[4].text, along);
        Ok(())
    }

    pub(super) fn project(&mut self, w: &[Word]) -> Done {
        let line = self.axis(&w[0].text)?;
        let nominal = (self.point(&w[2])? - line.origin).dot(line.direction);
        let end = self.number(&w[3].terms)?;
        let inset = self.number(&w[4].terms)?;
        let along = nominal.min(end - inset);
        self.set_station(&w[0].text, &w[1].text, along);
        self.set_value(format!("{}.overhang", w[0].text), end - along);
        self.set_value(format!("{}.short", w[0].text), (nominal - (end - inset)).max(0.0));
        if nominal < 0.0 {
            let what = self.described(&w[0].text);
            self.warn(&format!("{what} starts beyond the {}", w[1].text));
        }
        Ok(())
    }

    /// The holes of the end of a stay.
    fn holes(&mut self, role: &str) -> Done<&'a [f64]> {
        let part = self.part(role)?;
        if part.holes.is_empty() {
            return self.fail(&format!("part \"{}\" has no adjustment holes", part.name));
        }
        Ok(&part.holes)
    }

    /// Moves a point up or down so that a chain of one of its lengths reaches another; the one which moves it least.
    pub(super) fn anchor(&mut self, w: &[Word]) -> Done {
        let name = &w[0].text;
        let Some(old) = self.points.get(name).copied() else {
            return self.fail(&format!("unknown point \"{name}\""));
        };
        let target = self.point(&w[1])?;
        let base = self.number(&w[2].terms)?;
        let holes = self.holes(&w[3].text)?;
        let dy = target.y - old.y;
        let mut best: Option<(usize, f64)> = None;
        for (hole, length) in holes.iter().enumerate() {
            let reach = base + length;
            if reach <= dy.abs() {
                continue;
            }
            let rise = (reach * reach - dy * dy).sqrt();
            for z in [target.z + rise, target.z - rise] {
                if best.is_none_or(|(_, best)| (z - old.z).abs() < (best - old.z).abs()) {
                    best = Some((hole, z));
                }
            }
        }
        let last = holes.len() - 1;
        let (hole, z) = match best {
            Some(best) => best,
            None => {
                let short = dy.abs() - (base + holes[last]);
                if short > 0.02 {
                    let (what, by) = (self.described(&w[3].text), text_of(short));
                    self.warn(&format!(
                        "{what} can't make the chain from the {name} reach the {}, {by} m short",
                        w[1].text
                    ));
                    return Ok(());
                }
                (last, target.z)
            }
        };
        let shift = z - old.z;
        if shift.abs() > 0.15 {
            self.warn(&format!(
                "the {name} had to move {} m to reach the {}",
                text_of(shift),
                w[1].text
            ));
        }
        self.set_point(name, Flat::new(old.y, z));
        self.set_value(format!("{name}.shift"), shift);
        self.set_value(format!("{}.hole", w[3].text), hole as f64);
        Ok(())
    }

    /// A chain of a length in steps from a point to a line: the hole which puts its clamp best before another one.
    pub(super) fn chain(&mut self, w: &[Word]) -> Done {
        let (line_name, new) = (&w[0].text, &w[1].text);
        let line = self.axis(line_name)?;
        let anchor = self.point(&w[2])?;
        let side = self.number(&w[3].terms)?;
        let base = self.number(&w[4].terms)?;
        let part = self.part(&w[5].text)?;
        let reference = self.station(line_name, &w[6].text)?;
        let least = if w[7].text == "-" {
            f64::NEG_INFINITY
        } else {
            self.number(&w[7].terms)?
        };
        let gap = self.number(&w[8].terms)?;
        let most = if w[9].text == "-" {
            f64::INFINITY
        } else {
            self.number(&w[9].terms)?
        };
        let holes = self.holes(&w[5].text)?;
        let pin = line.origin + line.normal * side - anchor;
        let along = pin.dot(line.direction);
        // a hole told by the entry
        let forced = self
            .given(&format!("#{}_hole", w[5].text))
            .map(|hole| hole as i64 - 1);
        let forced = forced
            .and_then(|hole| usize::try_from(hole).ok())
            .filter(|hole| *hole < holes.len());
        let mut best: Option<(usize, f64, f64, bool)> = None;
        for (hole, length) in holes.iter().enumerate() {
            if forced.is_some_and(|forced| forced != hole) {
                continue;
            }
            let reach = base + length;
            let root = along * along - pin.dot(pin) + reach * reach;
            if root < 0.0 {
                continue;
            }
            for sign in [-1.0, 1.0] {
                let distance = -along + sign * root.sqrt();
                let offset = reference - distance;
                let fits = offset >= least - 1e-9 && offset <= most + 1e-9;
                let penalty = (offset - gap).abs();
                let better = best.is_none_or(|(_, _, than, fitted)| {
                    (fits && !fitted) || (fits == fitted && penalty < than)
                });
                if better {
                    best = Some((hole, distance, penalty, fits));
                }
            }
        }
        let (hole, chosen) = if let Some((hole, distance, _, fits)) = best {
            if !fits && forced.is_none() {
                self.warn(&format!(
                    "no hole of \"{}\" puts the {new} {} m from the {}, the nearest gives {} m",
                    part.name,
                    range_of(least, most),
                    w[6].text,
                    text_of(reference - distance)
                ));
            }
            (hole, distance)
        } else {
            let what = self.described(&w[5].text);
            self.warn(&format!(
                "{what} can't make the chain from the {} reach the {line_name}",
                w[2].text
            ));
            (holes.len() - 1, reference - gap)
        };
        self.set_station(line_name, new, chosen);
        self.set_value(format!("{new}.hole"), hole as f64);
        self.set_value(format!("{new}.gap"), reference - chosen);
        Ok(())
    }

    /// A place on a line moved between the nearest two of the marks of a part.
    pub(super) fn snap(&mut self, w: &[Word]) -> Done {
        let (line, name) = (w[0].text.as_str(), w[1].text.as_str());
        self.axis(line)?;
        let Some(at) = self
            .lines
            .get(line)
            .and_then(|line| line.stations.get(name))
            .copied()
        else {
            return self.fail(&format!("line \"{line}\" has no station \"{name}\""));
        };
        let holder = self.part(&w[2].text)?;
        let marks = marks_of(holder, &w[3].text);
        let middles: Vec<f64> = marks.windows(2).map(|pair| 0.5 * (pair[0] + pair[1])).collect();
        let Some(first) = middles.first() else {
            return self.fail(&format!(
                "part \"{}\" has fewer than two \"{}_N\" points",
                holder.name, w[3].text
            ));
        };
        let (mut pair, mut best) = (0, *first);
        for (index, middle) in middles.iter().enumerate() {
            if (middle - at).abs() < (best - at).abs() {
                (pair, best) = (index, *middle);
            }
        }
        let shift = best - at;
        if shift.abs() > 0.03 {
            self.warn(&format!(
                "the {} on the {} is {} m from the nearest pair of {} points of \"{}\"",
                w[1].text,
                w[0].text,
                text_of(shift),
                w[3].text,
                holder.name
            ));
        }
        self.set_value(format!("{}.pair", w[1].text), pair as f64 + 1.0);
        self.set_value(format!("{}.snap", w[1].text), shift);
        self.set_station(&w[0].text, &w[1].text, best);
        Ok(())
    }

    /// The cord tied to a band on the strut in place of the clamp of the messenger, when the entry wants it: the eye of the band.
    fn cord_band(&mut self) -> Option<Flat> {
        let name = self.input.overrides.get("#cord_band")?;
        let back = self.given("#cord_band_at")?;
        let strut = self.lines.get("strut")?;
        let (axis, clamp) = (strut.axis, *strut.stations.get("head_clamp")?);
        let Some(band) = self.catalogue.parts.get(name) else {
            self.warn(&format!("cord band \"{name}\" isn't in the catalogue"));
            return None;
        };
        let at = axis.at(clamp - back);
        let eye = band.points.get("eye");
        let rest = if eye.is_some() { "+z" } else { "-z" };
        self.put(place(
            "cord_band",
            &band.name,
            at,
            axis.normal * -1.0,
            Flat::rest(rest),
        ));
        Some(at - axis.normal * eye.map_or(band.eye, |eye| eye[1]))
    }

    /// A part drawn out between two points.
    pub(super) fn stretch(&mut self, w: &[Word]) -> Done {
        let (role, optional) = (w[0].text.as_str(), w[0].optional);
        let from = self.point(&w[1])?;
        let mut to = self.point(&w[2])?;
        let there = self.has_role(role);
        if role == "cord" && (!optional || there) {
            to = self.cord_band().unwrap_or(to);
        }
        let span = (to - from).length();
        self.set_value(format!("{role}.span"), span);
        if optional && !there {
            return Ok(());
        }
        let part = self.part(role)?;
        let mut placed = place(role, &part.name, from, (to - from).unit(), Flat::rest(&w[3].text));
        stretch(&mut placed, part, &w[3].text, span);
        self.put(placed);
        Ok(())
    }

    /// Two of a part from a point to both sides of another along the track: a cord like a V.
    pub(super) fn vee(&mut self, w: &[Word]) -> Done {
        let (role, optional) = (w[0].text.as_str(), w[0].optional);
        let from = self.point(&w[1])?;
        let to = self.point(&w[2])?;
        let there = self.has_role(role);
        let rest = w[4].text.as_str();
        if role == "cord"
            && (!optional || there)
            && let Some(to) = self.cord_band()
        {
            let part = self.part(role)?;
            let span = (to - from).length();
            self.set_value(format!("{role}.span"), span);
            let mut placed = place(role, &part.name, from, (to - from).unit(), Flat::rest(rest));
            stretch(&mut placed, part, rest, span);
            self.put(placed);
            return Ok(());
        }
        let spread = self.number(&w[3].terms)?;
        let leg = (spread * spread + (to - from).dot(to - from)).sqrt();
        self.set_value(format!("{role}.span"), leg);
        if optional && !there {
            return Ok(());
        }
        let part = self.part(role)?;
        for side in [-1.0, 1.0] {
            let along = [side * spread / leg, (to.y - from.y) / leg, (to.z - from.z) / leg];
            let role = if side < 0.0 {
                role.to_owned()
            } else {
                format!("{role}_2")
            };
            let mut placed = super::arms::place_3d(&role, &part.name, from, along, rest);
            stretch(&mut placed, part, rest, leg);
            self.put(placed);
        }
        Ok(())
    }
}

/// How far the points `name_1`, `name_2`... of a part are from its zero towards the track, in order.
pub(super) fn marks_of(part: &Part, name: &str) -> Vec<f64> {
    let at = |index| part.points.get(&format!("{name}_{index}")).map(|at| -at[0]);
    let mut marks: Vec<f64> = (1..).map_while(at).collect();
    marks.sort_by(f64::total_cmp);
    marks
}
