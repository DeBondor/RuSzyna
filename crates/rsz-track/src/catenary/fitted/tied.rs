// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! A bracket which waits for its contact wires: the steady tube is pulled up to the clamp of the messenger by its own cord, and what is
//! left of that is wound round the tube and hangs down.

use std::f64::consts::PI;

use rsz_core::glam::DVec3;
use rsz_core::math::{asin, atan2, cos, sin};

use super::super::cantilever::{Catalogue, Flat, Placed, Solved};
use super::cords::{ends_of, stretched};
use super::wreck::{axis_angle, roll};

/// The cord of a tube tied up, metres: there is room for its thimble.
const CORD: f64 = 0.20;
/// How far beside the clamp the rest is wound, and how long at least its end hangs down.
const ASIDE: f64 = 0.06;
const TAIL: f64 = 0.35;
/// The clamp stays so far from the end of the tube.
const MARGIN: f64 = 0.10;
/// Under the strut, where it can't be tied.
const UNDER: f64 = 0.06;

fn flat(at: [f64; 3]) -> Flat {
    Flat::new(at[1], at[2])
}

fn length(at: Flat) -> f64 {
    (at.y * at.y + at.z * at.z).sqrt()
}

fn angle(at: Flat) -> f64 {
    atan2(at.z, at.y)
}

fn turned(at: Flat, by: f64, about: Flat) -> Flat {
    let (c, s) = (cos(by), sin(by));
    let off = at - about;
    about + Flat::new(c * off.y - s * off.z, s * off.y + c * off.z)
}

/// Stretches a part between two points, its X along the track as far as it can be.
fn stretch(placed: &mut Placed, from: DVec3, to: DVec3, length: f64) {
    let axis = stretched(placed);
    let span = from.distance(to);
    let way = (to - from).try_normalize().unwrap_or(DVec3::NEG_Z);
    let x = (DVec3::X - way * way.x).try_normalize().unwrap_or(DVec3::Y);
    let (y, z) = if axis == 2 {
        (way.cross(x), way)
    } else {
        (way, x.cross(way))
    };
    placed.rotation = [x.x, y.x, z.x, x.y, y.y, z.y, x.z, y.z, z.z];
    placed.position = from.to_array();
    placed.scale[axis] = span / if length > 1e-6 { length } else { 1.0 };
}

/// The steady tube with all it carries, turned about the axis of its eye. `below` moves what isn't the head besides.
fn turn_steady(solved: &mut Solved, by: f64, pivot: Flat, below: Flat) {
    let carried = |role: &str| {
        matches!(
            role,
            "steady" | "steady_head" | "steady_end" | "cord_clamp" | "second_clamp"
        ) || role.starts_with("arms")
            || role.starts_with("contact_clamp")
    };
    for placed in solved.parts.iter_mut().filter(|placed| carried(&placed.role)) {
        roll(placed, by, [pivot.y, pivot.z]);
        if placed.role != "steady_head" {
            placed.position[1] += below.y;
            placed.position[2] += below.z;
        }
    }
}

/// The steady tube tied up: where its clamp is and how it lies.
struct Tie {
    /// The eye the tube hangs at.
    pivot: Flat,
    /// The clamp of the messenger: where it hangs and where the cord is tied to it.
    hook: Flat,
    end: Flat,
    /// The cord ends here.
    tie: Flat,
    /// The cord begins so far over the axis of the tube.
    above: f64,
    /// The farthest place for the clamp on the tube.
    reach: Option<f64>,
    /// The clamp of the messenger has turned by so much; it does where the cord goes to it.
    swing: f64,
    pulled: bool,
    /// The angle of the tube, the place of the clamp on it, and the lower end of the cord.
    angle: f64,
    foot: Flat,
    start: Flat,
}

impl Tie {
    fn on_tube(&mut self, at: f64) {
        let (c, s) = (cos(self.angle), sin(self.angle));
        self.foot = self.pivot + Flat::new(c, s) * at;
        self.start = self.foot + Flat::new(s, -c) * self.above;
    }

    /// The tube and the clamp of the messenger turn each other: a few steps do. False when it is too near for the cord.
    fn settle(&mut self) -> bool {
        for _ in 0..8 {
            let target = self.tie - self.pivot;
            let distance = length(target);
            if distance < self.above + CORD + 1e-3 {
                return false;
            }
            self.angle = angle(target) + asin((self.above + CORD) / distance);
            let along = target.y * cos(self.angle) + target.z * sin(self.angle);
            let most = self.reach.filter(|reach| along.abs() > *reach);
            self.on_tube(most.unwrap_or(along));
            if !self.pulled {
                break;
            }
            self.swing = angle(self.start - self.hook) - angle(self.end - self.hook);
            self.tie = turned(self.end, self.swing, self.hook);
        }
        true
    }
}

/// One and a half turns round a tube.
fn wind(path: &mut Vec<DVec3>, middle: DVec3, axis: DVec3, from: DVec3, radius: f64, pitch: f64) {
    const STEPS: u32 = 12;
    let normal = (from - middle - axis * (from - middle).dot(axis))
        .try_normalize()
        .unwrap_or(DVec3::Z);
    let side = axis.cross(normal).try_normalize().unwrap_or(DVec3::X);
    path.extend((0..=STEPS).map(|step| {
        let part = f64::from(step) / f64::from(STEPS);
        let angle = 3.0 * PI * part;
        middle + normal * (radius * cos(angle)) + side * (radius * sin(angle)) + axis * (pitch * part)
    }));
}

