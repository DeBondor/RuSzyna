// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! The steps which put steady arms: on a holder under the tube, on ropes, and their cords.

use std::f64::consts::PI;

use rsz_core::math::{atan2, cos, sin};

use super::Placed;
use super::build::{Builder, Done, text_of};
use super::catalog::Part;
use super::plane::{Flat, about_x, beside, columns, cross, place, turn_back};
use super::steps::Word;

/// A part in any direction of space: its axis at rest along `direction`, its X along the track as far as it goes.
pub(super) fn place_3d(role: &str, part: &str, origin: Flat, direction: [f64; 3], rest: &str) -> Placed {
    let main = if rest.starts_with('-') {
        direction.map(|value| -value)
    } else {
        direction
    };
    let x = beside(main);
    let mut placed = Placed::new(role, part, [0.0, origin.y, origin.z]);
    placed.rotation = if rest.ends_with('z') {
        columns(x, cross(main, x), main)
    } else {
        columns(x, main, cross(x, main))
    };
    placed
}

/// A copysign which leaves the sign of a zero alone.
fn signed(value: f64, like: f64) -> f64 {
    if like < 0.0 { -value } else { value }
}

impl<'a> Builder<'a> {
    /// A set of arms with its zero on the wire. `flip` puts it away from the pole, `tilt` (degrees) lifts the end it hangs by.
    fn put_arm_set(&mut self, role: &str, set: &'a Part, flip: bool, tilt: f64) {
        let side = if flip { -1.0 } else { 1.0 };
        let angle = side * tilt * PI / 180.0;
        let (c, s) = (cos(angle), sin(angle));
        let wire = self.wire();
        let turn = |placed: &mut Placed| {
            if flip {
                turn_back(placed);
            }
            if angle != 0.0 {
                let at = Flat::new(placed.position[1], placed.position[2]) - wire;
                placed.position[1] = wire.y + at.y * c - at.z * s;
                placed.position[2] = wire.z + at.y * s + at.z * c;
                placed.rotation = about_x(&placed.rotation, c, s);
            }
        };
        if set.members.is_empty() {
            let mut placed = place(role, &set.name, wire, Flat::TO_SUPPORT, Flat::TO_SUPPORT);
            turn(&mut placed);
            return self.put(placed);
        }
        let spread = self.given("#arms_spread").unwrap_or(0.0);
        for (index, member) in set.members.iter().enumerate() {
            let [x, y, z] = member.position;
            let x = if spread > 0.0 && x.abs() > 1e-6 {
                signed(spread, x)
            } else {
                x
            };
            let at = [side * x, wire.y + side * y, wire.z + z];
            let mut placed = Placed::new(&format!("{role}.{}", index + 1), &member.part, at);
            let yaw = member.yaw * PI / 180.0;
            let (c, s) = (cos(yaw), sin(yaw));
            placed.rotation = [c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0];
            turn(&mut placed);
            self.put(placed);
        }
    }

    /// Arms hung on a rope point at the eye the rope comes from.
    fn tilt_hung_arms(&mut self, from: Flat) -> Done {
        let Some((role, flip)) = self.hung.filter(|(role, _)| self.has_role(role)) else {
            return Ok(());
        };
        let set = self.part(role)?;
        let Some(holder) = set.points.get("holder").filter(|at| at[0] > 1e-3) else {
            return Ok(());
        };
        let wire = self.wire();
        let across = if flip { wire.y - from.y } else { from.y - wire.y };
        if across > 1e-3 {
            let target = atan2(from.z - wire.z, across);
            let tilt = (target - atan2(holder[1], holder[0])) * 180.0 / PI;
            self.set_value("arms.tilt".to_owned(), tilt);
            if tilt.abs() > 0.01 {
                self.put_arm_set(role, set, flip, tilt);
            }
        }
        Ok(())
    }

    /// The arms already there which have a point, and where that is.
    fn arms_with(&self, point: &str, only_arms: bool) -> Vec<(Placed, [f64; 3])> {
        let arms = self
            .out
            .parts
            .iter()
            .filter(|placed| placed.role.starts_with("arms"));
        arms.filter_map(|placed| {
            let part = self.catalogue.parts.get(&placed.part)?;
            let [y, z] = *part
                .points
                .get(point)
                .filter(|_| !only_arms || part.kind == "arms")?;
            let x = part.points_x.get(point).copied().unwrap_or(0.0);
            Some((placed.clone(), placed.point([x, y, z])))
        })
        .collect()
    }

