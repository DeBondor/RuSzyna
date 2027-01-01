// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The brackets of one pole. Each is solved by itself first, for the heights of its mounts, and then with what they have in common:
//! the pole, the consoles of brackets set apart, and the mounts for both sides.

use rsz_core::glam::DVec3;
use rsz_core::math::atan2;

use super::super::cantilever::{Placed, Side, Solved, share_consoles, share_umbrella};
use super::super::entry::Condition;
use super::super::look::Detail;
use super::super::scene::Catenary;
use super::super::solid::{Builder, Material, Shape};
use super::cords::Cords;
use super::job::{Job, Points};
use super::{Asked, Fitted, ScenePart, Stock, skins, swing, wreck};

/// A messenger another bracket holds is this one's too when it isn't farther over its own, metres.
const SAME_HEIGHT: f64 = 0.15;

/// One of the brackets.
struct Member {
    index: usize,
    points: Points,
    side: Side,
    /// On which side of the pole, as the first one or the other.
    other_side: bool,
    /// From the pole to the contact wires, metres.
    reach: f64,
    /// Solved by itself. None: it can't be.
    probe: Option<Solved>,
}

/// The brackets of a pole being put together.
pub(super) struct Group<'a> {
    pub line: &'a Catenary,
    pub stock: &'a Stock,
    pub asked: &'a Asked<'a>,
}

