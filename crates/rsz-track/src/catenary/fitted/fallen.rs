// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! What is left of a tensioning device whose wires are gone: it hangs from its joint, its chains straight down, and the weights have
//! slid down their guide or lie about the pole.

use std::f64::consts::PI;

use rsz_core::glam::{DMat3, DVec3};
use rsz_core::math::{cos, sin};

use super::super::cantilever::Placed;
use super::super::entry::{Anchor, Fallen, Wreck};
use super::super::tensioner::{Devices, Input, Tensioned};
use super::wreck::luck;

/// The start of the roles of the device of the contact wires, where a pole has two.
const SECOND: &str = "contact_device.";
/// From the bottom of the groove of a pulley to its rim, and the room to the pole, metres.
const RIM: f64 = 0.03;
const ROOM: f64 = 0.03;

/// The end of a wire which was cut: its points in the axes of the device, and half its thickness.
pub(super) type Stub = ([DVec3; 2], f64);

/// A turn about an axis, from its sine and cosine.
pub(super) fn turn_about(axis: DVec3, sine: f64, cosine: f64) -> DMat3 {
    let n = axis;
    let slant = axis * (1.0 - cosine);
    DMat3::from_cols(
        DVec3::new(
            cosine + slant.x * n.x,
            slant.x * n.y + sine * n.z,
            slant.x * n.z - sine * n.y,
        ),
        DVec3::new(
            slant.y * n.x - sine * n.z,
            cosine + slant.y * n.y,
            slant.y * n.z + sine * n.x,
        ),
        DVec3::new(
            slant.z * n.x + sine * n.y,
            slant.z * n.y - sine * n.x,
            cosine + slant.z * n.z,
        ),
    )
}

/// The least turn which brings one way to another.
fn turn_to(from: DVec3, to: DVec3) -> DMat3 {
    let (Some(from), Some(to)) = (from.try_normalize(), to.try_normalize()) else {
        return DMat3::IDENTITY;
    };
    let (axis, cosine) = (from.cross(to), from.dot(to));
    let sine = axis.length();
    if sine >= 1e-9 {
        return turn_about(axis / sine, sine, cosine);
    }
    if cosine < 0.0 {
        DMat3::from_diagonal(DVec3::new(-1.0, 1.0, -1.0))
    } else {
        DMat3::IDENTITY
    }
}

/// A turn about a place.
struct Swing {
    pivot: DVec3,
    turn: DMat3,
}

impl Swing {
    fn at(&self, place: DVec3) -> DVec3 {
        self.pivot + self.turn * (place - self.pivot)
    }

    fn part(&self, placed: &mut Placed) {
        placed.position = self.at(placed.position.into()).to_array();
        set_axes(placed, self.turn * axes(placed));
    }
}

fn axes(placed: &Placed) -> DMat3 {
    DMat3::from_cols_array(&placed.rotation).transpose()
}

fn set_axes(placed: &mut Placed, axes: DMat3) {
    placed.rotation = axes.transpose().to_cols_array();
}

/// A role without the device it is of, and whether that is the second one.
fn of_device(role: &str) -> (bool, &str) {
    role.strip_prefix(SECOND)
        .map_or((false, role), |base| (true, base))
}

/// The weights, their rod with what is over it, and the ring on them.
fn is_stack(base: &str) -> bool {
    base.starts_with("weight.") || base.starts_with("hanger.") || matches!(base, "rod" | "ring")
}

/// The chains to the wires.
fn is_wire(base: &str) -> bool {
    base.starts_with("messenger") || base.starts_with("contact") || base == "equalizer"
}

/// What swings on the joint of a device with weights.
fn swings(base: &str) -> bool {
    !(base.starts_with("bracket_")
        || is_stack(base)
        || base == "guide"
        || base.starts_with("old_ring.")
        || base.starts_with("old_rod."))
}

fn place_of(made: &Tensioned, role: &str) -> Option<DVec3> {
    made.parts
        .iter()
        .find(|placed| placed.role == role)
        .map(|placed| placed.position.into())
}

/// The first link of a chain stays straight in its bracket, and the rest hangs from its end. Its role, if it is such a link, and where
/// the rest hangs from.
fn first_link(made: &Tensioned, group: &str, pivot: DVec3) -> (Option<String>, DVec3) {
    let (second, base) = of_device(group);
    let stem = format!(
        "{}{}",
        if second { SECOND } else { "" },
        if base == "*" { "mount" } else { base }
    );
    let role = format!("{stem}.1");
    let first = made.parts.iter().find(|placed| placed.role == role);
    let found = first
        .zip(place_of(made, &format!("{stem}.2")))
        .filter(|(first, _)| {
            (DVec3::from(first.position) - pivot).length() <= 1e-3
                && ["4430", "4450", "5040"]
                    .iter()
                    .any(|start| first.part.starts_with(start))
        });
    found.map_or((None, pivot), |(_, end)| (Some(role), end))
}

