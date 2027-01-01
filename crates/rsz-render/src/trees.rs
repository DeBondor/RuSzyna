// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/tree_sway.glsl, shaders/vk14/lod_fade.glsl,
// rendering/common/scenewalk.cpp, model/Model3d.cpp (nearest_level_end)
//! Generated trees (`rsz-trees`): how each of their corners goes in the wind is kept in a buffer of their own, so the corners of everything
//! else have nothing of it. Which level of detail casts the shadow and how one level passes into the next is here too.

use std::collections::HashMap;

use glam::{DMat4, Vec2, Vec3, Vec4};
use rsz_model::Model;

use crate::geometry::Room;
use crate::gpu::Gpu;
use crate::material::{Features, MaterialDesc};
use crate::memory::Full;
use crate::mesh::Part;

/// How a corner goes in the wind, as the shader reads it (`tree_corners` in nature/surface.wgsl): how far it goes along the wind and how far
/// it flutters, metres, two numbers of 16 bits; then from the lowest bit on 10 bits of the phase of the flutter, 10 of the phase of the
/// branch, and the whole centimetres the branch swings.
pub(crate) type Swaying = [u32; 2];

/// The first number of a model which found no room: past the end of the buffer, where the shader leaves a corner as it is.
const NOWHERE: u32 = 1 << 29;
/// Corners the buffer begins with.
const FIRST: u32 = 1 << 17;

/// Packs what the generator wrote for a corner ([`rsz_trees::sway_of`]).
pub(crate) fn packed(data: Vec4) -> Swaying {
    let small = |value: f32| u32::from(half(value.clamp(0.0, 60.0)));
    let turn = |phase: f32, steps: f32| (phase.rem_euclid(1.0) * steps) as u32 & 1023;
    // the mark of a leaf in more detail is two whole turns, which change nothing here
    let branch = rsz_trees::branch_of(data.w);
    let swing = ((branch.x * 100.0).round() as u32).min(4095);
    [
        small(data.x) | small(data.y) << 16,
        turn(data.z, 1024.0) | turn(branch.y, 1024.0) << 10 | swing << 20,
    ]
}

/// A number of 0 or more with 16 bits.
fn half(value: f32) -> u16 {
    // the exponent is moved by multiplying, which gives the smallest numbers as well
    let bits = (value * f32::from_bits(0x0780_0000)).to_bits();
    ((bits + 0x1000) >> 13).min(0x7bff) as u16
}

/// What a generated tree has besides its triangles.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tree {
    /// Of each corner, until they are on the card.
    pub sways: Vec<Swaying>,
    /// The farthest any wind takes a corner, metres.
    pub reach: f32,
    /// It has leaves or needles, which keep the snow and the rain off the ground.
    pub shelters: bool,
    /// Where the nearest level ends, squared.
    nearest_end: f32,
    /// The distances at which some part begins or ends, squared, the nearest first.
    bounds: Vec<f32>,
    /// By the numbers of the parts: leaves in more detail, which have the shade of their tree.
    pub shaded: Vec<bool>,
}

impl Tree {
    pub fn of(model: &Model) -> Self {
        Self {
            reach: rsz_trees::model_sway_reach(model),
            shelters: model.iter().any(|(_, submodel)| submodel.name.contains("leaves")),
            ..Self::default()
        }
    }

    /// Takes the levels from the parts, once all of them are there.
    pub fn measure(&mut self, parts: &[Part]) {
        let ends = parts
            .iter()
            .filter(|part| part.nearest <= 0.0 && part.farthest.is_finite());
        self.nearest_end = ends.map(|part| part.farthest).fold(0.0, f32::max);
        self.bounds = parts
            .iter()
            .flat_map(|part| [part.nearest, part.farthest])
            .filter(|bound| *bound > 0.0 && bound.is_finite())
            .collect();
        self.bounds.sort_by(f32::total_cmp);
        self.bounds.dedup();
    }

    /// The distance the shadow takes its level by.
    pub fn shadow_level(&self, level: f32) -> f32 {
        rsz_trees::shadow_square_distance(level, self.nearest_end)
    }

    /// The bound the tree is near, and how far it has passed over it, 0 to 1. Nothing where a level is seen alone.
    pub fn passing(&self, level: f32) -> Option<(f32, f32)> {
        let bound = *self
            .bounds
            .get(self.bounds.partition_point(|bound| *bound <= level))?;
        let passed = rsz_trees::lod_fade(level, bound);
        (passed > 0.0).then_some((bound, passed))
    }
}

/// The level by which trees keep the snow and the rain off what is below them, whatever the distance of the camera.
pub(crate) fn level_from_above() -> f32 {
    let distance = rsz_trees::level_distance(rsz_trees::OCCLUSION_LEVEL);
    distance * distance
}

