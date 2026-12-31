// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeskeleton.cpp
//! The growing of the branches: stems, space colonisation (Runions, Lane and Prusinkiewicz, 2007), whorls and twigs.

use rsz_core::glam::{Vec2, Vec3, Vec4};

use super::space::{Envelope, Grid};
use super::{Form, Grower, NODES_MOST, TWO_PI};
use crate::math::{TreeRng, cosine, radians, sine, turned, unit, unit_or};
use crate::species::Crown;

impl Grower<'_> {
    pub(super) fn add_stem(&mut self, foot: Vec3, initial_direction: Vec3, top: f32) -> i32 {
        let mut random = self.random.fork(0x57e3);
        let mut position = foot;
        let mut index = self.add(position, -1);
        self.stem[index as usize] = true;
        let mut direction = initial_direction;
        let wobble = self.species.trunk_wobble * 4.0;
        let mut steps = 0;
        while position.y < top && steps < 400 {
            steps += 1;
            let wx = random.spread(wobble);
            let wz = random.spread(wobble);
            direction = unit(direction + Vec3::new(wx, 0.0, wz) + (initial_direction - direction) * 0.35);
            position += direction * self.plan.segment;
            index = self.add(position, index);
            self.stem[index as usize] = true;
        }
        index
    }

    pub(super) fn add_stems(&mut self, top: f32) {
        self.plan.stems = self
            .random
            .integer(self.species.stems_min, self.species.stems_max);
        let start = self.random.unit() * TWO_PI;
        for stem in 0..self.plan.stems {
            let angle = start + TWO_PI * stem as f32 / self.plan.stems as f32 + self.random.spread(0.5);
            let outward = Vec3::new(cosine(angle), 0.0, sine(angle));
            let many = self.plan.stems > 1;
            let foot = if many {
                outward * self.random.range(0.03, 0.08) * self.plan.height
            } else {
                Vec3::ZERO
            };
            let lean = if many {
                self.species.stem_spread * self.random.range(0.6, 1.2)
            } else {
                0.0
            };
            let lx = self.random.spread(self.species.trunk_lean);
            let lz = self.random.spread(self.species.trunk_lean);
            let direction = unit(Vec3::Y + outward * lean + Vec3::new(lx, 0.0, lz) * 2.0);
            let stem_top = if many {
                top * self.random.range(0.7, 1.1)
            } else {
                top
            };
            self.add_stem(foot, direction, stem_top.max(self.plan.segment * 2.0));
        }
        self.plan.base_radius /= (self.plan.stems as f32).sqrt();
    }

    pub(super) fn envelope_of(&mut self) -> Envelope {
        let mut bottom = self.plan.crown_bottom;
        if self.species.shape == Crown::Weeping {
            bottom = bottom.min(0.12 * self.plan.height);
        }
        let centre = if self.tree.grown == Form::Edge {
            let side = self.random.unit() * TWO_PI;
            Vec2::new(cosine(side), sine(side)) * (0.2 * self.plan.crown_radius)
        } else {
            Vec2::ZERO
        };
        let turn = self.random.unit() * TWO_PI;
        let phase = Vec2::new(cosine(turn), sine(turn));
        let l0 = self.random.range(0.0, 0.14);
        let l1 = self.random.range(0.0, 0.1);
        let l2 = self.random.range(0.0, 0.06);
        Envelope {
            shape: self.species.shape,
            bottom,
            top: self.plan.height,
            radius: self.plan.crown_radius,
            centre,
            phase,
            lobes: [l0, l1, l2],
        }
    }

    pub(super) fn clumps_in(&mut self, shape: &Envelope) -> Vec<Vec4> {
        let mut clumps = Vec::new();
        if self.species.clumps < 1.0 {
            return clumps;
        }
        let count = ((self.species.clumps + self.random.spread(2.0) + 0.5) as i32).max(2);
        let mut attempts = count * 50;
        while (clumps.len() as i32) < count && attempts > 0 {
            attempts -= 1;
            let cx = shape.centre.x + self.random.spread(shape.radius);
            let cy = self.random.range(shape.bottom, shape.top);
            let cz = shape.centre.y + self.random.spread(shape.radius);
            let centre = Vec3::new(cx, cy, cz);
            if shape.inside(centre) {
                let radius = shape.radius * self.random.range(0.28, 0.45);
                clumps.push(centre.extend(radius));
            }
        }
        clumps
    }

    pub(super) fn in_clumps(point: Vec3, clumps: &[Vec4]) -> bool {
        if clumps.is_empty() {
            return true;
        }
        clumps.iter().any(|&clump| {
            let offset = point - clump.truncate();
            offset.dot(offset) <= clump.w * clump.w
        })
    }

    pub(super) fn attractors_in(&mut self, shape: &Envelope) -> Vec<Vec3> {
        let scale =
            (0.45 + 0.55 * self.plan.height / self.species.height_max) * (0.5 + 0.5 * self.tree.vitality);
        let count = (self.species.attractors * scale).max(50.0) as usize;
        let mut points = Vec::with_capacity(count);
        let wide = shape.radius * 1.35;
        let clumps = self.clumps_in(shape);
        let mut attempts = count * 40;
        while points.len() < count && attempts > 0 {
            attempts -= 1;
            let px = shape.centre.x + self.random.spread(wide);
            let py = self.random.range(shape.bottom, shape.top);
            let pz = shape.centre.y + self.random.spread(wide);
            let point = Vec3::new(px, py, pz);
            if shape.inside(point) && self.allowed(point) && Self::in_clumps(point, &clumps) {
                points.push(point);
            }
        }
        points
    }

    pub(super) fn grow_colonised(&mut self) {
        self.add_stems(self.plan.crown_bottom.max(0.4));
        let shape = self.envelope_of();
        let mut attractors = self.attractors_in(&shape);
        self.colonise(&mut attractors);
    }

    pub(super) fn colonise(&mut self, attractors: &mut Vec<Vec3>) {
        let segment = self.plan.segment;
        let influence = self.species.influence * segment;
        let kill = self.species.kill * segment;
        let kill2 = kill * kill;
        let mut points = Grid::new(influence);
        for (index, node) in self.skeleton.nodes.iter().enumerate() {
            points.add(index as i32, node.position);
        }
        let mut random = self.random.fork(0xc010);
        let mut pull = Vec::new();
        let mut pulled = Vec::new();
        let mut reach = influence;
        let farthest = influence.max(2.5 * (self.plan.crown_radius + self.plan.height));
        let mut round = 0;
        while round < 500 && !attractors.is_empty() && self.skeleton.nodes.len() < NODES_MOST {
            round += 1;
            pull.clear();
            pull.resize(self.skeleton.nodes.len(), Vec3::ZERO);
            pulled.clear();
            pulled.resize(self.skeleton.nodes.len(), 0_i32);
            let mut felt = false;
            let nodes_slice = &self.skeleton.nodes;
            attractors.retain(|&attractor| {
                let nearest = points.nearest(attractor, reach, nodes_slice);
                if nearest < 0 {
                    return true;
                }
                felt = true;
                let nearest_idx = nearest as usize;
                let offset = attractor - nodes_slice[nearest_idx].position;
                if offset.dot(offset) < kill2 {
                    return false;
                }
                pull[nearest_idx] += unit(offset);
                pulled[nearest_idx] += 1;
                true
            });
            if !felt && reach < farthest {
                reach = farthest.min(reach * 1.6);
                continue;
            }
            reach = influence.max(reach / 1.6);
            if !self.sprout(&pull, &pulled, &mut points, &mut random) {
                break;
            }
        }
    }

    pub(super) fn sprout(
        &mut self,
        pull: &[Vec3],
        pulled: &[i32],
        points: &mut Grid,
        random: &mut TreeRng,
    ) -> bool {
        let mut grew = false;
        let count = pull.len();
        for index in 0..count {
            if self.skeleton.nodes.len() >= NODES_MOST {
                break;
            }
            if pulled[index] == 0 {
                continue;
            }
            let direction = self.direction_of(index, pull[index], random);
            let position = self.skeleton.nodes[index].position + direction * self.plan.segment;
            if !self.allowed(position) {
                continue;
            }
            if points.nearest(position, self.plan.segment * 0.35, &self.skeleton.nodes) >= 0 {
                continue;
            }
            let added = self.add(position, index as i32);
            points.add(added, position);
            grew = true;
        }
        grew
    }

    pub(super) fn direction_of(&self, index: usize, pull: Vec3, random: &mut TreeRng) -> Vec3 {
        let mut direction = unit(pull);
        direction += Vec3::Y * self.species.tropism_up;
        let outer = (self.reach[index] / self.plan.crown_radius.max(0.5)).min(1.0);
        direction -= Vec3::Y * (self.species.droop * outer * outer);
        direction += random.direction() * (self.species.wander * 0.5);
        unit_or(direction, Vec3::Y)
    }

    pub(super) fn grow_whorls(&mut self) {
        self.plan.stems = 1;
        let segment = (self.plan.height / 70.0).clamp(0.15, 0.4);
        self.plan.segment = segment;
        let lx = self.random.spread(self.species.trunk_lean);
        let lz = self.random.spread(self.species.trunk_lean);
        let lean = Vec3::new(lx, 0.0, lz);
        self.add_stem(Vec3::ZERO, unit(Vec3::Y + lean), self.plan.height);
        let trunk = self.skeleton.nodes.len();
        let mut height = self.plan.crown_bottom + self.random.range(0.0, self.species.whorl_step);
        let mut random = self.random.fork(0x3a0b);
        while height < self.plan.height - 0.3 && self.skeleton.nodes.len() < NODES_MOST {
            self.add_whorl(height, trunk, &mut random);
            height += self.species.whorl_step * random.range(0.8, 1.2);
        }
    }

    pub(super) fn trunk_at(&self, height: f32, trunk: usize) -> i32 {
        let mut best = 0_i32;
        let mut distance = 1e9_f32;
        for (index, node) in self.skeleton.nodes.iter().enumerate().take(trunk) {
            let offset = (node.position.y - height).abs();
            if offset < distance {
                distance = offset;
                best = index as i32;
            }
        }
        best
    }

    pub(super) fn add_whorl(&mut self, height: f32, trunk: usize, random: &mut TreeRng) {
        let foot = self.trunk_at(height, trunk);
        let t = (height - self.plan.crown_bottom) / (self.plan.height - self.plan.crown_bottom).max(0.1);
        let shape = Envelope {
            shape: self.species.shape,
            bottom: 0.0,
            top: 1.0,
            radius: 1.0,
            centre: Vec2::ZERO,
            phase: Vec2::X,
            lobes: [0.0; 3],
        };
        let reach = self.plan.crown_radius * shape.profile(t);
        let count = ((self.species.whorl_branches + random.spread(1.5) + 0.5) as i32).max(2);
        let start = random.unit() * TWO_PI;
        for branch in 0..count {
            let angle = start + TWO_PI * branch as f32 / count as f32 + random.spread(0.35);
            let length = reach * random.range(0.8, 1.15) + 0.15;
            if self.allowed(self.skeleton.nodes[foot as usize].position + Vec3::new(0.0, 0.2, 0.0)) {
                self.add_tier_branch(foot, Vec3::new(cosine(angle), 0.0, sine(angle)), length, random);
            }
        }
    }

    pub(super) fn add_tier_branch(&mut self, foot: i32, outward: Vec3, length: f32, random: &mut TreeRng) {
        let steps = ((length / self.plan.segment) as i32).max(2);
        let angle = radians(self.species.branch_angle);
        let side_every = (steps / (self.species.side_branches as i32).max(1)).max(1);
        let mut index = foot;
        let mut position = self.skeleton.nodes[foot as usize].position;
        let mut left = random.chance(0.5);
        for step in 1..=steps {
            if self.skeleton.nodes.len() >= NODES_MOST {
                break;
            }
            let along = step as f32 / steps as f32;
            let rise = cosine(angle) - self.species.branch_droop * along * 1.2
                + self.species.branch_upturn * along * along * along * 2.0;
            let direction = unit(outward * sine(angle) + Vec3::Y * rise + random.direction() * 0.08);
            let next = position + direction * self.plan.segment;
            if !self.allowed(next) {
                break;
            }
            position = next;
            index = self.add(position, index);
            if step % side_every == 0 && step < steps {
                self.add_side_branch(
                    index,
                    direction,
                    left,
                    length * 0.35 * (1.0 - along) + 0.12,
                    random,
                );
                left = !left;
            }
        }
    }

    pub(super) fn add_side_branch(
        &mut self,
        from: i32,
        along: Vec3,
        left: bool,
        length: f32,
        random: &mut TreeRng,
    ) {
        let mut direction = unit(
            turned(along, Vec3::Y, radians(if left { 65.0 } else { -65.0 }))
                - Vec3::Y * (self.species.branch_droop * 0.3),
        );
        let mut index = from;
        let steps = ((length / self.plan.segment) as i32).max(1);
        for _ in 0..steps {
            if self.skeleton.nodes.len() >= NODES_MOST {
                break;
            }
            let position = self.skeleton.nodes[index as usize].position + direction * self.plan.segment;
            if !self.allowed(position) {
                return;
            }
            index = self.add(position, index);
            direction = unit(direction + random.direction() * 0.15 - Vec3::Y * 0.04);
        }
    }

    pub(super) fn add_twigs(&mut self) {
        let mut random = self.random.fork(0x7319);
        let count = self.skeleton.nodes.len();
        let mut children = vec![0_i32; count];
        for point in &self.skeleton.nodes {
            if point.parent >= 0 {
                children[point.parent as usize] += 1;
            }
        }
        for index in 0..count {
            if self.skeleton.nodes.len() >= NODES_MOST {
                break;
            }
            if children[index] != 0 || self.stem[index] || self.skeleton.nodes[index].parent < 0 {
                continue;
            }
            self.add_twigs_at(index as i32, &mut random);
        }
    }

    pub(super) fn add_twigs_at(&mut self, index: i32, random: &mut TreeRng) {
        if self.species.hang > 0.0 {
            self.add_hanging_shoot(index, random);
        }
        let point = self.skeleton.nodes[index as usize];
        let along = unit(point.position - self.skeleton.nodes[point.parent as usize].position);
        let count = (self.species.twigs * random.range(0.6, 1.4) + 0.5) as i32;
        for _ in 0..count {
            let mut direction = unit(
                along + random.direction() * 0.9 + Vec3::Y * self.species.tropism_up
                    - Vec3::Y * (self.species.droop * 0.6),
            );
            let mut from = index;
            for _ in 0..2 {
                let step_len = self.species.twig_length * 0.5 * random.range(0.7, 1.3);
                let position = self.skeleton.nodes[from as usize].position + direction * step_len;
                if !self.allowed(position) {
                    break;
                }
                from = self.add(position, from);
                direction = unit(direction + random.direction() * 0.3 - Vec3::Y * (self.species.droop * 0.3));
            }
        }
    }

    pub(super) fn add_hanging_shoot(&mut self, index: i32, random: &mut TreeRng) {
        let point = self.skeleton.nodes[index as usize];
        let mut direction = unit(point.position - self.skeleton.nodes[point.parent as usize].position);
        let length = self.species.hang * random.range(0.5, 1.2);
        let step = (length / 8.0).clamp(0.08, 0.3);
        let mut from = index;
        let steps = (length / step) as i32;
        for _ in 0..steps {
            if self.skeleton.nodes.len() >= NODES_MOST {
                break;
            }
            direction = unit(direction - Vec3::Y * 0.45 + random.direction() * 0.08);
            let position = self.skeleton.nodes[from as usize].position + direction * step;
            if !self.allowed(position) {
                return;
            }
            from = self.add(position, from);
        }
    }
}
