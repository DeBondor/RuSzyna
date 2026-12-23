// SPDX-License-Identifier: MPL-2.0
//! Tubes and thin plates the figures are made of.

use rsz_core::glam::Vec3;

use super::{Mesh, Vertex};

pub(super) type Color = [f32; 3];

/// Corners of a ring of a tube.
const SIDES: usize = 10;

/// A ring of a tube.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ring {
    pub(super) at: Vec3,
    /// Half its width and half its height.
    pub(super) wide: f32,
    pub(super) high: f32,
    pub(super) top: Color,
    pub(super) bottom: Color,
}

pub(super) fn ring(at: Vec3, wide: f32, high: f32, color: Color) -> Ring {
    Ring {
        at,
        wide,
        high,
        top: color,
        bottom: color,
    }
}

fn blend(a: Color, b: Color, share: f32) -> Color {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share)
}

impl Mesh {
    fn next(&self) -> u16 {
        self.vertices.len() as u16
    }

    fn vertex(&mut self, position: Vec3, normal: Vec3, color: Color) {
        self.vertices.push(Vertex {
            position: position.to_array(),
            normal: normal.to_array(),
            color,
        });
    }

    /// A closed tube through the rings, `side` pointing to its left. The rings stand across the way between their neighbours.
    pub(super) fn tube(&mut self, rings: &[Ring], side: Vec3) {
        let first = self.next();
        let count = rings.len();
        let along = |i: usize| {
            let (before, after) = (rings[i.saturating_sub(1)].at, rings[(i + 1).min(count - 1)].at);
            (after - before).normalize_or(Vec3::Z)
        };
        for (i, ring) in rings.iter().enumerate() {
            let left = (side - along(i) * side.dot(along(i))).normalize_or(Vec3::X);
            let up = along(i).cross(left);
            for corner in 0..SIDES {
                let (sin, cos) = (corner as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
                let position = ring.at + left * (cos * ring.wide) + up * (sin * ring.high);
                let color = blend(ring.bottom, ring.top, (sin * 0.9 + 0.5).clamp(0.0, 1.0));
                self.vertex(position, Vec3::ZERO, color);
            }
        }
        for i in 0..count - 1 {
            for corner in 0..SIDES {
                let next = (corner + 1) % SIDES;
                let at = |ring: usize, corner: usize| first + (ring * SIDES + corner) as u16;
                let (a, b, c, d) = (at(i, corner), at(i, next), at(i + 1, corner), at(i + 1, next));
                self.indices.extend([a, b, d, a, d, c]);
            }
        }
        // the ends are closed round
        for (i, out) in [(0, -1.0), (count - 1, 1.0)] {
            let ring = rings[i];
            let tip = self.next();
            let far = ring.at + along(i) * (out * ring.wide.min(ring.high) * 0.5);
            self.vertex(far, Vec3::ZERO, blend(ring.bottom, ring.top, 0.5));
            for corner in 0..SIDES {
                let at = |corner: usize| first + (i * SIDES + corner % SIDES) as u16;
                let (a, b) = (at(corner), at(corner + 1));
                self.indices
                    .extend(if out > 0.0 { [a, b, tip] } else { [b, a, tip] });
            }
        }
        self.smooth(usize::from(first));
    }

    /// Normals of the vertices from `first` on out of the triangles they are in, the big ones counting the more.
    fn smooth(&mut self, first: usize) {
        let start = self
            .indices
            .iter()
            .rposition(|index| usize::from(*index) < first)
            .map_or(0, |i| i + 1);
        for triangle in self.indices[start..].as_chunks::<3>().0 {
            let corners = [0, 1, 2].map(|i| Vec3::from(self.vertices[usize::from(triangle[i])].position));
            let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            for index in triangle {
                let sum = &mut self.vertices[usize::from(*index)].normal;
                *sum = (Vec3::from(*sum) + normal).to_array();
            }
        }
        for vertex in &mut self.vertices[first..] {
            vertex.normal = Vec3::from(vertex.normal).normalize_or(Vec3::Y).to_array();
        }
    }

    /// A thin plate seen from both sides: a fan around its first corner.
    pub(super) fn plate(&mut self, corners: &[(Vec3, Color)]) {
        let mut normal = Vec3::ZERO;
        for pair in corners[1..].windows(2) {
            normal += (pair[0].0 - corners[0].0).cross(pair[1].0 - corners[0].0);
        }
        let normal = normal.normalize_or(Vec3::Y);
        for out in [normal, -normal] {
            let first = self.next();
            for (position, color) in corners {
                self.vertex(*position, out, *color);
            }
            for i in 1..corners.len() as u16 - 1 {
                let (a, b, c) = (first, first + i, first + i + 1);
                self.indices
                    .extend(if out == normal { [a, b, c] } else { [a, c, b] });
            }
        }
    }
}

/// The colour of 0xRRGGBB as it is on a screen, linear.
pub(super) const fn color(rgb: u32) -> Color {
    const fn linear(value: u32) -> f32 {
        // near enough to the curve of sRGB
        let value = (value & 255) as f32 / 255.0;
        value * (value * (value * 0.305_306 + 0.682_171_1) + 0.012_522_878)
    }
    [linear(rgb >> 16), linear(rgb >> 8), linear(rgb)]
}