/// How much is there of a part of a level near a bound: 1 all of it, less what is left of one which ends, and below 0 the pixels which
/// that one leaves out, for a part which begins.
pub(crate) fn thinned(part: &Part, level: f32, (bound, passed): (f32, f32)) -> Option<f32> {
    if part.nearest == bound {
        Some(passed - 1.0)
    } else if level < part.nearest || level >= part.farthest {
        None
    } else if part.farthest == bound {
        Some(1.0 - passed)
    } else {
        Some(1.0)
    }
}

/// What the lists of a frame need for a part of a tree.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TreePart {
    /// See [`thinned`].
    pub there: f32,
    /// What the colour of its leaves is multiplied by.
    pub shade: Vec3,
    pub reach: f32,
    /// Where its corners are in the buffer.
    pub first: u32,
}

/// The shade of a tree by its place in the world.
pub(crate) fn shade_at(transform: &DMat4) -> Vec3 {
    // the waves are a few metres long and never repeat together: the place is as the original has it, in 32 bits
    rsz_trees::tree_tint(Vec2::new(transform.w_axis.x as f32, transform.w_axis.z as f32))
}

impl MaterialDesc {
    /// The same material on a generated tree, made ready with [`PreparedModel::tree`](crate::PreparedModel::tree): its corners know how they
    /// go in the wind. Without `wind` it stands still.
    #[must_use]
    pub fn on_generated_tree(mut self, wind: bool) -> Self {
        self.features = self.features | Features::SWAYS;
        // the height a tree sways by otherwise: below 0 it goes by its corners
        self.effects = Vec3::new(if wind { 1.0 } else { 0.0 }, 0.0, -1.0);
        self
    }
}

/// How the corners of all generated trees on the card go in the wind.
#[derive(Debug)]
pub(crate) struct SwayStore {
    buffer: wgpu::Buffer,
    room: Room,
    /// The first corner of each model and how many it has, by its number.
    held: HashMap<u32, (u32, u32)>,
    full: bool,
}

fn buffer_of(device: &wgpu::Device, corners: u32) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("corners of trees"),
        size: u64::from(corners.max(1)) * size_of::<Swaying>() as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

impl SwayStore {
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            buffer: buffer_of(&gpu.device, 1),
            room: Room::new(0),
            held: HashMap::new(),
            full: false,
        }
    }

    /// Makes room for the corners of a model. With more trees than a buffer of the card can hold it gets none, and stands still.
    pub fn take(&mut self, gpu: &Gpu, model: u32, corners: u32) -> Result<(), Full> {
        self.give(model);
        if corners == 0 {
            return Ok(());
        }
        let place = match self.room.find(corners) {
            Some(place) => place,
            None => {
                let limits = gpu.device.limits();
                let most = limits.max_buffer_size.min(limits.max_storage_buffer_binding_size);
                let most = (most / size_of::<Swaying>() as u64).min(u64::from(NOWHERE)) as u32;
                let size = self.room.size();
                let needed = size.saturating_add(corners);
                if needed > most {
                    if !std::mem::replace(&mut self.full, true) {
                        tracing::warn!(
                            corners = size,
                            "no room for more trees in the wind: some stand still"
                        );
                    }
                    return Ok(());
                }
                let larger = needed.max(size.saturating_mul(2)).clamp(FIRST.min(most), most);
                let buffer = gpu.roomy(|device| buffer_of(device, larger))?;
                if size > 0 {
                    let mut encoder = gpu
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
                    let bytes = u64::from(size) * size_of::<Swaying>() as u64;
                    encoder.copy_buffer_to_buffer(&self.buffer, 0, &buffer, 0, bytes);
                    gpu.queue.submit([encoder.finish()]);
                }
                self.buffer = buffer;
                self.room.grow(larger - size);
                let Some(place) = self.room.find(corners) else {
                    return Ok(());
                };
                place
            }
        };
        let first = self.room.take(place, corners);
        self.held.insert(model, (first, corners));
        Ok(())
    }

    /// The model has left the card.
    pub fn give(&mut self, model: u32) {
        if let Some((first, corners)) = self.held.remove(&model) {
            self.room.give(first, corners);
        }
    }

    /// The first corner of a model, or one past all of them.
    pub fn first(&self, model: u32) -> u32 {
        self.held.get(&model).map_or(NOWHERE, |(first, _)| *first)
    }

    /// Whether the model has a place.
    pub fn holds(&self, model: u32) -> bool {
        self.held.contains_key(&model)
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }
}

#[cfg(test)]
mod tests;
