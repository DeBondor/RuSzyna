// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The cords of a bracket, which are made in code: each with its thimbles, and those which go up to the messenger tied to where it
//! hangs in the spans beside the bracket.

use rsz_core::glam::DVec3;
use rsz_core::math::hypot;

use super::super::cantilever::{Part, Placed, Solved};
use super::super::look::Detail;
use super::super::shape::WireShape;
use super::super::solid::{Builder, Material, Shape, Substance, Wear};
use super::super::span::{Element, along, plan};
use super::ends::{End, PASS_CLAMP, Style, on_messenger, thimble};
use super::job::Job;

/// The clamps of droppers by the section of the messenger, square millimetres.
const ROPE_CLAMPS: [(f64, &str); 6] = [
    (25.0, "5440-02"),
    (35.0, "5440-03"),
    (95.0, "5440-06"),
    (120.0, "5440-07"),
    (150.0, "5440-08"),
    (185.0, "5440-09"),
];
/// The eye of such a clamp under the messenger, where its model doesn't tell.
const CLAMP_EYE: DVec3 = DVec3::new(0.0, 0.0, -0.0285);

/// The axis a part is stretched along: Y or Z.
pub(super) fn stretched(placed: &Placed) -> usize {
    let [x, y, z] = placed.scale;
    if (y - x).abs() > 1e-9 && (z - x).abs() < 1e-9 {
        1
    } else {
        2
    }
}

/// The ends of a part which is stretched between two points.
pub(super) fn ends_of(placed: &Placed, length: f64) -> [DVec3; 2] {
    let axis = stretched(placed);
    let length = placed.scale[axis] * if length > 1e-6 { length } else { 1.0 };
    let from = DVec3::from_array(placed.position);
    let r = &placed.rotation;
    [
        from,
        from + DVec3::new(r[axis], r[3 + axis], r[6 + axis]) * length,
    ]
}

/// A cord to the messenger: one from an eye up to it, or one from it through the thimble in the eye and back up.
struct Hung {
    /// The eye it hangs to.
    eye: DVec3,
    /// The messenger in the plane of the bracket.
    messenger: DVec3,
    /// The messenger at the clamps.
    tops: Vec<DVec3>,
    rope: f64,
    clamp: &'static str,
    /// The eye of the clamp in its model.
    clamp_eye: DVec3,
}

impl Hung {
    /// The way of the messenger at a clamp.
    fn way(&self, which: usize) -> DVec3 {
        let other = if which == 0 && self.tops.len() > 1 {
            DVec3::NEG_X
        } else {
            DVec3::X
        };
        (self.tops[which] - self.messenger)
            .try_normalize()
            .unwrap_or(other)
    }

    /// Puts a clamp on the messenger, turned about it so that its eye looks where the cord goes. The middle of that eye.
    fn clamp(&self, which: usize, fittings: &mut Vec<Placed>) -> DVec3 {
        let (top, way) = (self.tops[which], self.way(which));
        let down = -(DVec3::Z - way * way.z).normalize_or(DVec3::Z);
        let across = (self.eye - top) - way * (self.eye - top).dot(way);
        let toward = if across.length() > 1e-6 {
            across.normalize()
        } else {
            down
        };
        let side = way.cross(toward);
        let eye = self.clamp_eye;
        let reach = hypot(eye.y, eye.z);
        let (dy, dz) = (eye.y / reach, eye.z / reach);
        let (y, z) = (toward * dy - side * dz, toward * dz + side * dy);
        let mut placed = Placed::new("cord_fitting", self.clamp, top.to_array());
        placed.rotation = [way.x, y.x, z.x, way.y, y.y, z.y, way.z, y.z, z.z];
        fittings.push(placed);
        top + way * eye.x + y * eye.y + z * eye.z
    }

