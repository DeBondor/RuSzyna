// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_network.cpp
//! Where the contact wires of two spans cross over a switch, and the piece of wire over the lower one which keeps them together: a
//! pantograph which lifts one of them lifts the other one too.

use rsz_core::glam::DVec3;
use rsz_core::math;

use super::span::{Element, Piece, SpanShape};

/// Wires crossing with less than that between them are held together, metres.
pub const LIMITER_GAP: f64 = 0.03;

/// A place on a wire over or under which another one goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    /// The place.
    pub at: DVec3,
    /// The level direction of the wire there, a unit vector.
    pub along: DVec3,
    /// How much higher the other wire is, metres.
    pub gap: f64,
}

/// A piece of wire which holds the wires of one or more crossings together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limiter {
    /// The first crossing, or the middle of those near each other.
    pub at: DVec3,
    /// The last one, where the wire crosses over and back.
    pub last: Option<DVec3>,
    /// The level direction of the lower wire, a unit vector.
    pub along: DVec3,
    /// The largest gap, metres.
    pub gap: f64,
}

fn direction(piece: &Piece) -> Option<DVec3> {
    let run = piece.ends[1] - piece.ends[0];
    let length = (run.x * run.x + run.z * run.z).sqrt();
    (length >= 1e-6).then(|| DVec3::new(run.x / length, 0.0, run.z / length))
}

/// The place on `a` where `b` crosses it in plan, and how much higher `b` is there.
fn crossed(a: &Piece, b: &Piece) -> Option<(DVec3, f64)> {
    let (run_a, run_b) = (a.ends[1] - a.ends[0], b.ends[1] - b.ends[0]);
    let across = run_a.x * run_b.z - run_a.z * run_b.x;
    if across.abs() < 1e-9 {
        return None;
    }
    let between = b.ends[0] - a.ends[0];
    let t = (between.x * run_b.z - between.z * run_b.x) / across;
    let u = (between.x * run_a.z - between.z * run_a.x) / across;
    if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        return None;
    }
    let at = a.ends[0] + run_a * t;
    Some((at, (b.ends[0] + run_b * u).y - at.y))
}

/// The places on the contact wires of `mine` where those of `other` cross them with less than `limit` between them, metres.
pub fn crossings(mine: &SpanShape, other: &SpanShape, limit: f64, found: &mut Vec<Crossing>) {
    for a in mine.of(Element::Contact) {
        let Some(along) = direction(a) else { continue };
        for b in other.of(Element::Contact) {
            let Some((at, gap)) = crossed(a, b).filter(|(_, gap)| gap.abs() < limit) else {
                continue;
            };
            // a place where two pieces of the wire meet is one
            let same = |known: &Crossing| (known.at - at).length() < 1e-3 && (known.gap - gap).abs() < 1e-4;
            if !found.iter().any(same) {
                found.push(Crossing { at, along, gap });
            }
        }
    }
}

/// The limiters of those crossings: one for all which are on the same wire, up to 25 m apart.
pub fn limiters(crossings: &[Crossing]) -> Vec<Limiter> {
    let mut groups: Vec<Vec<&Crossing>> = Vec::new();
    for crossing in crossings {
        let same = |member: &&Crossing| {
            let offset = crossing.at - member.at;
            let aside = (member.along.x * offset.z - member.along.z * offset.x).abs();
            aside <= 0.03 && math::hypot(offset.x, offset.z) <= 25.0
        };
        match groups.iter_mut().find(|group| group.iter().any(same)) {
            Some(group) => group.push(crossing),
            None => groups.push(vec![crossing]),
        }
    }
    groups.iter().map(|group| limiter(group)).collect()
}

fn limiter(group: &[&Crossing]) -> Limiter {
    let first = group[0];
    let along = first.along;
    let (mut low, mut high) = ((0.0, first), (0.0, first));
    for crossing in group {
        let offset = crossing.at - first.at;
        let at = along.x * offset.x + along.z * offset.z;
        if at < low.0 {
            low = (at, crossing);
        }
        if at > high.0 {
            high = (at, crossing);
        }
    }
    let gap = group
        .iter()
        .fold(0.0, |gap: f64, crossing| gap.max(crossing.gap.abs()));
    if high.0 - low.0 <= 2.0 {
        // two wires over one, a hand apart: one limiter in the middle
        let sum = group.iter().fold(DVec3::ZERO, |sum, crossing| sum + crossing.at);
        return Limiter {
            at: sum / group.len() as f64,
            last: None,
            along,
            gap,
        };
    }
    let run = (high.1.at - low.1.at).with_y(0.0);
    Limiter {
        at: low.1.at,
        last: Some(high.1.at),
        along: run / run.length(),
        gap,
    }
}
