// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeskeleton.cpp
//! What is made of the grown points: smoothed positions, radii, branches, dead ones, wind bones and the box round them.

use rsz_core::glam::Vec3;

use super::space::square;
use super::{BONES_MOST, Bone, Chain, Grower};

impl Grower<'_> {
    pub(super) fn smooth(&mut self) {
        let count = self.skeleton.nodes.len();
        let mut children = vec![0_i32; count];
        let mut child = vec![-1_i32; count];
        for (index, node) in self.skeleton.nodes.iter().enumerate() {
            let parent = node.parent;
            if parent >= 0 {
                children[parent as usize] += 1;
                child[parent as usize] = index as i32;
            }
        }
        let mut moved = vec![Vec3::ZERO; count];
        for _ in 0..2 {
            for index in 0..count {
                let point = self.skeleton.nodes[index];
                moved[index] = point.position;
                if point.parent < 0 || children[index] != 1 {
                    continue;
                }
                let parent_pos = self.skeleton.nodes[point.parent as usize].position;
                let child_pos = self.skeleton.nodes[child[index] as usize].position;
                moved[index] = point.position * 0.5 + (parent_pos + child_pos) * 0.25;
            }
            for (node, &pos) in self.skeleton.nodes.iter_mut().zip(&moved) {
                node.position = pos;
            }
        }
    }

    pub(super) fn set_radii(&mut self) {
        const TIP: f32 = 0.0035;
        let count = self.skeleton.nodes.len();
        let mut area = vec![0.0_f32; count];
        for index in (0..count).rev() {
            if area[index] <= 0.0 {
                area[index] = TIP * TIP;
            }
            let radius = area[index].sqrt() * 1.003;
            let point = &mut self.skeleton.nodes[index];
            point.radius = radius;
            let parent = point.parent;
            if parent >= 0 {
                area[parent as usize] += square(radius);
            }
        }
        let mut widest = 0.0_f32;
        for point in &self.skeleton.nodes {
            if point.parent < 0 {
                widest = widest.max(point.radius);
            }
        }
        let target = self.plan.base_radius.max(0.01);
        let scale = if widest > TIP {
            (target - TIP) / (widest - TIP)
        } else {
            1.0
        };
        for point in &mut self.skeleton.nodes {
            point.radius = (TIP + (point.radius - TIP) * scale).max(0.0025);
        }
    }

    pub(super) fn make_chains(&mut self) {
        let count = self.skeleton.nodes.len();
        let mut next = vec![-1_i32; count];
        for index in 0..count {
            let parent = self.skeleton.nodes[index].parent;
            if parent < 0 {
                continue;
            }
            let current = next[parent as usize];
            if current < 0 || self.skeleton.nodes[index].radius > self.skeleton.nodes[current as usize].radius
            {
                next[parent as usize] = index as i32;
            }
        }
        for index in 0..count {
            let parent = self.skeleton.nodes[index].parent;
            if parent >= 0 && next[parent as usize] == index as i32 {
                let p_chain = self.skeleton.nodes[parent as usize].chain;
                let p_order = self.skeleton.nodes[parent as usize].order;
                self.skeleton.nodes[index].chain = p_chain;
                self.skeleton.nodes[index].order = p_order;
                self.skeleton.chains[p_chain as usize].nodes.push(index as i32);
                continue;
            }
            let order = if parent < 0 {
                0
            } else {
                self.skeleton.nodes[parent as usize].order + 1
            };
            let chain_index = self.skeleton.chains.len() as i32;
            self.skeleton.chains.push(Chain {
                nodes: vec![index as i32],
                attached: parent,
                order,
                bone: -1,
            });
            self.skeleton.nodes[index].chain = chain_index;
            self.skeleton.nodes[index].order = order;
        }
    }

    pub(super) fn mark_dead(&mut self) {
        if self.tree.vitality >= 0.999 {
            return;
        }
        let mut random = self.random.fork(0xdead);
        let prob = (1.0 - self.tree.vitality) * 0.45;
        let dead: Vec<bool> = self
            .skeleton
            .chains
            .iter()
            .map(|chain| chain.order == 1 && random.chance(prob))
            .collect();
        for index in 0..self.skeleton.nodes.len() {
            let chain = self.skeleton.nodes[index].chain as usize;
            let parent = self.skeleton.nodes[index].parent;
            let parent_dead = parent >= 0 && self.skeleton.nodes[parent as usize].dead;
            self.skeleton.nodes[index].dead = dead[chain] || parent_dead;
        }
    }

    pub(super) fn make_bones(&mut self) {
        let mut stems = Vec::new();
        let mut branches = Vec::new();
        for (index, branch) in self.skeleton.chains.iter().enumerate() {
            if branch.order == 0 {
                stems.push(index);
            } else if branch.order <= 2 && branch.nodes.len() >= 3 {
                branches.push(index);
            }
        }
        let radius_of = |chain_idx: usize| -> f32 {
            self.skeleton.nodes[self.skeleton.chains[chain_idx].nodes[0] as usize].radius
        };
        branches.sort_by(|&left, &right| {
            let r_left = radius_of(left);
            let r_right = radius_of(right);
            if r_left > r_right {
                std::cmp::Ordering::Less
            } else if r_right > r_left {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        let mut pieces: Vec<Vec<i32>> = vec![Vec::new(); self.skeleton.chains.len()];
        let per_stem = if stems.len() == 1 { 3 } else { 2 };
        for stem in stems {
            let mut piece = 0;
            while piece < per_stem && self.skeleton.bones.len() < BONES_MOST {
                pieces[stem].push(self.skeleton.bones.len() as i32);
                self.skeleton.bones.push(Bone::default());
                piece += 1;
            }
        }
        for branch in branches {
            if self.skeleton.bones.len() >= BONES_MOST {
                break;
            }
            self.skeleton.chains[branch].bone = self.skeleton.bones.len() as i32;
            self.skeleton.bones.push(Bone {
                branch: true,
                ..Bone::default()
            });
        }
        self.assign_bones(&pieces);
        self.shape_bones();
    }

    pub(super) fn assign_bones(&mut self, pieces: &[Vec<i32>]) {
        for index in 0..self.skeleton.nodes.len() {
            let chain_idx = self.skeleton.nodes[index].chain as usize;
            let parent = self.skeleton.nodes[index].parent;
            let bone = if !pieces[chain_idx].is_empty() {
                let branch = &self.skeleton.chains[chain_idx];
                let position = branch.nodes.iter().position(|&n| n == index as i32).unwrap_or(0);
                let piece = position * pieces[chain_idx].len() / branch.nodes.len();
                pieces[chain_idx][piece]
            } else if self.skeleton.chains[chain_idx].bone >= 0 {
                self.skeleton.chains[chain_idx].bone
            } else if parent >= 0 {
                self.skeleton.nodes[parent as usize].bone
            } else {
                0
            };
            self.skeleton.nodes[index].bone = bone;
        }
    }

    pub(super) fn shape_bones(&mut self) {
        let mut started = vec![false; self.skeleton.bones.len()];
        for index in 0..self.skeleton.nodes.len() {
            let point = self.skeleton.nodes[index];
            let bone_idx = point.bone as usize;
            if !started[bone_idx] {
                started[bone_idx] = true;
                let from = if point.parent >= 0 { point.parent } else { -1 };
                let (pivot, parent_bone) = if from >= 0 {
                    let parent = self.skeleton.nodes[from as usize];
                    let pb = if parent.bone != point.bone {
                        parent.bone
                    } else {
                        -1
                    };
                    (parent.position, pb)
                } else {
                    (point.position, -1)
                };
                let bone = &mut self.skeleton.bones[bone_idx];
                bone.pivot = pivot;
                bone.parent = parent_bone;
                bone.radius = point.radius;
            }
            self.skeleton.bones[bone_idx].tip = point.position;
        }
        let trunk = self.plan.base_radius.max(0.01);
        for bone in &mut self.skeleton.bones {
            bone.stiffness = self.species.stiffness * square(bone.radius / trunk);
        }
    }

    pub(super) fn measure(&mut self) {
        if self.skeleton.nodes.is_empty() {
            self.skeleton.minimum = Vec3::ZERO;
            self.skeleton.maximum = Vec3::ZERO;
            return;
        }
        let mut low = Vec3::splat(1e9);
        let mut high = Vec3::splat(-1e9);
        for point in &self.skeleton.nodes {
            low = low.min(point.position - Vec3::splat(point.radius));
            high = high.max(point.position + Vec3::splat(point.radius));
        }
        self.skeleton.minimum = low;
        self.skeleton.maximum = high;
    }
}