    fn path(&self, fittings: &mut Vec<Placed>) -> Vec<DVec3> {
        let style = Style::of(self.rope, false);
        let upper = |which: usize, fittings: &mut Vec<Placed>| {
            let eye = self.clamp(which, fittings);
            let end = End::at(eye, self.eye - eye).beside(self.way(which));
            (eye, end)
        };
        if self.tops.len() == 1 {
            let (eye, end) = upper(0, fittings);
            let mut path = thimble(&End::at(self.eye, eye - self.eye), self.rope, &style, fittings);
            path.extend(thimble(&end, self.rope, &style, fittings).into_iter().rev());
            return path;
        }
        let (first, end) = upper(0, fittings);
        let mut path = thimble(&end, self.rope, &style, fittings);
        let (second, end) = upper(1, fittings);
        let last = thimble(&end, self.rope, &style, fittings);
        // the thimble below is across both of them, and they part over its crimp
        let mut below = End::at(self.eye, (first + second) * 0.5 - self.eye);
        let span = second - first;
        let pin = span - below.into * span.dot(below.into);
        if pin.length() > 1e-6 {
            below = below.beside(below.into.cross(pin));
        }
        let round = thimble(&below, self.rope, &style, fittings);
        path.push(round[round.len() - 2] - below.side * (2.0 * self.rope * 1.05));
        path.extend(&round[1..round.len() - 1]);
        path.extend(last.into_iter().rev());
        path
    }
}

/// The cords of one bracket being made.
pub(super) struct Cords<'a> {
    pub job: &'a Job<'a>,
    pub solved: &'a Solved,
    /// How the wires hang in the spans beside it.
    pub shape: &'a WireShape,
    /// The bracket isn't ready: its steady tube is tied up.
    pub tied: bool,
    /// Where the cords end and which way they go from there.
    ends: Vec<[DVec3; 2]>,
    /// The eyes which have a thimble already.
    taken: Vec<DVec3>,
    fittings: Vec<Placed>,
}

fn lies_on(at: DVec3, messenger: DVec3) -> bool {
    hypot(at.y - messenger.y, at.z - messenger.z) < 0.02
}

impl<'a> Cords<'a> {
    pub fn new(job: &'a Job<'a>, solved: &'a Solved, shape: &'a WireShape, tied: bool) -> Self {
        let mut cords = Self {
            job,
            solved,
            shape,
            tied,
            ends: Vec::new(),
            taken: Vec::new(),
            fittings: Vec::new(),
        };
        for placed in &solved.parts {
            let Some(part) = cords.part(placed) else { continue };
            let [from, to] = ends_of(placed, part.length);
            if let Some(way) = (to - from).try_normalize() {
                cords.ends.extend([[from, way], [to, -way]]);
            }
        }
        cords
    }