impl Group<'_> {
    /// Those of the pole a suspension is the first one of, each with its number. None: it can't be put together.
    pub fn assemble(&self, index: usize) -> Vec<(usize, Option<Fitted>)> {
        if self.stock.first_on_pole(index) != index {
            return Vec::new();
        }
        let list = self.stock.on_pole(index);
        let pole = self.line.suspensions[index].entry.pole.as_ref();
        let pole = pole.and_then(|pole| self.stock.catalogue.poles.get(&pole.kind));
        let Some(pole) = pole.filter(|_| list.len() > 1) else {
            return list.into_iter().map(|index| (index, self.alone(index))).collect();
        };
        let mut members: Vec<Member> = Vec::with_capacity(list.len());
        let mut failed = Vec::new();
        for index in list {
            match self.member(index, members.first()) {
                Some(member) => members.push(member),
                None => failed.push((index, None)),
            }
        }
        for other_side in [false, true] {
            let spread: Vec<usize> = (0..members.len())
                .filter(|at| members[*at].other_side == other_side && members[*at].side.spread)
                .collect();
            for two in spread.as_chunks::<2>().0 {
                share(&mut members, two[0], two[1], |a, b, sides| {
                    share_consoles(pole, a, b, sides)
                });
            }
            if let Some(first) = spread.first() {
                members[*first].side.console_parts = true;
            }
        }
        let axial = [false, true].map(|other_side| {
            let mut list: Vec<usize> = (0..members.len())
                .filter(|at| members[*at].other_side == other_side && !members[*at].side.spread)
                .collect();
            list.sort_by(|a, b| members[*b].reach.total_cmp(&members[*a].reach));
            list
        });
        for (a, b) in axial[0].iter().zip(&axial[1]) {
            let catalogue = &self.stock.catalogue;
            share(&mut members, *a, *b, |a, b, sides| {
                share_umbrella(catalogue, pole, a, b, sides)
            });
        }
        if let Some(first) = members.iter_mut().find(|member| member.index == index) {
            first.side.pole = true;
        }
        let fitted = members.iter().map(|member| {
            (
                member.index,
                self.fit(member.index, &member.points, Some(&member.side), None),
            )
        });
        fitted.chain(failed).collect()
    }

    /// The places of a suspension. The messenger may be held by another one.
    fn points(&self, index: usize) -> Option<Points> {
        let held = &self.line.suspensions[index];
        let entry = &held.entry;
        let attach = entry.pole.as_ref().map(|pole| pole.at).or(entry.attach)?;
        let own = entry.rope?;
        let scheme = self.stock.catalogue.schemes.get(&(entry.card, entry.execution));
        let steady_only = scheme.is_some_and(|scheme| scheme.assembly == "aux_steady");
        let held_by_another = self.stock.chains_of(index).find_map(|(chain, place)| {
            let chain = &self.line.chains[chain];
            if chain.entry.is_second_net(&entry.head.name) {
                return None;
            }
            let rope = self
                .line
                .other_rope(chain, place + chain.offset, &entry.head.name)?;
            ((rope.y - own.y).abs() <= SAME_HEIGHT || steady_only).then_some(rope)
        });
        Some(Points {
            wire: entry.at?,
            rope: Some(held_by_another.unwrap_or(own)),
            attach,
        })
    }

    fn member(&self, index: usize, first: Option<&Member>) -> Option<Member> {
        let mut points = self.points(index)?;
        let axis = match first {
            Some(first) => self.line.suspensions[first.index].entry.pole.as_ref()?.at,
            None => points.attach,
        };
        let out = (points.wire - axis).with_y(0.0);
        let reference = first.map_or(out, |first| (first.points.wire - axis).with_y(0.0));
        points.attach = axis;
        let mut side = Side {
            pole: false,
            console_parts: false,
            ..Side::default()
        };
        if let Some(spread) = self.line.suspensions[index].entry.spread {
            self.on_console(&mut points, &mut side, spread);
        }
        let probe = self
            .job(index, &points, Some(&side), None)
            .and_then(|job| job.solve());
        Some(Member {
            index,
            points,
            side,
            other_side: out.dot(reference) < 0.0,
            reach: out.length(),
            probe,
        })
    }

    /// The plane of a bracket on a console goes through its place there, and the pole is aside of it.
    fn on_console(&self, points: &mut Points, side: &mut Side, spread: DVec3) {
        let axis = points.attach;
        let plane = spread.with_y(axis.y);
        let heading = atan2(plane.x - points.wire.x, plane.z - points.wire.z);
        let frame = super::Frame::turned(points.wire, heading);
        points.attach = plane;
        side.spread = true;
        side.console_x = (axis - plane).dot(frame.along());
    }

    fn job<'j>(
        &'j self,
        index: usize,
        points: &Points,
        side: Option<&Side>,
        upper: Option<DVec3>,
    ) -> Option<Job<'j>> {
        Job::new(self.line, self.stock, index, points, side, upper)
    }

    fn alone(&self, index: usize) -> Option<Fitted> {
        let entry = &self.line.suspensions[index].entry;
        let mut points = self.points(index)?;
        let mut upper = None;
        if !entry.pull_from.is_empty() && entry.pole.is_none() {
            (points.attach, upper) = self.pull_start(index)?;
        }
        if let Some(spread) = entry.spread {
            let mut side = Side::default();
            self.on_console(&mut points, &mut side, spread);
            return self.fit(index, &points, Some(&side), None);
        }
        self.fit(index, &points, None, upper)
    }

    /// Where the ropes of a pull-off begin which goes on from that of the next track: the lower one, or the only one, and the upper.
    fn pull_start(&self, index: usize) -> Option<(DVec3, Option<DVec3>)> {
        let held = &self.line.suspensions[index];
        let before = &self.line.suspension(held.file, &held.entry.pull_from)?.entry;
        let (wire, rope) = (before.at?, before.rope?);
        let rope = rope + DVec3::Y * self.stock.pass_lift().unwrap_or(0.0);
        let schemes = &self.stock.catalogue.schemes;
        let scheme = schemes.get(&(held.entry.card, held.entry.execution))?;
        if !scheme.upper_mounted {
            return Some((rope, None));
        }
        // the lower one goes on from the holder of the arms there
        let arms = schemes
            .get(&(before.card, before.execution))
            .and_then(|scheme| scheme.roles.get("arms"));
        let holder = arms.and_then(|arms| self.stock.catalogue.parts.get(arms)?.points.get("holder"));
        let start = before.pole.as_ref().map(|pole| pole.at).or(before.attach)?;
        let toward = (start - wire).with_y(0.0);
        Some(match holder.filter(|_| toward.length() >= 0.1) {
            Some([out, up]) => (wire + toward.normalize() * *out + DVec3::Y * *up, Some(rope)),
            None => (rope, None),
        })
    }

    /// The state of a suspension: its own, or the worst one of its chains.
    fn condition(&self, index: usize) -> Condition {
        let own = self.line.suspensions[index].entry.condition;
        own.unwrap_or_else(|| {
            let chains = self
                .stock
                .chains_of(index)
                .map(|(chain, _)| self.line.chains[chain].entry.condition);
            chains
                .max_by_key(|condition| *condition as u8)
                .unwrap_or_default()
        })
    }

    fn fit(
        &self,
        index: usize,
        points: &Points,
        side: Option<&Side>,
        upper: Option<DVec3>,
    ) -> Option<Fitted> {
        let job = self.job(index, points, side, upper)?;
        let mut solved = job.solve()?;
        let condition = self.condition(index);
        let loose = wreck::take_down(&mut solved, &self.stock.catalogue, job.entry, condition);
        swing::swing(
            &job,
            &mut solved,
            self.asked.temperature,
            loose,
            condition == Condition::Whole,
        );
        swing::turn_clamps(&job, &mut solved);
        Some(self.draw(&job, &solved, condition))
    }

    fn draw(&self, job: &Job<'_>, solved: &Solved, condition: Condition) -> Fitted {
        let entry = job.entry;
        let mut fitted = Fitted::default();
        let own_model = |placed: &Placed| match placed.model.as_str() {
            "" => format!("{}{}", self.stock.catalogue.models, placed.part),
            model => model.to_owned(),
        };
        let tied = matches!(condition, Condition::Construction | Condition::MessengerOnly);
        let cords = Cords::new(job, solved, self.asked.shape, tied);
        for placed in &solved.parts {
            if cords.part(placed).is_some() {
                continue;
            }
            if placed.role == "sign_bar" {
                fitted.shapes.extend(sign_bar(job, placed, self.asked.origin));
                continue;
            }
            let mut part = ScenePart {
                model: own_model(placed),
                skin: skins::of_part(job, placed),
                at: job.frame.place(placed),
            };
            if placed.role == "foundation" && !part.skin.is_empty() {
                // a cast one stands as high as its entry says
                part.model = skins::variant(&part.model, entry.foundation[0], true);
                part.at.w_axis.y += entry.foundation_lift;
            }
            fitted.pole |= placed.role == "pole";
            fitted.parts.push(part);
        }
        let state = self.line.suspensions[job.index].chain;
        let state = state.map_or(0, |(chain, _)| self.line.chains[chain].entry.state);
        let (shapes, clamps) = cords.draw(self.asked.origin, self.asked.detail);
        fitted.shapes.extend(shapes);
        fitted.parts.extend(clamps.iter().map(|placed| ScenePart {
            model: own_model(placed),
            skin: skins::of_cords(state).to_owned(),
            at: job.frame.place(placed),
        }));
        fitted
    }
}