/// The ends of the wires a hinge holds.
fn ends_of<'a>(made: &'a mut Tensioned, group: &str) -> Vec<&'a mut DVec3> {
    let (second, base) = of_device(group);
    let messengers = !second && matches!(base, "*" | "messenger");
    let contacts = second || base == "contact" || (base == "*" && made.rope2.is_empty());
    let mut ends = Vec::new();
    if messengers {
        ends.extend(&mut made.messenger_end);
        ends.extend(&mut made.messenger2_end);
    }
    if contacts {
        ends.extend(&mut made.contact_ends);
    }
    ends
}

fn middle(ends: &[&mut DVec3]) -> Option<DVec3> {
    (!ends.is_empty()).then(|| ends.iter().map(|end| **end).sum::<DVec3>() / ends.len() as f64)
}

/// A pulley: its role, its middle and its radius with the rim.
type Wheel = (String, DVec3, f64);

fn wheels(made: &Tensioned, devices: &Devices, second: bool) -> Vec<Wheel> {
    let wheels = made.parts.iter().filter(|placed| {
        let (own, base) = of_device(&placed.role);
        own == second && base.starts_with("pulley_")
    });
    let wheel = |placed: &Placed| {
        let radius = devices
            .pulley(&placed.part)
            .map_or(0.11, |pulley| 0.5 * pulley.diameter);
        (
            of_device(&placed.role).1.to_owned(),
            placed.position.into(),
            radius + RIM,
        )
    };
    wheels.map(wheel).collect()
}

/// How steep a device hangs: as near to `angle` degrees from the level as its pulleys leave room to the pole. The moving ones of a row
/// hang straight down under the small fixed one.
fn clear_angle(wheels: &[Wheel], pivot: DVec3, from: DVec3, flat: DVec3, angle: f64) -> f64 {
    let carrier = wheels
        .iter()
        .find(|(role, ..)| role == "pulley_fixed_small")
        .map(|(_, at, _)| *at);
    let fits = |degrees: f64| {
        let swing = Swing {
            pivot,
            turn: turn_to(from, steep(flat, degrees)),
        };
        wheels.iter().all(|(role, at, radius)| {
            let at = carrier
                .filter(|_| role.starts_with("pulley_moving"))
                .unwrap_or(*at);
            swing.at(at).x - radius >= ROOM
        })
    };
    let mut degrees = angle;
    while degrees > 30.0 && !fits(degrees) {
        degrees -= 1.0;
    }
    degrees
}

/// A level way, so many degrees down.
fn steep(flat: DVec3, degrees: f64) -> DVec3 {
    let angle = degrees * PI / 180.0;
    flat * cos(angle) - DVec3::Z * sin(angle)
}

/// The moving pulleys of a row with the lever, the arms and the chains hang on the rope straight down under the small fixed one: all
/// that is farther from it than half the way to the small moving one.
fn hang_carriage(made: &mut Tensioned) {
    let (Some(pivot), Some(moving)) = (
        place_of(made, "pulley_fixed_small"),
        place_of(made, "pulley_moving"),
    ) else {
        return;
    };
    let axis = moving - pivot;
    let reach = axis.length();
    if reach < 1e-3 {
        return;
    }
    let beyond = |at: DVec3| (at - pivot).dot(axis / reach) > 0.5 * reach;
    let plumb = Swing {
        pivot,
        turn: turn_to(axis, -DVec3::Z),
    };
    for placed in made.parts.iter_mut().filter(|placed| swings(&placed.role)) {
        if placed.role.starts_with("safety_") || beyond(placed.position.into()) {
            plumb.part(placed);
        }
    }
    let last = made.rope.len().saturating_sub(1);
    for point in made.rope[..last].iter_mut().filter(|point| beyond(**point)) {
        *point = plumb.at(*point);
    }
    let ends = made
        .messenger_end
        .iter_mut()
        .chain(&mut made.messenger2_end)
        .chain(&mut made.contact_ends);
    ends.for_each(|end| *end = plumb.at(*end));
}