    /// The part of a cord which is made in code. Only those of a bracket in a chain are: the wires of that say how they look.
    pub fn part(&self, placed: &Placed) -> Option<&'a Part> {
        self.job.line.suspensions[self.job.index].chain?;
        self.job
            .stock
            .catalogue
            .parts
            .get(&placed.part)
            .filter(|part| part.solid > 0.0)
    }

    /// Another cord goes on from an end of one.
    fn goes_on(&self, at: DVec3, into: DVec3) -> bool {
        self.ends
            .iter()
            .any(|[other, way]| other.distance(at) < 0.02 && way.dot(into) < 0.0)
    }

    /// The shapes of the cords against an origin, and their thimbles and clamps.
    pub fn draw(mut self, origin: DVec3, detail: Detail) -> (Vec<Shape>, Vec<Placed>) {
        let line = self.job.line;
        let state = line.suspensions[self.job.index]
            .chain
            .map_or(0, |(chain, _)| line.chains[chain].entry.state);
        let copper = Material::Wire(Substance::Copper, Wear::of(state));
        let steel = Material::steel_rope(&self.job.entry.skin);
        let mut builder = Builder::new(origin);
        let parts = &self.solved.parts;
        let near = detail == Detail::Near;
        let mut done = vec![false; parts.len()];
        let mut put = |path: &[DVec3], rope: f64, of_steel: bool| {
            let path: Vec<DVec3> = path.iter().map(|at| self.job.frame.to_scene(*at)).collect();
            builder.rope(
                if of_steel { steel } else { copper },
                &path,
                rope,
                if near { 6 } else { 3 },
            );
        };
        if near {
            for (index, hung, partner) in self.hung() {
                put(&hung.path(&mut self.fittings), hung.rope, false);
                done[index] = true;
                partner.into_iter().for_each(|partner| done[partner] = true);
            }
        }
        for (placed, done) in parts.iter().zip(done) {
            let Some(part) = self.part(placed).filter(|_| !done) else {
                continue;
            };
            let ends = ends_of(placed, part.length);
            let path = if near {
                self.path(&placed.role, part, ends)
            } else {
                ends.to_vec()
            };
            put(&path, part.solid, part.steel);
        }
        (builder.finish(), self.fittings)
    }

    /// The cords which go up to the messenger: the number of one, and of the other half of it.
    fn hung(&self) -> Vec<(usize, Hung, Option<usize>)> {
        let parts = &self.solved.parts;
        let named = |role: &str| parts.iter().position(|placed| placed.role == role);
        let messenger = DVec3::new(0.0, self.job.messenger.y, self.job.messenger.z);
        let mut found = Vec::new();
        for (index, placed) in parts.iter().enumerate() {
            let role = placed.role.as_str();
            let pair = role.strip_suffix("_2").and_then(named);
            let single = !role.ends_with("_2")
                && role.starts_with("arms_cord")
                && !role.starts_with("arms_cord_clamp")
                && named(&format!("{role}_2")).is_none();
            let Some(part) = self
                .part(placed)
                .filter(|part| !part.steel && (single || pair.is_some()))
            else {
                continue;
            };
            let [eye, top] = ends_of(&parts[pair.unwrap_or(index)], part.length);
            let mut hung = Hung {
                eye,
                messenger,
                tops: vec![top],
                rope: part.solid,
                clamp: self.rope_clamp(),
                clamp_eye: CLAMP_EYE,
            };
            if pair.is_some() {
                let [other_eye, other] = ends_of(placed, part.length);
                if other_eye.distance(eye) > 0.01 || !lies_on(other, messenger) {
                    continue;
                }
                hung.messenger.x = 0.5 * (top.x + other.x);
                hung.tops.push(other);
            }
            if !lies_on(top, messenger) {
                continue;
            }
            // the axes of a model in the file are X the other way, Y up
            let eye = self
                .job
                .stock
                .marks(hung.clamp)
                .and_then(|marks| marks.get("eye"));
            let eye = eye
                .map(|at| DVec3::new(-at.x, at.z, at.y))
                .filter(|at| hypot(at.y, at.z) > 1e-3);
            hung.clamp_eye = eye.unwrap_or(CLAMP_EYE);
            self.tie_to_spans(&mut hung);
            found.push((index, hung, pair));
        }
        found
    }

    fn rope_clamp(&self) -> &'static str {
        let line = self.job.line;
        let chain = line.suspensions[self.job.index].chain;
        let kind = chain.and_then(|(chain, _)| line.line_type(&line.chains[chain].entry));
        let area = kind.map_or(0.0, |kind| kind.messenger.area * 1e6);
        let area = if area > 0.0 { area } else { 120.0 };
        let away = |of: f64| (of - area).abs();
        ROPE_CLAMPS
            .into_iter()
            .reduce(|best, one| if away(one.0) < away(best.0) { one } else { best })
            .map_or("", |(_, name)| name)
    }

    /// Where the messenger is at a distance from the bracket, in the span before it and in the one past it.
    fn beside(&self, at: DVec3, distance: f64) -> [Option<DVec3>; 2] {
        let line = self.job.line;
        let Some((chain, point)) = line.suspensions[self.job.index].chain else {
            return [None; 2];
        };
        let spans = &line.chains[chain].spans;
        [point.checked_sub(1), Some(point)].map(|number| {
            let hung = line.hang((*spans.get(number?)?)?, self.shape)?;
            let length = plan(hung.points.contact[0], hung.points.contact[1]);
            if length < 4.0 * distance {
                return None;
            }
            let here = along(&hung.points, at).clamp(0.0, length);
            let there = if here < 0.5 * length {
                here + distance
            } else {
                here - distance
            };
            let on = hung.shape.of(Element::Messenger).filter_map(|piece| {
                let [a, b] = piece.ends.map(|end| along(&hung.points, end));
                let within = (b - a).abs() > 1e-9 && (a.min(b)..=a.max(b)).contains(&there);
                within.then(|| piece.ends[0].lerp(piece.ends[1], (there - a) / (b - a)))
            });
            // of two messengers it is the one the bracket holds here
            let nearest = on.min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))?;
            (nearest.distance(at) < distance + 0.5).then(|| self.job.frame.to_local(nearest))
        })
    }

    /// The messenger bends at a bracket, so it isn't where the solver had it straight.
    fn tie_to_spans(&self, hung: &mut Hung) {
        let distance = match hung.tops[..] {
            [a, b] => 0.5 * a.distance(b),
            _ => (hung.tops[0].x - hung.messenger.x).abs(),
        };
        if distance < 0.01 {
            return;
        }
        let found = self.beside(self.job.frame.to_scene(hung.messenger), distance);
        let tops = &mut hung.tops;
        if let ([Some(before), Some(after)], [a, b]) = (found, &tops[..]) {
            let straight = before.distance(*a) + after.distance(*b);
            let crossed = after.distance(*a) + before.distance(*b);
            *tops = if straight <= crossed {
                vec![before, after]
            } else {
                vec![after, before]
            };
            return;
        }
        for one in found.into_iter().flatten() {
            if tops.len() == 1 && one.distance(tops[0]) > distance {
                continue;
            }
            let second = tops.len() > 1 && one.distance(tops[1]) < one.distance(tops[0]);
            tops[usize::from(second)] = one;
        }
    }

    fn end(&mut self, rope: f64, style: &Style, eye: DVec3, into: DVec3, flat: bool) -> Vec<DVec3> {
        let mut end = End::at(eye, into);
        if flat {
            end = end.beside(end.into.cross(end.side));
        }
        // a second one in the same eye is beside the first one on the pin
        let pin = end.into.cross(end.side);
        let taken = self
            .taken
            .iter()
            .filter(|other| other.distance(eye) < 0.01)
            .count();
        end.eye += pin * (style.width * taken as f64);
        self.taken.push(eye);
        thimble(&end, rope, style, &mut self.fittings)
    }

    /// The way of an ordinary cord, with what it has at its ends.
    fn path(&mut self, role: &str, part: &Part, [from, to]: [DVec3; 2]) -> Vec<DVec3> {
        let role = role.split('.').next().unwrap_or(role);
        let rope = part.solid;
        let mut style = Style::of(rope, part.steel);
        let span = from.distance(to);
        let way = (to - from).try_normalize().unwrap_or(DVec3::NEG_Z);
        // the cord a steady tube is tied up with is only wound round that
        let mut bare = self.tied && role == "cord";
        let length = if bare { 1.0 } else { 2.0 } * style.reserve() + 0.05;
        let dressed = (!part.steel || style.clip.is_some())
            && !matches!(role, "rope_tie" | "cord_slack")
            && span > length;
        let pulled = matches!(role, "rope" | "rope_upper");
        let pass = self.job.stock.pass_lift();
        let entry = self.job.entry;
        if pulled && entry.pole.is_none() && !entry.pull_from.is_empty() && pass.is_some() {
            let start = self
                .job
                .upper
                .filter(|_| role == "rope_upper")
                .unwrap_or(self.job.attach);
            bare |= self.job.frame.to_scene(from).distance(start) < 0.05;
        }
        let of_pull_off = self.job.scheme.assembly.starts_with("pulloff");
        let flat =
            (of_pull_off && pulled) || (role == "rope" && self.job.scheme.assembly.starts_with("rope_arms"));
        if of_pull_off && pulled {
            style.clip = Some("5270-03");
        }
        let mut path = if dressed && !bare && !self.goes_on(from, way) {
            self.end(rope, &style, from, way, flat)
        } else {
            vec![from]
        };
        let on_rope = dressed && matches!(role, "rope_end" | "rope_upper");
        let file = self.job.line.suspensions[self.job.index].file;
        let passed = of_pull_off && self.job.stock.is_passed(file, &entry.head.name);
        if let Some(lift) = pass.filter(|_| on_rope && passed) {
            // the rope of the next pull-off goes on from here
            self.fittings
                .push(Placed::new("cord_fitting", PASS_CLAMP, to.to_array()));
            path.push(to + DVec3::Z * lift);
        } else if on_rope {
            path.extend(on_messenger(to, from, rope, &mut self.fittings));
        } else if dressed && !self.goes_on(to, -way) {
            path.extend(self.end(rope, &style, to, -way, flat).into_iter().rev());
        } else {
            path.push(to);
        }
        path
    }
}
