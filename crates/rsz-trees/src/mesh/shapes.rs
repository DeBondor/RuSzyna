// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemesh.cpp
//! The shapes the foliage is drawn as: folded diamonds, outlined leaves, clumps, tufts and sprays of needles.

use rsz_core::glam::{Vec2, Vec3};

use super::detail::{blade_sides, widest_of};
use super::leaves::Leaf;
use super::{Builder, MeshPart, TWO_PI, Vertex};
use crate::math::{square_to, turned, unit, unit_or};
use crate::species::Foliage;

impl Builder<'_> {
    pub(super) fn lit_normal(leaf: &Leaf, own: Vec3) -> Vec3 {
        unit_or(leaf.outward * 0.5 + Vec3::Y * 0.4 + own * 0.2, Vec3::Y)
    }

    pub(super) fn leaf_vertex(leaf: &Leaf, position: Vec3, normal: Vec3, uv: Vec2, tangent: Vec3) -> Vertex {
        Vertex {
            position,
            normal: Self::lit_normal(leaf, normal),
            uv,
            tangent: tangent.extend(1.0),
            bone: leaf.bone,
            phase: leaf.phase,
            flex: 1.0,
            rank: leaf.rank,
            shade: leaf.shade,
            swing: 0.0,
        }
    }

    pub(super) fn atlas_uv(leaf: &Leaf, uv: Vec2) -> Vec2 {
        let cell = ((leaf.rank * 4.0) as i32).min(3);
        Vec2::new((cell % 2) as f32, (cell / 2) as f32) * 0.5
            + uv.clamp(Vec2::splat(0.02), Vec2::splat(0.98)) * 0.5
    }

    pub(super) fn clump_uv(leaf: &Leaf, uv: Vec2, atlas: bool) -> Vec2 {
        if atlas { Self::atlas_uv(leaf, uv) } else { uv }
    }

    pub(super) fn leaf_blade(part: &mut MeshPart, leaf: &Leaf, foliage: Foliage) {
        let widest = widest_of(foliage);
        let side = leaf.along.cross(leaf.face);
        const FOLD: f32 = 0.2;
        const CURL: f32 = 0.1;
        let stalk = leaf.base + leaf.along * (leaf.size * 0.1);
        let width = widest.half_width * leaf.size;
        let middle = stalk + leaf.along * (widest.along * leaf.size) + leaf.face * (FOLD * width);
        let tip = stalk + leaf.along * leaf.size - leaf.face * (CURL * leaf.size);
        let a = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                stalk,
                leaf.face,
                Self::atlas_uv(leaf, Vec2::new(0.5, 0.0)),
                side,
            ),
        );
        let b = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                middle + side * width,
                unit(leaf.face - side * FOLD),
                Self::atlas_uv(leaf, Vec2::new(0.5 + widest.half_width, widest.along)),
                side,
            ),
        );
        let c = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                tip,
                leaf.face,
                Self::atlas_uv(leaf, Vec2::new(0.5, 1.0)),
                side,
            ),
        );
        let d = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                middle - side * width,
                unit(leaf.face + side * FOLD),
                Self::atlas_uv(leaf, Vec2::new(0.5 - widest.half_width, widest.along)),
                side,
            ),
        );
        Self::add_triangle(part, a, b, c);
        Self::add_triangle(part, a, c, d);
    }

    pub(super) fn shaped_blade(into: &mut MeshPart, placed: &Leaf, foliage: Foliage) {
        let sides = blade_sides(foliage);
        let side = placed.along.cross(placed.face);
        const FOLD: f32 = 0.2;
        const CURL: f32 = 0.1;
        let stalk = placed.base + placed.along * (placed.size * 0.1);
        let tip = stalk + placed.along * placed.size - placed.face * (CURL * placed.size);
        let first = Self::add_vertex(
            into,
            Self::leaf_vertex(
                placed,
                stalk,
                placed.face,
                Self::atlas_uv(placed, Vec2::new(0.5, 0.0)),
                side,
            ),
        );
        let mut right = first;
        let mut left = first;
        for point in sides {
            let width = point.half_width * placed.size;
            let middle = stalk + placed.along * (point.along * placed.size) + placed.face * (FOLD * width);
            let next_right = Self::add_vertex(
                into,
                Self::leaf_vertex(
                    placed,
                    middle + side * width,
                    unit(placed.face - side * FOLD),
                    Self::atlas_uv(placed, Vec2::new(0.5 + point.half_width, point.along)),
                    side,
                ),
            );
            let next_left = Self::add_vertex(
                into,
                Self::leaf_vertex(
                    placed,
                    middle - side * width,
                    unit(placed.face + side * FOLD),
                    Self::atlas_uv(placed, Vec2::new(0.5 - point.half_width, point.along)),
                    side,
                ),
            );
            if right == first {
                Self::add_triangle(into, first, next_right, next_left);
            } else {
                Self::add_triangle(into, left, right, next_right);
                Self::add_triangle(into, left, next_right, next_left);
            }
            right = next_right;
            left = next_left;
        }
        let last = Self::add_vertex(
            into,
            Self::leaf_vertex(
                placed,
                tip,
                placed.face,
                Self::atlas_uv(placed, Vec2::new(0.5, 1.0)),
                side,
            ),
        );
        Self::add_triangle(into, left, right, last);
    }

    pub(super) fn clump_half(foliage: Foliage) -> f32 {
        match foliage {
            Foliage::NeedleBrush | Foliage::NeedleFlat => 1.5,
            Foliage::NeedleTuft => 0.55,
            _ => (widest_of(foliage).half_width / 1.6).sqrt(),
        }
    }

    pub(super) fn clump(part: &mut MeshPart, leaf: &Leaf, foliage: Foliage, atlas: bool) {
        let face = unit_or(leaf.outward * 0.7 + Vec3::Y * 0.3 + leaf.face * 0.3, Vec3::Y);
        let along = unit_or(leaf.along - face * leaf.along.dot(face), square_to(face));
        let side = along.cross(face);
        let half = leaf.size * Self::clump_half(foliage);
        let width = half * 0.8;
        let a = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                leaf.base - along * half,
                face,
                Self::clump_uv(leaf, Vec2::new(0.3, 0.12), atlas),
                side,
            ),
        );
        let b = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                leaf.base + side * width + face * (half * 0.15),
                face,
                Self::clump_uv(leaf, Vec2::new(0.82, 0.5), atlas),
                side,
            ),
        );
        let c = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                leaf.base + along * half,
                face,
                Self::clump_uv(leaf, Vec2::new(0.7, 0.88), atlas),
                side,
            ),
        );
        let d = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                leaf.base - side * width + face * (half * 0.15),
                face,
                Self::clump_uv(leaf, Vec2::new(0.18, 0.5), atlas),
                side,
            ),
        );
        Self::add_triangle(part, a, b, c);
        Self::add_triangle(part, a, c, d);
    }

    pub(super) fn diamond(
        part: &mut MeshPart,
        leaf: &Leaf,
        foot: Vec3,
        along: Vec3,
        face: Vec3,
        length: f32,
        width: f32,
    ) {
        let side = unit_or(along.cross(face), square_to(along));
        let middle = foot + along * (length * 0.45);
        let a = Self::add_vertex(
            part,
            Self::leaf_vertex(leaf, foot, face, Self::atlas_uv(leaf, Vec2::new(0.5, 0.0)), side),
        );
        let b = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                middle + side * (width * 0.5),
                face,
                Self::atlas_uv(leaf, Vec2::new(1.0, 0.45)),
                side,
            ),
        );
        let c = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                foot + along * length,
                face,
                Self::atlas_uv(leaf, Vec2::new(0.5, 1.0)),
                side,
            ),
        );
        let d = Self::add_vertex(
            part,
            Self::leaf_vertex(
                leaf,
                middle - side * (width * 0.5),
                face,
                Self::atlas_uv(leaf, Vec2::new(0.0, 0.45)),
                side,
            ),
        );
        Self::add_triangle(part, a, b, c);
        Self::add_triangle(part, a, c, d);
    }

    pub(super) fn needle_tuft(part: &mut MeshPart, leaf: &Leaf) {
        const BUNDLES: i32 = 5;
        const SPREAD: f32 = 0.8;
        let along = unit_or(leaf.twig * 0.8 + Vec3::Y * 0.2, leaf.twig);
        let across = turned(square_to(along), along, leaf.phase * TWO_PI);
        let length = leaf.size * 1.1;
        let width = leaf.size * 0.12;
        for index in 0..BUNDLES {
            let out = turned(across, along, TWO_PI * index as f32 / BUNDLES as f32);
            let direction = unit_or(along + out * SPREAD, along);
            let tangent = unit_or(along.cross(out), square_to(direction));
            let face = unit_or(tangent.cross(direction), out);
            let a = Self::add_vertex(
                part,
                Self::leaf_vertex(
                    leaf,
                    leaf.base - tangent * (width * 0.5),
                    face,
                    Self::atlas_uv(leaf, Vec2::new(0.35, 0.0)),
                    tangent,
                ),
            );
            let b = Self::add_vertex(
                part,
                Self::leaf_vertex(
                    leaf,
                    leaf.base + tangent * (width * 0.5),
                    face,
                    Self::atlas_uv(leaf, Vec2::new(0.65, 0.0)),
                    tangent,
                ),
            );
            let c = Self::add_vertex(
                part,
                Self::leaf_vertex(
                    leaf,
                    leaf.base + direction * length,
                    face,
                    Self::atlas_uv(leaf, Vec2::new(0.5, 1.0)),
                    tangent,
                ),
            );
            Self::add_triangle(part, a, b, c);
        }
    }

    pub(super) fn spray_length(foliage: Foliage) -> f32 {
        if matches!(foliage, Foliage::NeedleBrush | Foliage::NeedleFlat) {
            4.0
        } else {
            1.0
        }
    }

    pub(super) fn needle_spray(part: &mut MeshPart, leaf: &Leaf, foliage: Foliage, flat: bool) {
        let length = leaf.size * Self::spray_length(foliage);
        let along = unit_or(leaf.twig - Vec3::Y * 0.25, leaf.twig);
        let face = if flat {
            unit_or(Vec3::Y - along * Vec3::Y.dot(along), leaf.face)
        } else {
            leaf.face
        };
        Self::diamond(
            part,
            leaf,
            leaf.base - along * (length * 0.3),
            along,
            face,
            length,
            length * if flat { 0.55 } else { 0.45 },
        );
    }
}
