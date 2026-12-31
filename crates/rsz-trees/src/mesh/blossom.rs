// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemesh.cpp
//! The flowers and the fruits at the ends of the twigs.

use rsz_core::glam::{Vec2, Vec3};

use super::leaves::Leaf;
use super::{Builder, MeshPart, PartKind, TWO_PI};
use crate::math::{TreeRng, cosine, sine, square_to, turned, unit};
use crate::skeleton::Node;

impl Builder<'_> {
    pub(super) fn tips(&self) -> Vec<usize> {
        let mut found = Vec::new();
        for (index, node) in self.skeleton.nodes.iter().enumerate() {
            if self.children[index] == 0 && self.leafy(node) {
                found.push(index);
            }
        }
        found
    }

    pub(super) fn make_flowers_and_fruits(&mut self) {
        if self.species.flower_size <= 0.0 && self.species.fruit_size <= 0.0 {
            return;
        }
        let mut random = self.random.fork(0xf10e);
        let ends = self.tips();
        let share = (self.detail.leaf_share * 2.0).min(1.0);
        let scale = (1.0 / share).sqrt().min(4.0);
        if self.species.flower_size > 0.0 {
            let flowers_idx = self.part_index(PartKind::Flowers, true);
            let keep = (2400.0 * share / (ends.len() as f32 * 3.0).max(1.0)).min(1.0);
            let flower_size = self.species.flower_size * scale;
            for &index in &ends {
                for _ in 0..3 {
                    if random.chance(keep) {
                        let point = self.skeleton.nodes[index];
                        Self::blossom(&mut self.mesh.parts[flowers_idx], point, flower_size, &mut random);
                    }
                }
            }
        }
        if self.species.fruit_size > 0.0 {
            let fruits_idx = self.part_index(PartKind::Fruits, false);
            let keep = (700.0 * share / (ends.len() as f32).max(1.0)).min(1.0);
            let fruit_size = self.species.fruit_size * scale.sqrt();
            for &index in &ends {
                if random.chance(keep) {
                    let point = self.skeleton.nodes[index];
                    Self::fruit(&mut self.mesh.parts[fruits_idx], point, fruit_size, &mut random);
                }
            }
        }
    }

    pub(super) fn blossom(part: &mut MeshPart, point: Node, size: f32, random: &mut TreeRng) {
        let centre = point.position + random.in_ball() * (size * 2.0);
        let face = unit(Vec3::Y + random.direction() * 0.6);
        let across = square_to(face);
        let petal = Leaf {
            bone: point.bone as u8,
            phase: random.unit(),
            rank: random.unit(),
            ..Leaf::default()
        };
        let middle = Self::add_vertex(
            part,
            Self::leaf_vertex(
                &petal,
                centre + face * (size * 0.15),
                face,
                Vec2::splat(0.5),
                across,
            ),
        );
        const COUNT: usize = 5;
        let mut rim = [0_u32; COUNT * 2];
        for (index, slot) in rim.iter_mut().enumerate() {
            let angle = TWO_PI * index as f32 / (COUNT * 2) as f32;
            let reach = if index % 2 == 0 { size } else { size * 0.45 };
            let direction = turned(across, face, angle);
            *slot = Self::add_vertex(
                part,
                Self::leaf_vertex(
                    &petal,
                    centre + direction * reach,
                    face,
                    Vec2::new(0.5 + 0.5 * cosine(angle), 0.5 + 0.5 * sine(angle)),
                    across,
                ),
            );
        }
        for index in 0..(COUNT * 2) {
            Self::add_triangle(part, middle, rim[index], rim[(index + 1) % (COUNT * 2)]);
        }
    }

    pub(super) fn fruit(part: &mut MeshPart, point: Node, size: f32, random: &mut TreeRng) {
        let centre = point.position - Vec3::Y * (size * 1.4) + random.in_ball() * size;
        let hanging = Leaf {
            bone: point.bone as u8,
            phase: random.unit(),
            rank: random.unit(),
            ..Leaf::default()
        };
        const CORNERS: [Vec3; 4] = [
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
        ];
        let top = Self::add_vertex(
            part,
            Self::leaf_vertex(
                &hanging,
                centre + Vec3::Y * size,
                Vec3::Y,
                Vec2::new(0.5, 1.0),
                CORNERS[0],
            ),
        );
        let bottom = Self::add_vertex(
            part,
            Self::leaf_vertex(
                &hanging,
                centre - Vec3::Y * (size * 1.1),
                -Vec3::Y,
                Vec2::new(0.5, 0.0),
                CORNERS[0],
            ),
        );
        let mut middle = [0_u32; 4];
        for (index, &corner) in CORNERS.iter().enumerate() {
            middle[index] = Self::add_vertex(
                part,
                Self::leaf_vertex(
                    &hanging,
                    centre + corner * size,
                    corner,
                    Vec2::new(0.25 * index as f32, 0.5),
                    Vec3::Y,
                ),
            );
        }
        for index in 0..CORNERS.len() {
            let next = (index + 1) % CORNERS.len();
            Self::add_triangle(part, top, middle[next], middle[index]);
            Self::add_triangle(part, bottom, middle[index], middle[next]);
        }
    }
}
