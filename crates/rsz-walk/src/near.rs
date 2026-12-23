// SPDX-License-Identifier: MPL-2.0
//! Everything a person could touch in one step, gathered into the frame the person is in.
//!
//! What belongs to that frame is taken as it is, without going through the world: somebody standing in a coach meets the very
//! same numbers at 160 km/h as at a stop, and so doesn't move by a hair.

use crate::geom::{Aabb, flat, inverse, lift, up_normal};
use crate::mesh::Surface;
use crate::vehicle::OpeningKind;
use crate::world::{Vehicle, WalkWorld};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame, Pose, VehicleId};

/// Whose a surface is, which decides the frame of a person standing on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owner {
    Ground,
    Vehicle(VehicleId),
    /// A number in [`Surroundings::bridges`].
    Bridge(usize),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct NearTriangle {
    pub points: [DVec3; 3],
    pub normal: DVec3,
    pub surface: Surface,
    pub owner: Owner,
    /// The box around it seen from above.
    pub flat: (DVec2, DVec2),
}

impl NearTriangle {
    /// Whether any of it may be this close to a place seen from above. Says no to most triangles at once.
    pub fn may_reach(&self, at: DVec2, far: f64) -> bool {
        at.cmpge(self.flat.0 - far).all() && at.cmple(self.flat.1 + far).all()
    }
}

/// A doorway with whatever stands in it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NearDoor {
    pub center: DVec3,
    pub outward: DVec2,
    pub along: DVec2,
    pub half: f64,
    pub height: f64,
    /// The free part of it, along [`Self::along`].
    pub gap: (f64, f64),
}

impl NearDoor {
    /// How far a place is out of the doorway, and how far along it.
    pub fn local(&self, p: DVec2) -> DVec2 {
        let to = p - flat(self.center);
        DVec2::new(to.dot(self.outward), to.dot(self.along))
    }

    /// Whether a body with the feet at a height reaches into the doorway.
    pub fn at_height(&self, feet: f64, height: f64) -> bool {
        feet < self.center.y + self.height && feet + height > self.center.y
    }

    /// The parts of it a leaf stands in.
    pub fn leaves(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        let wide = self.half + 0.02;
        let at = |a: f64| flat(self.center) + self.along * a;
        [(-wide, self.gap.0), (self.gap.1, wide)]
            .into_iter()
            .filter(move |(from, to)| to - from > 0.021)
            .map(move |(from, to)| (at(from), at(to)))
    }
}

/// The bridge of a gangway in the frame of the person.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NearBridge {
    pub bridge: crate::world::Bridge,
}

#[derive(Debug)]
pub(crate) struct Surroundings {
    /// The frame everything here is in.
    pub frame: Frame,
    pub triangles: Vec<NearTriangle>,
    pub doors: Vec<NearDoor>,
    pub bridges: Vec<NearBridge>,
}

/// Outside is taken into account this close to an open door.
const DOORWAY: f64 = 1.3;

impl Surroundings {
    pub fn empty(frame: Frame) -> Self {
        Self {
            frame,
            triangles: Vec::new(),
            doors: Vec::new(),
            bridges: Vec::new(),
        }
    }

    /// `region` is the space the person may touch, in the frame of the person.
    pub fn gather(world: &WalkWorld, frame: Frame, feet: DVec3, region: &Aabb) -> Self {
        let mut near = Self::empty(frame);
        let own = match frame {
            Frame::Vehicle(id) => world.vehicle(id).map(|v| (id, v)),
            Frame::World => None,
        };
        let mut outside = true;
        if let Some((id, v)) = own {
            near.vehicle(id, v, None, region);
            near.gangways(world, id, v, frame, feet);
            // whatever the scenery pokes into a closed coach, it isn't there for the people in it
            outside = !v.walk.grid.is_inside(feet)
                || v.walk.openings.iter().enumerate().any(|(i, o)| {
                    matches!(o.kind, OpeningKind::Side(_) | OpeningKind::Manual)
                        && v.openness(i) > 0.0
                        && o.distance(feet) < DOORWAY
                });
        }
        if !outside {
            return near;
        }
        let pose = match own {
            Some((_, v)) => v.motion.pose,
            None => Pose::IDENTITY,
        };
        let to_frame = inverse(&pose);
        let region_out = region.to_parent(&pose);
        world.ground().near(&region_out, |chunk| {
            let origin = chunk.origin();
            let local = Aabb::new(region_out.min - origin, region_out.max - origin);
            chunk.mesh().near(&local, |t| {
                let points = t.corners().map(|p| {
                    if own.is_some() {
                        to_frame.to_parent(p + origin)
                    } else {
                        p + origin
                    }
                });
                near.push(points, t.surface, Owner::Ground);
            });
        });
        let already: Vec<VehicleId> = own
            .iter()
            .map(|o| o.0)
            .chain(near.bridges.iter().flat_map(|b| b.bridge.vehicles))
            .collect();
        world.vehicles_near(&region_out, |id, v| {
            if already.contains(&id) {
                return;
            }
            if let Some(relative) = world.relative(Frame::Vehicle(id), frame) {
                near.vehicle(id, v, Some(&relative), region);
                if own.is_none() {
                    near.gangways(world, id, v, frame, feet);
                }
            }
        });
        near
    }