/// Lets what nothing pulls hang from its joints, `angle` degrees from the level on the side the wires went to. `skew` is how much the
/// lever is askew, degrees about the upright and about the way of the wires.
fn hang(made: &mut Tensioned, devices: &Devices, angle: f64, skew: [f64; 2]) {
    let mut carriage = false;
    for hinge in made.hinges.clone() {
        let Some(end) = middle(&ends_of(made, &hinge.group)) else {
            continue;
        };
        let (straight, pivot) = first_link(made, &hinge.group, hinge.at);
        let from = end - pivot;
        let flat = from.with_z(0.0);
        let flat = if flat.length() > 1e-6 {
            flat.normalize()
        } else {
            DVec3::X
        };
        let (second, base) = of_device(&hinge.group);
        let mut degrees = angle;
        if base == "*" {
            let wheels = wheels(made, devices, second);
            degrees = clear_angle(&wheels, pivot, from, flat, angle);
            carriage |= !second && wheels.iter().any(|(role, ..)| role == "pulley_fixed_small");
        }
        let about = |axis: DVec3, degrees: f64| {
            turn_about(axis, sin(degrees * PI / 180.0), cos(degrees * PI / 180.0))
        };
        let turn = about(DVec3::Z, skew[0]) * about(flat, skew[1]) * turn_to(from, steep(flat, degrees));
        let swing = Swing { pivot, turn };
        for placed in &mut made.parts {
            let (own, role) = of_device(&placed.role);
            let member = own == second
                && if base == "*" {
                    swings(role)
                } else {
                    role.starts_with(base)
                };
            if member && straight.as_ref() != Some(&placed.role) {
                swing.part(placed);
            }
        }
        if base == "*" {
            let rope = if second { &mut made.rope2 } else { &mut made.rope };
            // its end stays at the weights
            let last = rope.len().saturating_sub(1);
            rope[..last]
                .iter_mut()
                .for_each(|point| *point = swing.at(*point));
        }
        ends_of(made, &hinge.group)
            .into_iter()
            .for_each(|end| *end = swing.at(*end));
    }
    if carriage {
        hang_carriage(made);
    }
}

/// Each chain hangs straight down from where it is hooked on.
fn plumb(made: &mut Tensioned, second: bool, wire: &str) {
    let member = |role: &str| {
        let (own, base) = of_device(role);
        let behind = base
            .strip_prefix(wire)
            .is_some_and(|rest| rest.starts_with(['.', '_']));
        own == second
            && (behind || (wire == "contact" && (base == "equalizer" || base.starts_with("equalizer."))))
    };
    let start = if second { SECOND } else { "" };
    let Some(mut from) = place_of(made, &format!("{start}{wire}.1")) else {
        return;
    };
    let mut straight = None;
    for hinge in &made.hinges {
        if (hinge.at - from).length() <= 1e-3 {
            (straight, _) = first_link(made, &hinge.group, hinge.at);
        }
    }
    if straight.is_some() {
        let Some(next) = place_of(made, &format!("{start}{wire}.2")) else {
            return;
        };
        from = next;
    }
    let pair = made.parts.iter().any(|placed| {
        let (own, base) = of_device(&placed.role);
        own == second
            && base
                .strip_prefix(wire)
                .is_some_and(|rest| rest.starts_with("_equalizer") || rest.starts_with("_each."))
    });
    let mut ends: Vec<&mut DVec3> = match wire {
        "contact" => made.contact_ends.iter_mut().collect(),
        "messenger2" => made.messenger2_end.iter_mut().collect(),
        _ => {
            let second = made.messenger2_end.as_mut().filter(|_| pair);
            made.messenger_end.iter_mut().chain(second).collect()
        }
    };
    let Some(end) = middle(&ends).filter(|end| (*end - from).length() >= 1e-3) else {
        return;
    };
    let swing = Swing {
        pivot: from,
        turn: turn_to(end - from, -DVec3::Z),
    };
    ends.iter_mut().for_each(|end| **end = swing.at(**end));
    for placed in &mut made.parts {
        if member(&placed.role) && straight.as_ref() != Some(&placed.role) {
            swing.part(placed);
        }
    }
}

