// SPDX-License-Identifier: MPL-2.0
//! People among people. They are soft to each other: they stop, step aside and are nudged apart, and whoever is held up by
//! somebody for a moment squeezes past. So nobody walks through a crowd, and nobody can hold a door or a gangway.

use crate::body::Body;
use crate::geom::{flat, lift};
use crate::person::{Mode, Walker};
use crate::world::{SeatRef, WalkWorld};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Frame, WalkerId};
use std::collections::BTreeMap;

/// How close the middles of two people come, m.
pub const PERSONAL_SPACE: f64 = 0.44;
/// Held up this long, somebody begins to squeeze past, and this much later they are through, s.
const PATIENCE: f64 = 0.6;
const SQUEEZE: f64 = 0.4;
/// How fast people who stand too close part, m/s.
const PART: f64 = 0.7;

#[derive(Clone, Copy, Debug)]
struct Neighbour {
    id: WalkerId,
    frame: Frame,
    feet: DVec3,
    height: f64,
}

/// Where everybody was at the beginning of a step. Everybody looks at the same picture, so the order in which people are moved
/// doesn't matter.
#[derive(Clone, Debug, Default)]
pub struct Crowd {
    cells: BTreeMap<(i32, i32), Vec<(DVec3, Neighbour)>>,
    seats: BTreeMap<SeatRef, WalkerId>,
}

const CELL: f64 = 2.0;

fn cell(p: DVec3) -> (i32, i32) {
    let c = |v: f64| (v / CELL).floor().clamp(-1e9, 1e9) as i32;
    (c(p.x), c(p.z))
}

/// What the others do to a step.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Steering {
    pub velocity: DVec2,
    /// What nudges the person aside, m/s.
    pub nudge: DVec2,
    /// Whether somebody stands in the way.
    pub held_up: bool,
}

