// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! What is left of the bracket of a line which is taken down, or isn't finished.

use std::f64::consts::PI;

use rsz_core::math::{atan2, cos, hypot, sin};

use super::super::cantilever::{Catalogue, Placed, Solved};
use super::super::entry::{Condition, Suspension};
use super::tied::construct;

/// How far a loose bracket turns either way, degrees.
const LOOSE: f64 = 75.0;
/// How many of the looted ones have no bracket at all, and how many of the others no steady tube.
const LOOTED: [f64; 2] = [0.30, 0.60];

/// A number from 0 to 1 which a name always gives, a different one for each `salt`.
pub(in crate::catenary) fn luck(name: &str, salt: u32) -> f64 {
    let hash = name.bytes().fold(2_166_136_261 ^ salt, |hash: u32, letter| {
        (hash ^ u32::from(letter)).wrapping_mul(16_777_619)
    });
    f64::from(hash & 0xff_ffff) / f64::from(0x100_0000)
}

/// What is bolted to a pole, and stays on a bare one.
fn is_bolted(role: &str) -> bool {
    matches!(role, "pole" | "foundation")
        || ["_mount", "_back", "_rod", "_hinge", "_console"]
            .iter()
            .any(|end| role.ends_with(end))
}

/// What holds the wires: of brass and copper, it goes first.
fn holds_wires(role: &str) -> bool {
    [
        "messenger",
        "cord",
        "arms",
        "second",
        "contact",
        "link",
        "registration",
        "wire",
    ]
    .iter()
    .any(|start| role.starts_with(start))
}

/// The axis of a part which looks most along a way in the plane of the bracket, turned that way: its angle.
pub(super) fn axis_angle(placed: &Placed, y: f64, z: f64) -> f64 {
    let r = &placed.rotation;
    let (mut best, mut most) = (0, 0.0_f64);
    for column in 0..3 {
        let along = r[3 + column] * y + r[6 + column] * z;
        if along.abs() > most.abs() {
            (best, most) = (column, along);
        }
    }
    let sign = if most < 0.0 { -1.0 } else { 1.0 };
    atan2(sign * r[6 + best], sign * r[3 + best])
}

/// Turns a part about an axis along the track.
pub(super) fn roll(placed: &mut Placed, angle: f64, pivot: [f64; 2]) {
    let (c, s) = (cos(angle), sin(angle));
    let r = placed.rotation;
    for column in 0..3 {
        placed.rotation[3 + column] = c * r[3 + column] - s * r[6 + column];
        placed.rotation[6 + column] = s * r[3 + column] + c * r[6 + column];
    }
    let (y, z) = (placed.position[1] - pivot[0], placed.position[2] - pivot[1]);
    placed.position[1] = pivot[0] + c * y - s * z;
    placed.position[2] = pivot[1] + s * y + c * z;
}

/// Lets a part hang down from its eye, `tilt` degrees away from the pole. Which way it goes now is told by where the part `toward`
/// begins; `with` is a head which turns with it.
fn hang(solved: &mut Solved, role: &str, toward: &str, with: Option<&str>, tilt: f64) {
    let place = |role: &str| solved.parts.iter().position(|placed| placed.role == role);
    let Some((own, end)) = place(role).zip(place(toward)) else {
        return;
    };
    let head = with.and_then(place);
    let (from, to) = (solved.parts[own].position, solved.parts[end].position);
    let (y, z) = (to[1] - from[1], to[2] - from[2]);
    if hypot(y, z) < 1e-3 {
        return;
    }
    let angle = -0.5 * PI - tilt * PI / 180.0 - axis_angle(&solved.parts[own], y, z);
    let pivot = solved.parts[head.unwrap_or(own)].position;
    for index in [Some(own), head].into_iter().flatten() {
        roll(&mut solved.parts[index], angle, [pivot[1], pivot[2]]);
    }
}

/// Takes off what is gone. The degrees a bracket which stays has turned by itself, as no wires hold it; None for one which is held,
/// or can't turn.
pub(super) fn take_down(
    solved: &mut Solved,
    catalogue: &Catalogue,
    entry: &Suspension,
    condition: Condition,
) -> Option<f64> {
    let remains = &entry.remains;
    let off = |placed: &Placed, starts: &[&str], names: &[&str]| {
        starts.iter().any(|start| placed.role.starts_with(start)) || names.contains(&&*placed.role)
    };
    match condition {
        Condition::Whole => return None,
        Condition::Construction => {
            construct(solved, catalogue);
            return None;
        }
        Condition::MessengerOnly if remains.steady_off == Some(true) => {
            let starts = ["steady", "arms", "cord", "contact_clamp"];
            let names = ["second_clamp", "link", "link_clamp", "link_cord_clamp"];
            solved.parts.retain(|placed| !off(placed, &starts, &names));
            return None;
        }
        Condition::MessengerOnly => {
            construct(solved, catalogue);
            return None;
        }
        Condition::Bare => {
            solved
                .parts
                .retain(|placed| matches!(&*placed.role, "pole" | "foundation"));
            return None;
        }
        Condition::NoWires | Condition::Looted | Condition::PolesOnly => {}
    }
    let pole = entry.pole.as_ref().map(|pole| pole.at).unwrap_or_default();
    let key = format!("{}@{:.1} {:.1}", entry.head.name, pole.x, pole.z);
    let looted = condition == Condition::Looted;
    let bare = condition == Condition::PolesOnly || (looted && luck(&key, 1) < LOOTED[0]);
    let armless = remains.steady_off.unwrap_or(looted && luck(&key, 2) < LOOTED[1]);
    let [strut, stay] = remains.insulators.map(|left| bare && left);
    if !bare && !armless {
        hang(solved, "steady", "arms", Some("steady_head"), 0.0);
    }
    if strut {
        hang(solved, "strut_insulator", "strut", None, remains.tilt);
    }
    if stay {
        hang(solved, "stay_insulator", "stay", None, 0.0);
    }
    solved.parts.retain(|placed| {
        let role = placed.role.as_str();
        if bare {
            return is_bolted(role)
                || (strut && role == "strut_insulator")
                || (stay && matches!(role, "stay_insulator" | "stay_shackle"));
        }
        let gone = (looted && role == "arrester")
            || (armless && matches!(role, "steady" | "steady_clamp" | "steady_head"));
        !gone && !holds_wires(role)
    });
    // the cards from 1200 on have no hinges
    if bare || entry.card / 100 == 12 {
        return None;
    }
    Some(
        remains
            .turn
            .unwrap_or_else(|| (luck(&key, 3) * 2.0 - 1.0) * LOOSE),
    )
}