/// The weights of a device on the ground, or as low as their guide lets them.
fn drop_stack(made: &mut Tensioned, entry: &Anchor, second: bool, key: &str) {
    let own = |placed: &&mut Placed| {
        let (other, base) = of_device(&placed.role);
        other == second && is_stack(base)
    };
    let Some(column) = place_of(made, &format!("{}rod", if second { SECOND } else { "" })) else {
        return;
    };
    let rope = if second { &mut made.rope2 } else { &mut made.rope };
    if entry.fallen == Fallen::Guide {
        let drop = column.z - entry.ground.max(made.lowest);
        if drop > 0.0 {
            made.parts
                .iter_mut()
                .filter(own)
                .for_each(|placed| placed.position[2] -= drop);
            rope.last_mut().into_iter().for_each(|end| end.z -= drop);
        }
        return;
    }
    let ground = entry.ground + entry.fallen_lift;
    let start = luck(key, 7) * 2.0 * PI;
    let lying = start + 0.5 * PI + (luck(key, 8) - 0.5);
    let along = DVec3::new(cos(lying), sin(lying), 0.0);
    let beside = (column + DVec3::new(0.25 * cos(start), 0.25 * sin(start), 0.0)).with_z(ground + 0.02);
    let mut count = 0;
    for placed in made.parts.iter_mut().filter(own) {
        let base = of_device(&placed.role).1;
        if base == "rod" || base.starts_with("hanger.") {
            placed.position = (beside + along * if base == "rod" { 0.0 } else { 0.9 }).to_array();
            set_axes(
                placed,
                DMat3::from_cols(DVec3::Z, DVec3::new(along.y, -along.x, 0.0), along),
            );
            continue;
        }
        // flat on the ground along a spiral
        count += 1;
        let angle = start + f64::from(count) * 2.39996;
        let reach = 0.30 + 0.24 * f64::from(count).sqrt();
        let yaw = luck(key, 100 + count) * 2.0 * PI;
        let tilt = (luck(key, 1100 + count) - 0.5) * 0.3;
        let at = DVec3::new(column.x + reach * cos(angle), column.y + reach * sin(angle), 0.0);
        placed.position = at.with_z(ground + 0.3 * sin(tilt).abs()).to_array();
        let x = DVec3::new(cos(yaw), sin(yaw), 0.0);
        let y = DVec3::new(-sin(yaw) * cos(tilt), cos(yaw) * cos(tilt), sin(tilt));
        set_axes(placed, DMat3::from_cols(x, y, x.cross(y)));
    }
    rope.last_mut().into_iter().for_each(|end| *end = beside);
}

/// The ends of the wires hang straight down.
fn stubs(made: &Tensioned, messengers: u32, radii: [f64; 2], key: &str) -> Vec<Stub> {
    let second = made.messenger2_end.filter(|_| messengers >= 2);
    let ropes = made
        .messenger_end
        .into_iter()
        .chain(second)
        .map(|end| (end, radii[0]));
    let wires = made.contact_ends.iter().map(|end| (*end, radii[1]));
    let all = ropes.chain(wires).zip(200..);
    all.map(|((end, radius), salt)| ([end, end - DVec3::Z * (0.25 + 0.45 * luck(key, salt))], radius))
        .collect()
}

/// Half a metre of the rope hangs from the pulley where there are no weights yet.
fn unload(rope: &mut [DVec3]) {
    if let [.., before, end] = rope {
        let span = (*end - *before).length();
        if span > 0.5 {
            *end = *before + (*end - *before) * (0.5 / span);
        }
    }
}

/// Changes a device by what is left of it. `key` is what its luck is drawn by, `radii` are half the thickness of the messenger and of a
/// contact wire. Returns the ends of the wires.
pub(super) fn take_down(
    made: &mut Tensioned,
    devices: &Devices,
    entry: &Anchor,
    wreck: Wreck,
    input: &Input,
    (key, radii): (&str, [f64; 2]),
) -> Vec<Stub> {
    let pulled = wreck == Wreck::Construction && input.messenger_only;
    if matches!(wreck, Wreck::Whole | Wreck::Cut | Wreck::Construction) && !pulled {
        let skew = [24.0 * (luck(key, 13) - 0.5), 12.0 * (luck(key, 14) - 0.5)];
        hang(made, devices, 80.0 + 5.0 * luck(key, 12), skew);
        for second in [false, true] {
            ["messenger", "messenger2", "contact"]
                .iter()
                .for_each(|wire| plumb(made, second, wire));
        }
    }
    let base = |placed: &Placed| of_device(&placed.role).1.to_owned();
    match wreck {
        Wreck::Working => return Vec::new(),
        Wreck::Whole => {}
        Wreck::Cut => {
            drop_stack(made, entry, false, key);
            drop_stack(made, entry, true, &format!("{key}/2"));
            if entry.fallen == Fallen::Scrapped {
                // the steel is sold: what is bolted to the pole is there, and the weights
                let left = |base: String| base.starts_with("bracket_") || base.starts_with("weight.");
                made.parts.retain(|placed| left(base(placed)));
                (made.rope, made.rope2) = Default::default();
                return Vec::new();
            }
        }
        Wreck::Looted | Wreck::Gone => {
            made.parts
                .retain(|placed| wreck == Wreck::Looted && base(placed).starts_with("bracket_"));
            (made.rope, made.rope2) = Default::default();
            return Vec::new();
        }
        Wreck::Construction => {
            made.parts
                .retain(|placed| !is_stack(&base(placed)) && !is_wire(&base(placed)));
            unload(&mut made.rope);
            unload(&mut made.rope2);
            return Vec::new();
        }
    }
    stubs(made, input.messengers, radii, key)
}
