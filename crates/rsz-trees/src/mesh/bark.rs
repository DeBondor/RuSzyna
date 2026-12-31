// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemesh.cpp
//! The bark: the branches as tubes.

use rsz_core::glam::{Vec2, Vec3};

use super::{Builder, MeshPart, PartKind, TWO_PI, Vertex};
use crate::math::{cosine, sine, square_to, unit, unit_or};
use crate::skeleton::Chain;

/// Metres of bark one repeat of its texture covers.
const BARK_TILE: f32 = 0.6;

#[derive(Clone, Copy)]
struct RingPoint {
    position: Vec3,
    radius: f32,
    bone: u8,
}

impl Builder<'_> {
    fn points_of(&self, branch: &Chain) -> Vec<RingPoint> {
        let mut points = Vec::new();
        let first = self.skeleton.nodes[branch.nodes[0] as usize];
        if branch.attached >= 0 {
            let fork = self.skeleton.nodes[branch.attached as usize];
            points.push(RingPoint {
                position: fork.position,
                radius: first.radius,
                bone: fork.bone as u8,
            });
        } else {
            points.push(RingPoint {
                position: first.position - Vec3::Y * 0.3,
                radius: first.radius * 1.35,
                bone: first.bone as u8,
            });
        }
        let stride = (if first.radius < 0.02 { 3 } else { 1 }).max(self.detail.stride) as usize;
        for (step, &node_idx) in branch.nodes.iter().enumerate() {
            if step % stride != 0 && step + 1 != branch.nodes.len() {
                continue;
            }
            let point = self.skeleton.nodes[node_idx as usize];
            points.push(RingPoint {
                position: point.position,
                radius: point.radius,
                bone: point.bone as u8,
            });
        }
        if branch.attached < 0 && points.len() > 2 {
            points[1].radius *= 1.15;
        }
        points
    }

    pub(super) fn make_bark(&mut self) {
        let bark_idx = self.part_index(PartKind::Bark, false);
        let mut trunk = 0.0_f32;
        for branch in &self.skeleton.chains {
            if branch.order == 0 {
                trunk = trunk.max(self.skeleton.nodes[branch.nodes[0] as usize].radius);
            }
        }
        let thinnest = self.detail.thinnest.max(self.detail.thinnest_share * trunk);
        for index in 0..self.skeleton.chains.len() {
            let branch = &self.skeleton.chains[index];
            let radius = self.skeleton.nodes[branch.nodes[0] as usize].radius;
            if branch.order > 0 && radius < thinnest {
                continue;
            }
            let points = self.points_of(branch);
            if points.len() < 2 {
                continue;
            }
            let sides = ((3.0 + radius * 60.0) as i32).clamp(3, self.detail.sides_most);
            let order = branch.order;
            let phase = (index % 97) as f32 / 97.0;
            Self::tube(&mut self.mesh.parts[bark_idx], &points, sides, order, phase);
        }
    }

    fn tube(bark: &mut MeshPart, points: &[RingPoint], sides: i32, order: i32, phase: f32) {
        let count = points.len();
        let first_vertex = bark.vertices.len() as u32;
        let wraps = (TWO_PI * points[0].radius / BARK_TILE + 0.5).floor().max(1.0);
        let mut normal = Vec3::ZERO;
        let mut length = 0.0_f32;
        for index in 0..count {
            let point = points[index];
            let behind = points[index.saturating_sub(1)].position;
            let ahead = points[(index + 1).min(count - 1)].position;
            let along = unit(ahead - behind);
            normal = if index == 0 {
                square_to(along)
            } else {
                unit_or(normal - along * normal.dot(along), square_to(along))
            };
            let side = along.cross(normal);
            if index > 0 {
                length += point.position.distance(points[index - 1].position);
            }
            for step in 0..=sides {
                let angle = TWO_PI * step as f32 / sides as f32;
                let c = cosine(angle);
                let s = sine(angle);
                let outward = normal * c + side * s;
                bark.vertices.push(Vertex {
                    position: point.position + outward * point.radius,
                    normal: outward,
                    uv: Vec2::new(wraps * step as f32 / sides as f32, length / BARK_TILE),
                    tangent: (side * c - normal * s).extend(1.0),
                    bone: point.bone,
                    phase,
                    flex: (order as f32 * 0.25).min(1.0),
                    rank: 0.0,
                    shade: 1.0,
                    swing: 0.0,
                });
            }
        }
        let row = (sides + 1) as u32;
        for ring in 0..(count as u32 - 1) {
            for step in 0..(sides as u32) {
                let a = first_vertex + ring * row + step;
                let b = a + 1;
                let c = b + row;
                let d = a + row;
                Self::add_triangle(bark, a, b, c);
                Self::add_triangle(bark, a, c, d);
            }
        }
        let last = points[count - 1];
        let end_along = unit(last.position - points[count - 2].position);
        let tip = Vertex {
            position: last.position + end_along * (last.radius * 1.5),
            normal: end_along,
            uv: Vec2::new(0.5 * wraps, (length + last.radius) / BARK_TILE),
            bone: last.bone,
            phase,
            flex: (order as f32 * 0.25).min(1.0),
            ..Vertex::default()
        };
        let apex = Self::add_vertex(bark, tip);
        let last_ring = first_vertex + (count as u32 - 1) * row;
        for step in 0..(sides as u32) {
            Self::add_triangle(bark, last_ring + step, last_ring + step + 1, apex);
        }
    }
}
