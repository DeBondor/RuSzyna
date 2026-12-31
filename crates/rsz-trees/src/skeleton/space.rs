// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeskeleton.cpp
//! The space a crown grows into, the grid its points are found by, and the numbers one tree is grown with.

use std::collections::HashMap;

use rsz_core::glam::{IVec3, Vec2, Vec3};

use super::{Form, Instance, Node};
use crate::species::{Crown, Species};

#[inline]
pub(super) fn square(value: f32) -> f32 {
    value * value
}

pub(super) struct Envelope {
    pub(super) shape: Crown,
    pub(super) bottom: f32,
    pub(super) top: f32,
    pub(super) radius: f32,
    pub(super) centre: Vec2,
    pub(super) phase: Vec2,
    pub(super) lobes: [f32; 3],
}

impl Envelope {
    pub(super) fn profile(&self, t: f32) -> f32 {
        let u = 2.0 * t - 1.0;
        match self.shape {
            Crown::Round => (1.0 - u * u * u * u).max(0.0).sqrt(),
            Crown::Cone => (1.0 - t).max(0.0) * (t * 12.0 + 0.3).min(1.0),
            Crown::Column => {
                if t < 0.8 {
                    (t * 8.0 + 0.2).min(1.0).sqrt()
                } else {
                    ((1.0 - t) / 0.2).max(0.0).sqrt()
                }
            }
            Crown::Umbrella => {
                if t < 0.55 {
                    0.35 + 0.65 * t / 0.55
                } else {
                    (1.0 - square((t - 0.55) / 0.45)).max(0.0).sqrt()
                }
            }
            Crown::Ellipsoid | Crown::Weeping => (1.0 - u * u).max(0.0).sqrt(),
        }
    }

    pub(super) fn inside(&self, point: Vec3) -> bool {
        if point.y < self.bottom || point.y > self.top {
            return false;
        }
        let offset = Vec2::new(point.x - self.centre.x, point.z - self.centre.y);
        let distance2 = offset.dot(offset);
        let mut reach = self.radius * self.profile((point.y - self.bottom) / (self.top - self.bottom));
        if distance2 > 1e-8 {
            let c = (offset.x * self.phase.x - offset.y * self.phase.y) / distance2.sqrt();
            let c2 = 2.0 * c * c - 1.0;
            let c3 = 4.0 * c * c * c - 3.0 * c;
            let c5 = 16.0 * c * c * c * c * c - 20.0 * c * c * c + 5.0 * c;
            reach *= 1.0 + self.lobes[0] * c2 + self.lobes[1] * c3 + self.lobes[2] * c5;
        }
        distance2 <= reach * reach
    }
}

pub(super) struct Grid {
    pub(super) cell: f32,
    pub(super) cells: HashMap<i64, Vec<i32>>,
}

impl Grid {
    pub(super) fn new(cell: f32) -> Self {
        Self {
            cell,
            cells: HashMap::new(),
        }
    }

    pub(super) fn cell_of(&self, position: Vec3) -> IVec3 {
        IVec3::new(
            (position.x / self.cell).floor() as i32,
            (position.y / self.cell).floor() as i32,
            (position.z / self.cell).floor() as i32,
        )
    }

    pub(super) fn key(cell: IVec3) -> i64 {
        (i64::from(cell.x + 0x10_0000) << 42)
            | (i64::from(cell.y + 0x10_0000) << 21)
            | i64::from(cell.z + 0x10_0000)
    }

    pub(super) fn add(&mut self, index: i32, position: Vec3) {
        let key = Self::key(self.cell_of(position));
        self.cells.entry(key).or_default().push(index);
    }

    pub(super) fn nearest(&self, position: Vec3, reach: f32, nodes: &[Node]) -> i32 {
        let centre = self.cell_of(position);
        let span = (reach / self.cell).ceil() as i32;
        let mut found = -1;
        let mut best = reach * reach;
        for dz in -span..=span {
            for dy in -span..=span {
                for dx in -span..=span {
                    self.search(
                        centre + IVec3::new(dx, dy, dz),
                        position,
                        nodes,
                        &mut found,
                        &mut best,
                    );
                }
            }
        }
        found
    }

    pub(super) fn search(
        &self,
        cell: IVec3,
        position: Vec3,
        nodes: &[Node],
        found: &mut i32,
        best: &mut f32,
    ) {
        let Some(indices) = self.cells.get(&Self::key(cell)) else {
            return;
        };
        for &index in indices {
            let offset = nodes[index as usize].position - position;
            let distance2 = offset.dot(offset);
            if distance2 < *best || (distance2 == *best && index < *found) {
                *best = distance2;
                *found = index;
            }
        }
    }
}

pub(super) struct Plan {
    pub(super) height: f32,
    pub(super) segment: f32,
    pub(super) crown_bottom: f32,
    pub(super) crown_radius: f32,
    pub(super) base_radius: f32,
    pub(super) stems: i32,
    pub(super) trim: f32,
}

pub(super) fn plan_of(species: &Species, tree: &Instance) -> Plan {
    // the original has no upper end; a hostile height must not run the grid out of its numbers
    let height = if tree.height.is_finite() {
        tree.height.clamp(0.5, 1000.0)
    } else {
        0.5
    };
    let segment = (height / 55.0).clamp(0.06, 0.45);
    let mut base = species.crown_base;
    let mut width = species.crown_width;
    match tree.grown {
        Form::Forest => {
            base += (0.85 - base) * 0.4;
            width *= 0.7;
        }
        Form::Edge => {
            base += (0.85 - base) * 0.15;
            width *= 0.85;
        }
        Form::Open => {}
    }
    if tree.pollarded {
        base = base.max(0.45);
        width = width.min(0.8);
    }
    Plan {
        height,
        segment,
        crown_bottom: base * height,
        crown_radius: 0.5 * width * height,
        base_radius: species.trunk_radius * height,
        stems: 1,
        trim: tree.trim_height,
    }
}
