// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCarve.cpp
//! How two heads lying over each other share the room between them.

use rsz_core::glam::DVec2;

use super::{SLACK, cos_wide};

/// The feet of two rails beside each other.
#[derive(Clone, Copy, Debug)]
pub(super) struct Feet {
    /// Face to face across a flangeway: how far in each reaches. Else back to back: how far out ours reaches, and from where theirs.
    pub faces: bool,
    pub ours: f64,
    pub theirs: f64,
    pub meet: bool,
}

/// The head of ours lying over that of another part, all out from our gauge line.
#[derive(Clone, Copy, Debug)]
pub(super) struct BodyHit {
    /// The heads do, not only the feet.
    pub heads: bool,
    pub feet: Feet,
    /// How much giving way takes off ours, from the outside and from the inside.
    pub removed: [f64; 2],
    pub ours: DVec2,
    pub theirs: DVec2,
    /// What of each the wheels of its own path roll on.
    pub our_need: Option<DVec2>,
    pub their_need: Option<DVec2>,
    pub facing: f64,
    pub shoulders: [f64; 2],
    /// Where the top of the head of each ends on its outer side.
    pub crowns: [f64; 2],
    /// How far the wheels of theirs roll, where they do.
    pub their_rolled: Option<f64>,
    /// How square the bounds run to ours.
    pub our_slant: DVec2,
    pub their_slant: DVec2,
    pub foot_slant: DVec2,
}

/// What ours is left with at a station.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub upper: f64,
    pub lower: f64,
    /// From where the wheels of the other rail roll on it.
    pub worn: f64,
}

/// A bound across ours, and how square to ours it runs.
#[derive(Clone, Copy, Debug)]
struct Edge {
    at: f64,
    slant: f64,
}

fn edge(at: f64, slant: f64) -> Edge {
    Edge { at, slant }
}

impl Edge {
    fn higher(self, other: Self) -> Self {
        if self.at >= other.at { self } else { other }
    }

    fn lower(self, other: Self) -> Self {
        if self.at <= other.at { self } else { other }
    }

    fn within(self, low: Self, high: Self) -> Self {
        self.higher(low).lower(high)
    }
}

/// As far from both, whichever way they run: the same line from either rail.
fn between(a: Edge, b: Edge) -> f64 {
    (a.at * a.slant + b.at * b.slant) / (a.slant + b.slant)
}

/// The bound of a need: with the slant of the head where it is the head which ends there.
fn need(at: f64, bound: f64, slant: f64, otherwise: f64) -> Edge {
    edge(at, if at == bound { slant } else { otherwise })
}

/// The two meet in the middle of where they lie over each other, as far as the wheels of each leave room. A head which gives way runs on
/// past that over the rounded shoulder of the other one. Two rails back to back meet with their feet in the middle too; two face to face
/// with their feet in the middle of the flangeway, the heads left whole.
pub(super) fn settle(hit: &BodyHit, above: bool, bounds: &mut Bounds) {
    let slant = hit.facing.abs().max(cos_wide());
    let feet = between(
        edge(hit.feet.ours, hit.foot_slant.x),
        edge(hit.feet.theirs, hit.foot_slant.y),
    );
    if hit.feet.faces {
        bounds.lower = bounds.lower.max((feet + SLACK).min(hit.ours.x - SLACK));
        return;
    }
    let a = edge(hit.ours.x, hit.our_slant.x).higher(edge(hit.theirs.x, hit.their_slant.x));
    let b = edge(hit.ours.y, hit.our_slant.y).lower(edge(hit.theirs.y, hit.their_slant.y));
    let overlap = hit.heads && b.at > a.at;
    let middle = between(a, b);
    let half = (0.5 * (b.at - a.at)).max(1e-9);
    let [our_shoulder, their_shoulder] = hit.shoulders;
    let [our_crown, their_crown] = hit.crowns;
    if !above {
        if overlap {
            let ours = (hit.our_need.filter(|n| n.x < b.at))
                .map_or(b, |n| need(n.x, hit.ours.x, hit.our_slant.x, 1.0).within(a, b));
            let theirs = (hit.their_need.filter(|n| n.y > a.at)).map_or(a, |n| {
                need(n.y, hit.theirs.y, hit.their_slant.y, slant).within(a, b)
            });
            let meet = if theirs.at <= ours.at {
                middle.clamp(theirs.at, ours.at)
            } else {
                between(ours, theirs)
            };
            let given = (meet - middle) / half;
            let edge = if given > 0.0 && hit.facing > 0.0 {
                meet.min((meet - given * their_shoulder / slant).max(their_crown))
            } else {
                meet
            };
            bounds.lower = bounds.lower.max(edge + SLACK);
        }
        return;
    }
    let (mut our_edge, mut their_edge) = (hit.ours.y, hit.theirs.x);
    if overlap {
        let ours = (hit.our_need.filter(|n| n.y > a.at))
            .map_or(a, |n| need(n.y, hit.ours.y, hit.our_slant.y, 1.0).within(a, b));
        let theirs = (hit.their_need.filter(|n| n.x < b.at)).map_or(b, |n| {
            need(n.x, hit.theirs.x, hit.their_slant.x, slant).within(a, b)
        });
        let meet = if ours.at <= theirs.at {
            middle.clamp(ours.at, theirs.at)
        } else {
            between(ours, theirs)
        };
        // below zero ours gives way: over the shoulder of the other head only, never into it
        let given = (meet - middle) / half;
        let edge = if given < 0.0 && hit.facing < 0.0 {
            meet.max((meet - given * their_shoulder / slant).min(their_crown))
        } else {
            meet
        };
        bounds.upper = bounds.upper.min(edge - SLACK);
        our_edge = our_edge.min(edge);
        their_edge = their_edge.max(if given > 0.0 {
            meet.min((meet - given * our_shoulder).max(our_crown))
        } else {
            meet
        });
    }
    if hit.facing < 0.0 {
        if hit.feet.ours > hit.feet.theirs + SLACK {
            bounds.upper = bounds.upper.min(our_edge.max(feet.min(their_edge)) - SLACK);
        }
        if let Some(rolled) = hit.their_rolled
            && hit.ours.y.min(bounds.upper) > rolled + SLACK
        {
            bounds.worn = bounds.worn.min(rolled);
        }
    }
}