/// Lets two of them share what they can, when both could be solved.
fn share(members: &mut [Member], a: usize, b: usize, how: impl FnOnce(&Solved, &Solved, [&mut Side; 2])) {
    let Ok([a, b]) = members.get_disjoint_mut([a, b]) else {
        return;
    };
    if let (Some(one), Some(other)) = (&a.probe, &b.probe) {
        how(one, other, [&mut a.side, &mut b.side]);
    }
}

/// The flat bar a sign is held by; on a rod it ends in a hook over that.
fn sign_bar(job: &Job<'_>, bar: &Placed, origin: DVec3) -> Vec<Shape> {
    const HALF: f64 = 0.010;
    const THICK: f64 = 0.001;
    const TAIL: f64 = 0.025;
    const STEPS: u32 = 5;
    let column = |axis: usize| DVec3::new(bar.rotation[axis], bar.rotation[3 + axis], bar.rotation[6 + axis]);
    let (flat, inward, up) = (column(0) * HALF, column(1), column(2));
    let from = DVec3::from_array(bar.position);
    let [radius, slant, length] = bar.scale;
    let mut cuts = vec![(from, -inward, flat)];
    if radius <= 0.0 {
        cuts.push((from + up * length, -inward, flat));
    } else {
        let rod = from + up * length + inward * radius;
        let slanted = flat + up * (HALF * slant);
        cuts.push((rod - inward * radius - up * 0.03, -inward, flat));
        cuts.extend((0..=STEPS).map(|step| {
            let angle = std::f64::consts::PI * f64::from(step) / f64::from(STEPS);
            let out = -inward * rsz_core::math::cos(angle) + up * rsz_core::math::sin(angle);
            (rod + out * radius, out, slanted)
        }));
        cuts.push((rod + inward * radius - up * TAIL, inward, slanted));
    }
    let way = |at: DVec3| job.frame.to_scene(at) - job.frame.to_scene(DVec3::ZERO);
    let mut builder = Builder::new(origin);
    for two in cuts.windows(2) {
        let ends = [two[0].0, two[1].0].map(|at| job.frame.to_scene(at));
        let half = [&two[0], &two[1]].map(|(_, out, side)| [way(*side), way(*out * THICK)]);
        builder.post(Material::steel_rope(&job.entry.skin), ends, half);
    }
    builder.finish()
}

/// Nothing farther than this is put together of parts: their models vanish there, and [`Catenary::bracket`] draws the line.
pub(super) fn is_near(detail: Detail) -> bool {
    detail != Detail::Far
}