    /// A cord between two points of space; `turned` lays its flat side upright.
    fn put_cord(&mut self, role: &str, cord: &Part, from: [f64; 3], to: [f64; 3], turned: bool) {
        let d: [f64; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
        let span = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if span < 1e-6 {
            return;
        }
        let d = d.map(|value| value / span);
        let x = beside(d);
        let y = cross(d, x);
        let mut placed = Placed::new(role, &cord.name, from);
        placed.rotation = if turned {
            columns(y, x.map(|value| -value), d)
        } else {
            columns(x, y, d)
        };
        if cord.length > 1e-6 {
            placed.scale[2] = span / cord.length;
        }
        placed.scale[0] *= cord.girth;
        placed.scale[1] *= cord.girth;
        self.set_value(format!("{role}.span"), span);
        self.put(placed);
    }

    /// Ropes from a point to the eye of each arm.
    pub(super) fn arm_ropes(&mut self, w: &[Word]) -> Done {
        let rope = w[0].text.as_str();
        if !self.has_role(rope) {
            return Ok(());
        }
        let cord = self.part(rope)?;
        let from = self.point(&w[1])?;
        self.tilt_hung_arms(from)?;
        for (index, (_, to)) in self.arms_with("holder", true).into_iter().enumerate() {
            let role = if index == 0 {
                rope.to_owned()
            } else {
                format!("{rope}.{}", index + 1)
            };
            self.put_cord(&role, cord, [0.0, from.y, from.z], to, true);
        }
        Ok(())
    }

    /// A clamp on each arm and a cord from it to the messenger; of a single arm two, like a V.
    pub(super) fn arm_cords(&mut self, w: &[Word]) -> Done {
        let (cord_role, clamp_role) = (w[0].text.as_str(), w[1].text.as_str());
        if !self.has_role(cord_role) || !self.has_role(clamp_role) {
            return Ok(());
        }
        let (cord, clamp) = (self.part(cord_role)?, self.part(clamp_role)?);
        let to = self.point(&w[2])?;
        let spread = self.number(&w[3].terms)?;
        let arms = self.arms_with("cord_nom", false);
        let alone = arms.len() == 1;
        for (index, (arm, at)) in arms.into_iter().enumerate() {
            let number = index + 1;
            let mut held = Placed::new(&format!("{clamp_role}.{number}"), &clamp.name, at);
            held.rotation = arm.rotation;
            let eye = held.point([0.0, 0.0, clamp.eye]);
            self.put(held);
            let role = format!("{cord_role}.{number}");
            if alone {
                self.put_cord(&role, cord, eye, [-spread, to.y, to.z], false);
                self.put_cord(&format!("{role}_2"), cord, eye, [spread, to.y, to.z], false);
            } else {
                let x = if eye[0] < 0.0 { -spread } else { spread };
                self.put_cord(&role, cord, eye, [x, to.y, to.z], false);
            }
        }
        Ok(())
    }

    /// Where a set is held.
    fn holder_of(&mut self, set: &Part) -> Done<Flat> {
        match set.points.get("holder") {
            Some(at) => Ok((*at).into()),
            None => self.fail(&format!("part \"{}\" has no \"holder\" point", set.name)),
        }
    }

    /// A set of arms without a holder on the tube: it hangs on a rope.
    pub(super) fn set_arms(&mut self, w: &'a [Word]) -> Done {
        let role = w[0].text.as_str();
        if !self.has_role(role) {
            return Ok(());
        }
        let set = self.part(role)?;
        let flip = self.point(&w[1])?.y < 0.0;
        let holder = self.holder_of(set)?;
        self.put_arm_set(role, set, flip, 0.0);
        let side = if flip { -1.0 } else { 1.0 };
        let at = self.wire() + Flat::new(side * holder.y, holder.z);
        self.set_point(&format!("{role}_holder"), at);
        self.hung = Some((role, flip));
        Ok(())
    }

    /// The head of a holder with its eye at a point.
    fn put_arm_head(&mut self, role: &str, head: Option<&Part>, at: Flat, flip: bool) {
        let Some(head) = head else { return };
        let mut placed = place(role, &head.name, at, Flat::TO_SUPPORT, Flat::TO_SUPPORT);
        if flip {
            turn_back(&mut placed);
        }
        self.put(placed);
    }

    /// The hole of a holder nearest to where the arms hang.
    fn nearest_hole(&mut self, holder: &Part, drop: f64, role: &str) -> f64 {
        let holes = (1..20).map_while(|hole| Some((hole, holder.points.get(&format!("hole_{hole}"))?[1])));
        let best = holes.reduce(|best, hole| {
            if (drop + hole.1).abs() < (drop + best.1).abs() {
                hole
            } else {
                best
            }
        });
        let (hole, height) = best.unwrap_or_default();
        if (drop + height).abs() > 0.01 {
            self.warn(&format!(
                "no hole of arm holder \"{}\" fits the arms, hole_{hole} is {} m off their hanging point",
                holder.name,
                text_of(drop + height)
            ));
        }
        self.set_value(format!("{role}.hole"), f64::from(hole));
        height
    }

    /// A set of arms under a tube: the holder stands on the tube over the place where the set hangs.
    pub(super) fn hang_arms(&mut self, w: &[Word]) -> Done {
        let role = w[0].text.as_str();
        if !self.has_role(role) {
            return Ok(());
        }
        let set = self.part(role)?;
        let holder = self.part(&w[1].text)?;
        let head_role = w[2].text.as_str();
        let head = if self.has_role(head_role) {
            Some(self.part(head_role)?)
        } else {
            None
        };
        let tube_role = w[3].text.as_str();
        let tube = self.axis(tube_role)?;
        let flip = self.point(&w[4])?.y < 0.0;
        let side = if flip { -1.0 } else { 1.0 };
        let hold = self.holder_of(set)?;
        let wire = self.wire();
        let hang = Flat::new(wire.y + side * hold.y, wire.z + hold.z);
        let of = |part: &Part, name: &str| part.points.get(name).copied();
        // the eye in the head goes before the zero of the holder
        let offset = head
            .and_then(|head| of(head, "eye"))
            .map_or(0.0, |eye| -side * eye[0]);
        let holder_y = hang.y + offset;
        if tube.direction.y.abs() < 1e-6 {
            return self.fail(&format!(
                "line \"{tube_role}\" is vertical, the arm holder can't be placed"
            ));
        }
        let tube_part = if self.has_role(tube_role) {
            Some(self.part(tube_role)?)
        } else {
            None
        };
        let radius = tube_part.map_or(0.019, |part| part.radius);
        // the holder sits on the tube and leans with it
        let along_tube = if tube.direction.y < 0.0 {
            tube.direction * -1.0
        } else {
            tube.direction
        };
        let up = Flat::new(-along_tube.z, along_tube.y);
        let adjustable = of(holder, "slide_min").is_some() || of(holder, "hole_1").is_some();
        let fixed = of(holder, "eye").filter(|_| !adjustable);
        let along = match fixed.filter(|_| up.y.abs() > 1e-9) {
            Some(eye) => {
                (holder_y - tube.origin.y + up.y * radius - along_tube.y * side * eye[0] - up.y * eye[1])
                    / tube.direction.y
            }
            None => (holder_y - tube.origin.y) / tube.direction.y,
        };
        let axis = tube.at(along);
        let zero = Flat::new(axis.y - up.y * radius, axis.z - up.z * radius);
        self.put_arm_set(role, set, flip, 0.0);
        let drop = match fixed {
            Some(eye) => zero.z + up.z * eye[1] - eye[1] - hang.z,
            None => zero.z - hang.z,
        };
        if let (Some(least), Some(most)) = (of(holder, "slide_min"), of(holder, "slide_max")) {
            let (low, high) = (-least[1], -most[1]);
            if drop < low - 1e-3 || drop > high + 1e-3 {
                self.warn(&format!(
                    "arm holder \"{}\" would need {} m between the tube and the arms, its range is {}-{} m",
                    holder.name,
                    text_of(drop),
                    text_of(low),
                    text_of(high)
                ));
            }
            self.set_value(format!("{role}.slide"), drop);
            self.put_arm_head(head_role, head, Flat::new(holder_y, hang.z), flip);
        } else if of(holder, "hole_1").is_some() {
            let height = self.nearest_hole(holder, drop, role);
            self.put_arm_head(head_role, head, Flat::new(holder_y, zero.z + height), flip);
        } else if let Some(eye) = of(holder, "eye").filter(|eye| (drop + eye[1]).abs() > 0.01) {
            self.warn(&format!(
                "arm holder \"{}\" holds the arms {} m off their hanging point",
                holder.name,
                text_of(drop + eye[1])
            ));
        }
        let mut placed = place(&w[1].text, &holder.name, zero, along_tube, Flat::TO_SUPPORT);
        if flip {
            turn_back(&mut placed);
        }
        self.put(placed);
        if let Some(part) = tube_part.filter(|part| along < 0.0 || along > part.length) {
            let off = if along < 0.0 { -along } else { along - part.length };
            self.warn(&format!(
                "arm holder \"{}\" falls {} m off the {tube_role} tube",
                holder.name,
                text_of(off)
            ));
        }
        Ok(())
    }
}
