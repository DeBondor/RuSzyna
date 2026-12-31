// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldgeometry.cpp, world/levelgeometry.h
//! The plane of a scenery as seen from the world of a body, and the world as seen from a place in it.

use rsz_core::glam::{DMat3, DVec2, DVec3, Vec3};

use super::body::Body;
use crate::Vertex;

/// The world in the axes at a place, around that place: what is made in them as on the plane is turned back into the world after. A
/// place is seen at the origin plus the frame times its offset, so what is subtracted from the origin is in the local axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The place, which stays where it is.
    pub origin: DVec3,
    /// Turns vectors of the world into the local axes.
    pub frame: DMat3,
}

impl View {
    /// From a place on a body. `None` on the plane, which needs none.
    pub fn new(body: &Body, origin: DVec3) -> Option<Self> {
        body.is_curved().then(|| Self {
            origin,
            frame: body.local_frame(origin),
        })
    }

    /// A place of the world as seen.
    pub fn point(&self, world: DVec3) -> DVec3 {
        self.origin + self.frame * (world - self.origin)
    }

    /// A vector of the world as seen.
    pub fn vector(&self, world: DVec3) -> DVec3 {
        self.frame * world
    }

    /// The place of the world which is seen there.
    pub fn world_point(&self, seen: DVec3) -> DVec3 {
        self.origin + self.frame.transpose() * (seen - self.origin)
    }

    /// The vector of the world which is seen so.
    pub fn world_vector(&self, seen: DVec3) -> DVec3 {
        self.frame.transpose() * seen
    }

    /// Turns vertices made in the view, counted from its origin, into the axes of the world.
    pub fn turn_to_world(&self, vertices: &mut [Vertex]) {
        let turn = self.frame.transpose().as_mat3();
        for vertex in vertices {
            vertex.position = (turn * Vec3::from(vertex.position)).to_array();
            vertex.normal = (turn * Vec3::from(vertex.normal)).to_array();
        }
    }
}

/// The plane fields are laid over the scenery in and maps are drawn in: on a body the one which touches it at an anchor, on the plane
/// the world itself, to the bit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    body: Body,
    anchor: DVec3,
    frame: DMat3,
}

impl Plan {
    /// At an anchor, in the axes of the body there.
    pub fn new(body: Body, anchor: DVec3) -> Self {
        Self::with_frame(body, anchor, body.local_frame(anchor))
    }

    /// At an anchor in axes of its own: those of the scenery there, whatever its north. The rows of the frame are these axes in the world.
    pub fn with_frame(body: Body, anchor: DVec3, frame: DMat3) -> Self {
        Self { body, anchor, frame }
    }

    /// The body.
    pub fn body(&self) -> &Body {
        &self.body
    }

    /// A place of the world in the plan.
    pub fn point(&self, world: DVec3) -> DVec3 {
        if self.body.is_curved() {
            self.frame * (world - self.anchor)
        } else {
            world
        }
    }

    /// A vector of the world in the axes of the plan.
    pub fn vector(&self, world: DVec3) -> DVec3 {
        if self.body.is_curved() {
            self.frame * world
        } else {
            world
        }
    }

    /// The place in the world of a point of the plan, on the plane which touches the body.
    pub fn world_point(&self, plan: DVec3) -> DVec3 {
        if self.body.is_curved() {
            self.anchor + self.frame.transpose() * plan
        } else {
            plan
        }
    }

    /// A vector of the plan in the world.
    pub fn world_vector(&self, plan: DVec3) -> DVec3 {
        if self.body.is_curved() {
            self.frame.transpose() * plan
        } else {
            plan
        }
    }

    /// The dot product of the level parts of two vectors of the world.
    pub fn dot(&self, a: DVec3, b: DVec3) -> f64 {
        let (a, b) = (self.vector(a), self.vector(b));
        a.x * b.x + a.z * b.z
    }

    /// A place picked on a map: under it on the body, and as high over that as its `y` says.
    pub fn on_body(&self, plan: DVec3) -> DVec3 {
        if !self.body.is_curved() {
            return plan;
        }
        let below = self.world_point(DVec3::new(plan.x, 0.0, plan.z));
        let ground = self.body.surface_along(below);
        ground + plan.y * self.body.up(ground)
    }

    /// The axes of the scenery at a place in the world, for a model put there while the scenery is played: the columns are the ways
    /// west, up and to the north of the plan, made level there.
    pub fn axes(&self, world: DVec3) -> DMat3 {
        if !self.body.is_curved() {
            return DMat3::IDENTITY;
        }
        let up = self.body.up(world);
        let ahead = self.world_vector(DVec3::Z);
        let north = (ahead - up * ahead.dot(up)).normalize();
        DMat3::from_cols(up.cross(north), up, north)
    }

    /// A direction on the ground, x and z of the plan, as a vector which lies level at a place in the world and is as long.
    pub fn level(&self, world: DVec3, direction: DVec2) -> DVec3 {
        let flat = DVec3::new(direction.x, 0.0, direction.y);
        if !self.body.is_curved() {
            return flat;
        }
        let level = self.body.level(world, self.world_vector(flat));
        let length = level.length();
        if length > 0.0 {
            level * (direction.length() / length)
        } else {
            level
        }
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