    pub fn push(&mut self, points: [DVec3; 3], surface: Surface, owner: Owner) {
        if let Some(normal) = up_normal(&points) {
            let [a, b, c] = points.map(flat);
            self.triangles.push(NearTriangle {
                points,
                normal,
                surface,
                owner,
                flat: (a.min(b).min(c), a.max(b).max(c)),
            });
        }
    }

    /// `relative` is the pose of the vehicle in the frame of the person, `None` when it is that frame.
    fn vehicle(&mut self, id: VehicleId, v: &Vehicle, relative: Option<&Pose>, region: &Aabb) {
        let local = relative.map_or(*region, |r| region.to_parent(&inverse(r)));
        let to = |p: DVec3| relative.map_or(p, |r| r.to_parent(p));
        v.walk.mesh.near(&local, |t| {
            self.push(t.corners().map(to), t.surface, Owner::Vehicle(id));
        });
        let turn = |d: DVec2| relative.map_or(d, |r| flat(r.rotation * lift(d, 0.0)).normalize_or(d));
        for (i, o) in v.walk.openings.iter().enumerate() {
            let room = Aabb::new(o.center, o.center + DVec3::Y * o.height)
                .inflate(DVec3::splat(o.width * 0.5 + 0.1));
            if !o.closes() || !room.intersects(&local) {
                continue;
            }
            let outward = turn(o.outward);
            self.doors.push(NearDoor {
                center: to(o.center),
                outward,
                along: outward.perp(),
                half: o.width * 0.5,
                height: o.height,
                gap: o.gap(v.openness(i)),
            });
        }
    }

    /// The bridges at the ends of a vehicle, with the vehicles behind them when they lead out of the frame of the person.
    fn gangways(&mut self, world: &WalkWorld, id: VehicleId, v: &Vehicle, frame: Frame, feet: DVec3) {
        for end in End::BOTH {
            let (Some((other, _)), Some((_, o))) = (v.coupled(end), v.walk.gangway(end)) else {
                continue;
            };
            let feet_there = world
                .relative(frame, Frame::Vehicle(id))
                .map_or(feet, |r| r.to_parent(feet));
            if o.distance(feet_there) > 2.5
                || self
                    .bridges
                    .iter()
                    .any(|b| b.bridge.vehicles == [id.min(other), id.max(other)])
            {
                continue;
            }
            let Some(bridge) = world.bridge(id, end, frame) else {
                continue;
            };
            let owner = Owner::Bridge(self.bridges.len());
            let [a, b, c, d] = bridge.corners;
            self.push([a, b, d], Surface::Floor, owner);
            self.push([a, d, c], Surface::Floor, owner);
            let up = DVec3::Y * bridge.height;
            for (p, q) in [(a, c), (b, d)] {
                self.push([p, q, q + up], Surface::Barrier, owner);
                self.push([p, q + up, p + up], Surface::Barrier, owner);
            }
            self.bridges.push(NearBridge { bridge });
            if frame == Frame::Vehicle(id)
                && let (Some(next), Some(relative)) =
                    (world.vehicle(other), world.relative(Frame::Vehicle(other), frame))
            {
                let reach = Aabb::new(feet, feet).inflate(DVec3::new(1.5, 2.5, 1.5));
                self.vehicle(other, next, Some(&relative), &reach);
            }
        }
    }
}