/// Ties the steady tube up. False for a bracket without a cord to do it with, which stays as it is.
fn tie_up(solved: &mut Solved, catalogue: &Catalogue) -> bool {
    let place = |solved: &Solved, role: &str| solved.parts.iter().position(|placed| placed.role == role);
    let (Some(cord), Some(_), Some(_)) = (
        place(solved, "cord"),
        place(solved, "steady"),
        place(solved, "cord_clamp"),
    ) else {
        return false;
    };
    let Some(cord_part) = catalogue.parts.get(&solved.parts[cord].part) else {
        return false;
    };
    let clamp = place(solved, "messenger_clamp");
    let clamp_part = clamp.and_then(|clamp| catalogue.parts.get(&solved.parts[clamp].part));
    let hangs = clamp_part.filter(|part| length(Flat::from(part.hook) - part.end.into()) > 1e-4);
    // of two cords one stays, to the clamp of the messenger
    let pair = hangs.is_some() && place(solved, "cord_2").is_some();
    if pair {
        solved.parts.retain(|placed| placed.role != "cord_2");
    }
    let find = |role: &str| place(solved, role);
    let (Some(steady), Some(cord), Some(cord_clamp)) = (find("steady"), find("cord"), find("cord_clamp"))
    else {
        return false;
    };
    let clamp = find("messenger_clamp");
    let parts = &solved.parts;
    let pivot = flat(parts[find("steady_head").unwrap_or(steady)].position);
    let [from, to] = ends_of(&parts[cord], cord_part.length);
    let on = flat(parts[cord_clamp].position) - pivot;
    if length(on) < 1e-3 {
        return false;
    }
    let along = on * (1.0 / length(on));
    let first = Flat::new(from.y, from.z) - pivot;
    let end = Flat::new(to.y, to.z);
    let points = clamp
        .zip(hangs)
        .map(|(clamp, part)| [part.hook, part.end].map(|at| flat(parts[clamp].point([0.0, at[0], at[1]]))));
    let pulled = points.is_some_and(|[_, tied]| pair || length(tied - end) < 0.03);
    let [hook, tied] = points.unwrap_or_default();
    let steady_part = catalogue.parts.get(&parts[steady].part);
    let scale = parts[steady].scale.into_iter().fold(f64::MIN, f64::max);
    let reach = steady_part
        .filter(|part| part.length > 0.0)
        .map(|part| length(flat(parts[steady].position) - pivot) + part.length * scale - MARGIN);
    let mut tie = Tie {
        pivot,
        hook,
        end: tied,
        tie: if pulled { tied } else { end },
        above: (first.y * along.z - first.z * along.y).max(0.0),
        reach: reach.filter(|reach| *reach > 0.1),
        swing: 0.0,
        pulled,
        angle: 0.0,
        foot: pivot,
        start: pivot,
    };
    if !tie.settle() {
        return false;
    }
    let mut x = to.x;
    if let Some(clamp) = clamp.filter(|_| pulled) {
        roll(&mut solved.parts[clamp], tie.swing, [hook.y, hook.z]);
        x = solved.parts[clamp].position[0];
    }
    turn_steady(solved, tie.angle - angle(along), pivot, Flat::default());
    solved.parts[cord_clamp].position[1] = tie.foot.y;
    solved.parts[cord_clamp].position[2] = tie.foot.z;
    let tied = DVec3::new(x, tie.tie.y, tie.tie.z);
    let start = DVec3::new(x, tie.start.y, tie.start.z);
    let axis = DVec3::new(0.0, cos(tie.angle), sin(tie.angle));
    // beside the clamp, on the side of the pole
    let beside = start - axis * ASIDE;
    stretch(&mut solved.parts[cord], beside, tied, cord_part.length);
    let radius = steady_part.map_or(0.03, |part| part.radius) + cord_part.solid;
    let mut path = vec![beside];
    wind(
        &mut path,
        DVec3::new(x, tie.foot.y, tie.foot.z) - axis * ASIDE,
        axis,
        beside,
        radius,
        -0.02,
    );
    let rest = from.distance(to) - tied.distance(start) - 3.0 * PI * radius;
    let last = path[path.len() - 1];
    path.push(last - DVec3::Z * rest.max(TAIL));
    let slack = solved.parts[cord].clone();
    for two in path.windows(2).filter(|two| two[0].distance(two[1]) >= 1e-4) {
        let mut piece = slack.clone();
        "cord_slack".clone_into(&mut piece.role);
        stretch(&mut piece, two[0], two[1], cord_part.length);
        solved.parts.push(piece);
    }
    true
}

/// Makes a bracket one without contact wires: the tube tied up, or turned under the strut where it has no cord, and no arms yet.
pub(super) fn construct(solved: &mut Solved, catalogue: &Catalogue) {
    solved.parts.retain(|placed| {
        let role = placed.role.as_str();
        let kept = matches!(role, "cord" | "cord_2" | "cord_clamp") || role.starts_with("cord_holder");
        (!role.starts_with("cord") || kept) && !matches!(role, "link" | "link_clamp" | "link_cord_clamp")
    });
    if !tie_up(solved, catalogue) {
        solved
            .parts
            .retain(|placed| !placed.role.starts_with("cord") || placed.role == "cord_clamp");
        let found = ["steady", "strut", "messenger_clamp", "arms"].map(|role| solved.find(role));
        if let [Some(steady), Some(strut), Some(clamp), Some(arms)] = found {
            let strut = angle(flat(clamp.position) - flat(strut.position));
            let toward = flat(arms.position) - flat(steady.position);
            let by = strut - axis_angle(steady, toward.y, toward.z);
            let pivot = flat(solved.find("steady_head").unwrap_or(steady).position);
            turn_steady(solved, by, pivot, Flat::new(sin(strut), -cos(strut)) * UNDER);
        }
    }
    solved
        .parts
        .retain(|placed| !placed.role.starts_with("arms") || placed.role == "arms_bracket");
}
