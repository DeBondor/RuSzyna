// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! A bracket turned on its hinges: by the temperature, by hand, or loose where its wires are gone.

use std::f64::consts::PI;

use rsz_core::glam::DVec3;
use rsz_core::math::{asin, atan2, cos, sin};

use super::super::cantilever::{Placed, Solved};
use super::super::scene::{Catenary, Held};
use super::job::Job;

/// A bracket shorter than this from its hinge to the messenger isn't turned, metres.
const SHORTEST: f64 = 0.3;

/// What stays as the bracket turns: what is bolted to the pole.
pub(super) fn stays(role: &str) -> bool {
    matches!(role, "pole" | "foundation" | "arrester")
        || ["_mount", "_back", "_console", "_rod"]
            .iter()
            .any(|end| role.ends_with(end))
}

/// Turns a part about its own upright, from X to Y.
pub(super) fn turn_part(placed: &mut Placed, s: f64, c: f64) {
    let r = placed.rotation;
    for column in 0..3 {
        placed.rotation[column] = c * r[column] - s * r[3 + column];
        placed.rotation[3 + column] = s * r[column] + c * r[3 + column];
    }
}

/// Turns what isn't bolted to the pole about the upright through the hinge.
fn turn(solved: &mut Solved, hinge: [f64; 2], angle: f64) {
    let (s, c) = (sin(angle), cos(angle));
    for placed in solved.parts.iter_mut().filter(|placed| !stays(&placed.role)) {
        let (dx, dy) = (placed.position[0] - hinge[0], placed.position[1] - hinge[1]);
        placed.position[0] = hinge[0] + c * dx - s * dy;
        placed.position[1] = hinge[1] + s * dx + c * dy;
        turn_part(placed, s, c);
    }
}

/// Turns a bracket on its pole. `loose` are the degrees a bracket without wires has turned by itself.
pub(super) fn swing(job: &Job<'_>, solved: &mut Solved, temperature: f64, loose: Option<f64>, whole: bool) {
    let Some(hinge) = solved.find("strut_hinge").filter(|_| job.pole.is_some()) else {
        return;
    };
    let hinge = [hinge.position[0], hinge.position[1]];
    let held = &job.line.suspensions[job.index];
    let shift = job
        .line
        .shift_at(held, temperature)
        .filter(|shift| whole && shift.length() > 1e-4);
    let by_hand = job.entry.turn;
    if shift.is_none() && by_hand == 0.0 && loose.is_none() {
        return;
    }
    let end = solved
        .find("messenger_clamp")
        .map_or(job.messenger.y, |clamp| clamp.position[1]);
    let radius = hinge[1] - end;
    if radius.is_nan() || radius <= SHORTEST {
        return;
    }
    let along = shift.map_or(0.0, |shift| shift.dot(job.frame.along()));
    let angle = asin((along / radius).clamp(-0.5, 0.5)) + (by_hand + loose.unwrap_or(0.0)) * PI / 180.0;
    turn(solved, hinge, angle);
}

/// The clamps which turn with the messenger: they look along it.
pub(super) fn turn_clamps(job: &Job<'_>, solved: &mut Solved) {
    let turns = |placed: &&mut Placed| placed.role == "messenger_clamp" && placed.part.starts_with("4170");
    let mut clamps = solved.parts.iter_mut().filter(turns).peekable();
    if clamps.peek().is_none() {
        return;
    }
    let Some(way) = job.line.rope_way(&job.line.suspensions[job.index]) else {
        return;
    };
    let mut angle = atan2(way.dot(job.frame.out()), way.dot(job.frame.along()));
    // it is the same from both sides
    if angle > 0.5 * PI {
        angle -= PI;
    }
    if angle < -0.5 * PI {
        angle += PI;
    }
    clamps.for_each(|placed| turn_part(placed, sin(angle), cos(angle)));
}

impl Catenary {
    /// The way of the messenger at a suspension, level: between those to the points of the chain beside it.
    fn rope_way(&self, held: &Held) -> Option<DVec3> {
        let (chain, point) = held.chain?;
        let chain = &self.chains[chain];
        let here = self.place(chain, point)?.rope;
        let way = |point: Option<usize>, sign: f64| {
            let other = point.and_then(|point| self.place(chain, point))?.rope;
            let run = (other - here).with_y(0.0);
            (run.length() >= 1e-3).then(|| run.normalize() * sign)
        };
        let sum = way(point.checked_sub(1), -1.0).unwrap_or_default()
            + way(Some(point + 1), 1.0).unwrap_or_default();
        (sum.length() >= 1e-6).then(|| sum.normalize())
    }
}
