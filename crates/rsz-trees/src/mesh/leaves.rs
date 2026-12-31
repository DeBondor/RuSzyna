// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemesh.cpp
//! Where the leaves and the sprays of needles grow, and how the crown shades them.

use rsz_core::glam::Vec3;

use super::{Builder, PartKind};
use crate::math::{TreeRng, square_to, turned, unit, unit_or};
use crate::skeleton::Node;
use crate::species::Foliage;

/// The turn between two leaves of a spiral, radians.
const GOLDEN_ANGLE: f32 = 2.399_963_2;

/// One leaf, tuft or spray of needles to be made.
#[derive(Clone, Copy)]
pub(super) struct Leaf {
    pub(super) base: Vec3,
    pub(super) along: Vec3,
    pub(super) face: Vec3,
    pub(super) twig: Vec3,
    pub(super) size: f32,
    pub(super) rank: f32,
    pub(super) phase: f32,
    pub(super) shade: f32,
    pub(super) outward: Vec3,
    pub(super) bone: u8,
}

impl Default for Leaf {
    fn default() -> Self {
        Self {
            base: Vec3::ZERO,
            along: Vec3::Y,
            face: Vec3::Y,
            twig: Vec3::Y,
            size: 0.1,
            rank: 0.0,
            phase: 0.0,
            shade: 1.0,
            outward: Vec3::Y,
            bone: 0,
        }
    }
}

#[derive(Clone, Copy)]
struct CrownBox {
    centre: Vec3,
    half: Vec3,
}

impl Builder<'_> {
    pub(super) fn leafy(&self, point: &Node) -> bool {
        point.parent >= 0 && !point.dead && point.order >= 1 && point.radius <= self.species.twig_radius
    }

    fn crown_of(&self) -> CrownBox {
        let mut low = Vec3::splat(f32::MAX);
        let mut high = Vec3::splat(f32::MIN);
        for point in &self.skeleton.nodes {
            if !self.leafy(point) {
                continue;
            }
            low = low.min(point.position);
            high = high.max(point.position);
        }
        if low.x > high.x {
            return CrownBox {
                centre: Vec3::ZERO,
                half: Vec3::ONE,
            };
        }
        CrownBox {
            centre: (low + high) * 0.5,
            half: ((high - low) * 0.5).max(Vec3::splat(0.3)),
        }
    }

    pub(super) fn fuller(&self) -> f32 {
        if !self.detailed || self.species.leaves.is_needles() {
            return 1.0;
        }
        (0.2 / self.species.leaf_size.max(0.01)).sqrt().clamp(1.25, 1.8)
    }

    pub(super) fn place_leaves(&mut self) -> Vec<Leaf> {
        let mut random = self.random.fork(0x1eaf);
        let points = &self.skeleton.nodes;
        let mut expected = 0.0_f32;
        for point in points {
            if self.leafy(point) {
                expected += point.position.distance(points[point.parent as usize].position)
                    * self.species.leaf_density;
            }
        }
        let tufts = if self.species.leaves == Foliage::NeedleTuft && !self.detail.clumps {
            0.6
        } else {
            1.0
        };
        let budget = (self.species.leaf_budget * self.detail.leaf_share * tufts).max(1.0);
        let keep = (budget / expected.max(1.0)).min(1.0);
        let enlarge = (1.0 / keep).sqrt().min(16.0) * self.detail.fuller * self.fuller();
        let crown = self.crown_of();
        let mut leaves = Vec::new();
        let mut turn = 0.0_f32;
        for point in points {
            if !self.leafy(point) {
                continue;
            }
            let parent = points[point.parent as usize];
            let span = point.position - parent.position;
            let count = (span.length() * self.species.leaf_density + random.unit()) as i32;
            for _ in 0..count {
                turn += GOLDEN_ANGLE;
                if !random.chance(keep) {
                    continue;
                }
                let base = parent.position + span * random.unit();
                let mut made = self.leaf_at(base, unit(span), turn, point.bone as u8, enlarge, &mut random);
                Self::light(&mut made, crown);
                leaves.push(made);
            }
        }
        leaves.sort_by(|a, b| a.rank.partial_cmp(&b.rank).unwrap_or(std::cmp::Ordering::Equal));
        leaves
    }

    fn light(leaf: &mut Leaf, crown: CrownBox) {
        let inside = (leaf.base - crown.centre) / crown.half;
        let depth = inside.length();
        leaf.outward = unit_or(inside / crown.half, Vec3::Y);
        let height = (inside.y * 0.5 + 0.5).clamp(0.0, 1.0);
        leaf.shade = (0.75 * depth.min(1.0) + 0.25 * height).clamp(0.0, 1.0);
    }

    pub(super) fn leaf_at(
        &self,
        base: Vec3,
        twig: Vec3,
        turn: f32,
        bone: u8,
        enlarge: f32,
        random: &mut TreeRng,
    ) -> Leaf {
        let across = square_to(twig);
        let radial = turned(across, twig, turn + random.spread(0.4));
        let (along, face) = if self.species.leaves.is_needles() {
            (twig, radial)
        } else {
            let along = unit(twig * 0.45 + radial * 0.85 - Vec3::Y * 0.25 + random.direction() * 0.25);
            let f = Vec3::Y * 0.6 + radial * 0.5 + random.direction() * 0.6;
            let face = unit_or(f - along * f.dot(along), radial);
            (along, face)
        };
        let size = self.species.leaf_size * enlarge * random.range(0.75, 1.25);
        let rank = random.unit();
        let phase = random.unit();
        Leaf {
            base,
            along,
            face,
            twig,
            size,
            rank,
            phase,
            shade: 1.0,
            outward: Vec3::Y,
            bone,
        }
    }

    pub(super) fn make_leaves(&mut self) {
        let leaves = self.place_leaves();
        let shaped_idx = if self.shaped {
            let idx = self.part_index(PartKind::ShapedLeaves, true);
            self.mesh.parts[idx].lit_as_crown = true;
            Some(idx)
        } else {
            None
        };
        let leaves_idx = self.part_index(PartKind::Leaves, true);
        self.mesh.parts[leaves_idx].lit_as_crown = true;
        let clumps = self.detail.clumps;
        let foliage = self.species.leaves;
        for placed in &leaves {
            if clumps {
                Self::clump(&mut self.mesh.parts[leaves_idx], placed, foliage, true);
                continue;
            }
            match foliage {
                Foliage::NeedleTuft => {
                    Self::needle_tuft(&mut self.mesh.parts[leaves_idx], placed);
                }
                Foliage::NeedleBrush => {
                    Self::needle_spray(&mut self.mesh.parts[leaves_idx], placed, foliage, false);
                }
                Foliage::NeedleFlat => {
                    Self::needle_spray(&mut self.mesh.parts[leaves_idx], placed, foliage, true);
                }
                _ => {
                    Self::leaf_blade(&mut self.mesh.parts[leaves_idx], placed, foliage);
                    if let Some(near_idx) = shaped_idx {
                        Self::shaped_blade(&mut self.mesh.parts[near_idx], placed, foliage);
                    }
                }
            }
        }
    }

    pub(super) fn make_twig_haze(&mut self) {
        let mut leaves = self.place_leaves();
        let twigs_idx = self.part_index(PartKind::Twigs, true);
        self.mesh.parts[twigs_idx].lit_as_crown = true;
        let foliage = self.species.leaves;
        for placed in &mut leaves {
            placed.size *= 0.6;
            Self::clump(&mut self.mesh.parts[twigs_idx], placed, foliage, false);
        }
    }
}