impl Crowd {
    /// Takes down where everybody is, in the frame of the world.
    pub fn new<'a>(world: &WalkWorld, people: impl IntoIterator<Item = (WalkerId, &'a Walker)>) -> Self {
        let mut crowd = Self::default();
        for (id, w) in people {
            if let Some(seat) = w.seat() {
                crowd.seats.entry(seat).or_insert(id);
            }
            // who sits, climbs or is on a ladder has a place of their own
            if !matches!(w.mode, Mode::Ground | Mode::Air) {
                continue;
            }
            if let Some(feet) = w.feet_in_world(world) {
                crowd.cells.entry(cell(feet)).or_default().push((
                    feet,
                    Neighbour {
                        id,
                        frame: w.frame,
                        feet: w.position,
                        height: w.height,
                    },
                ));
            }
        }
        crowd
    }

    /// Whether anybody but this person has a seat.
    pub fn is_taken(&self, seat: SeatRef, me: WalkerId) -> bool {
        self.seats.get(&seat).is_some_and(|who| *who != me)
    }

    /// Everybody within some metres, in the frame of the person: who, their feet, their height.
    fn near(&self, me: WalkerId, w: &Walker, world: &WalkWorld, mut visit: impl FnMut(WalkerId, DVec3, f64)) {
        let Some(feet) = w.feet_in_world(world) else {
            return;
        };
        let (cx, cz) = cell(feet);
        for x in cx - 1..=cx + 1 {
            for (_, list) in self.cells.range((x, cz - 1)..=(x, cz + 1)) {
                for (_, n) in list
                    .iter()
                    .filter(|(at, n)| n.id != me && at.distance_squared(feet) < 4.0)
                {
                    let there = if n.frame == w.frame {
                        Some(n.feet)
                    } else {
                        world.relative(n.frame, w.frame).map(|r| r.to_parent(n.feet))
                    };
                    if let Some(there) = there {
                        visit(n.id, there, n.height);
                    }
                }
            }
        }
    }

    /// `velocity` is where the person is going, without anybody else.
    pub(crate) fn steer(&self, me: WalkerId, w: &Walker, world: &WalkWorld, velocity: DVec2) -> Steering {
        let mut out = Steering {
            velocity,
            ..Steering::default()
        };
        if self.cells.is_empty() {
            return out;
        }
        // 1 is as hard as people get, 0 lets one through
        let firmness = 1.0 - ((w.squeeze - PATIENCE) / SQUEEZE).clamp(0.0, 1.0);
        self.near(me, w, world, |id, feet, height| {
            if feet.y > w.position.y + w.height || feet.y + height < w.position.y {
                return;
            }
            let apart = flat(w.position - feet);
            let distance = apart.length();
            if distance >= PERSONAL_SPACE {
                return;
            }
            let away = if distance > 1e-6 {
                apart / distance
            } else if me < id {
                DVec2::X
            } else {
                -DVec2::X
            };
            out.nudge += away * (PART * firmness * (1.0 - distance / PERSONAL_SPACE).sqrt());
            out.held_up |= velocity.dot(away) < -0.05;
            let into = -out.velocity.dot(away);
            if into > 0.0 {
                out.velocity += away * (into * firmness);
                // two who meet head-on would stand forever; both keep to their right
                let right = away.perp();
                if out.velocity.length() < 0.5 * into {
                    out.velocity += right * (0.6 * into * firmness);
                }
            }
        });
        out.nudge = out.nudge.clamp_length_max(PART);
        out
    }

    /// Whether anybody stands in a doorway, so that the door may stop and open again.
    pub fn in_doorway(
        &self,
        world: &WalkWorld,
        vehicle: rsz_core::VehicleId,
        opening: usize,
        body: &Body,
    ) -> bool {
        let Some((v, o)) = world
            .vehicle(vehicle)
            .and_then(|v| Some((v, v.walk().openings.get(opening)?)))
        else {
            return false;
        };
        let middle = v.motion().pose.to_parent(o.center);
        let (cx, cz) = cell(middle);
        (cx - 1..=cx + 1).any(|x| {
            self.cells.range((x, cz - 1)..=(x, cz + 1)).any(|(_, list)| {
                list.iter().any(|(feet, n)| {
                    let to = v.motion().pose.to_local(*feet) - o.center;
                    flat(to).dot(o.outward).abs() < body.radius
                        && flat(to).dot(o.along()).abs() < o.width * 0.5 + body.radius
                        && to.y < o.height
                        && to.y + n.height > 0.0
                })
            })
        })
    }

    /// How a door between rooms is to be shown: how far open, from 0 to 1, and which way its leaf swings: 1 along
    /// [`Opening::outward`](crate::vehicle::Opening::outward), -1 against it. It opens for whoever comes near, and away from them.
    pub fn interior_door(
        &self,
        world: &WalkWorld,
        vehicle: rsz_core::VehicleId,
        opening: usize,
    ) -> (f64, f64) {
        const OPEN: f64 = 0.7;
        const SHUT: f64 = 1.3;
        let Some((v, o)) = world
            .vehicle(vehicle)
            .and_then(|v| Some((v, v.walk().openings.get(opening)?)))
        else {
            return (0.0, 1.0);
        };
        let pose = v.motion().pose;
        let (cx, cz) = cell(pose.to_parent(o.center));
        let mut closest = (SHUT, 1.0);
        for x in cx - 1..=cx + 1 {
            for (_, list) in self.cells.range((x, cz - 1)..=(x, cz + 1)) {
                for (feet, _) in list {
                    let p = pose.to_local(*feet);
                    let far = o.distance(p);
                    if far < closest.0 && (p.y - o.center.y).abs() < 1.0 {
                        let side = flat(p - o.center).dot(o.outward);
                        closest = (far, if side > 0.0 { -1.0 } else { 1.0 });
                    }
                }
            }
        }
        (((SHUT - closest.0) / (SHUT - OPEN)).clamp(0.0, 1.0), closest.1)
    }

    /// The people within some metres of a place in the world, for names over heads and the like.
    pub fn around(&self, place: DVec3, reach: f64) -> Vec<WalkerId> {
        let (from, to) = (
            cell(place - lift(DVec2::splat(reach), 0.0)),
            cell(place + lift(DVec2::splat(reach), 0.0)),
        );
        let mut found: Vec<WalkerId> = self
            .cells
            .iter()
            .filter(|((x, z), _)| (from.0..=to.0).contains(x) && (from.1..=to.1).contains(z))
            .flat_map(|(_, list)| list)
            .filter(|(at, _)| at.distance(place) <= reach)
            .map(|(_, n)| n.id)
            .collect();
        found.sort_unstable();
        found
    }
}

/// How long somebody has been held up, after a step.
pub(crate) fn patience(before: f64, held_up: bool, h: f64) -> f64 {
    if held_up {
        (before + h).min(PATIENCE + SQUEEZE + 0.3)
    } else {
        (before - h).max(0.0)
    }
}
