// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/skinning.cpp, rendering/common/skincache.cpp and
// shaders/vk14/skin.comp in what they do. There the card bends each mesh into a buffer of its own; here the vertex shader does it
//! Meshes which bend by bones: `rsz_model::rig` says where the bones are, the card moves the corners.
//!
//! The corners of a mesh and their weights go to the card once. In each frame a thing gives the places of its submodels as always
//! ([`Instance::pose`](crate::frame::Instance::pose)); the matrices of the bones are worked out from them here, so whoever draws a
//! crane which bends does nothing else than who draws one whose parts turn.

use glam::{Mat4, Vec3};
use rsz_model::SubmodelId;
use rsz_model::eu07m::LightVertex;
use rsz_model::rig::{Rig, VertexWeights};

use crate::frame::SubmodelState;
use crate::mesh::{PreparedModel, scale_of};

/// Numbers of 32 bits a corner has in the buffer of the weights: four bones of 16 bits, four shares of 8.
pub(crate) const WEIGHT: usize = 3;
/// The most bones a mesh may have.
const BONES: usize = 1 << 16;

/// The bones of a mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Skeleton {
    /// The submodel of each bone, and what takes a corner from the frame of the mesh to that of the bone.
    bones: Vec<(u32, Mat4)>,
}

/// What of a model bends.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bending {
    pub skeletons: Vec<Skeleton>,
    /// [`WEIGHT`] numbers for each corner of the model up to the last one which bends.
    pub weights: Vec<u32>,
    /// Parts seen only while a lamp is lit or dark, with the submodel they are switched by.
    pub lights: Vec<(LightVertex, u32)>,
}

/// Four shares in 8 bits each, which add up to 255.
fn shares(weights: [f32; 4]) -> [u8; 4] {
    let weights = weights.map(|weight| if weight.is_finite() { weight.max(0.0) } else { 0.0 });
    let sum: f32 = weights.iter().sum();
    if sum <= 0.0 {
        return [255, 0, 0, 0];
    }
    let mut parts = weights.map(|weight| (weight / sum * 255.0).round() as i32);
    // what the rounding left goes to the largest, where it is seen the least
    let largest = (0..4)
        .max_by(|&a, &b| weights[a].total_cmp(&weights[b]))
        .unwrap_or(0);
    parts[largest] += 255 - parts.iter().sum::<i32>();
    parts.map(|part| part.clamp(0, 255) as u8)
}

impl Bending {
    /// Adds a mesh whose corners begin at `first` of the model. Gives the number of its skeleton, or nothing when the numbers don't fit
    /// together: then the mesh is drawn as one which doesn't bend.
    pub fn add(&mut self, rig: &Rig, mesh: SubmodelId, first: usize, corners: usize) -> Option<u32> {
        let (_, skin) = rig.skins.iter().find(|(submodel, _)| *submodel == mesh)?;
        let skeleton = rig.skeletons.get(skin.skeleton)?;
        let count = skeleton.bones.len();
        let within = |weights: &VertexWeights| {
            let used = weights.bones.iter().zip(weights.weights);
            used.into_iter()
                .all(|(&bone, weight)| weight == 0.0 || (bone as usize) < count)
        };
        if skin.weights.len() != corners || count == 0 || count > BONES || !skin.weights.iter().all(within) {
            tracing::warn!(
                mesh = mesh.index(),
                corners,
                count,
                "the bones of a mesh don't fit it, it won't bend"
            );
            return None;
        }
        self.weights.resize(first * WEIGHT, 0);
        for corner in &skin.weights {
            let bone = |index: usize| corner.bones[index].min(count as u32 - 1);
            self.weights.extend([
                bone(0) | bone(1) << 16,
                bone(2) | bone(3) << 16,
                u32::from_le_bytes(shares(corner.weights)),
            ]);
        }
        let made = Skeleton {
            bones: skeleton
                .bones
                .iter()
                .map(|bone| (bone.submodel.index() as u32, bone.inverse_bind))
                .collect(),
        };
        let known = self.skeletons.iter().position(|other| *other == made);
        Some(known.unwrap_or_else(|| {
            self.skeletons.push(made);
            self.skeletons.len() - 1
        }) as u32)
    }

    /// Bytes on the card.
    pub fn bytes(&self) -> u64 {
        size_of_val(self.weights.as_slice()) as u64
    }
}

impl Skeleton {
    /// What takes the corners of the mesh to where `whole` puts the model, for each bone. `place` gives the place of a submodel in the
    /// model.
    pub fn matrices(&self, whole: &Mat4, place: impl Fn(u32) -> Mat4) -> impl Iterator<Item = Mat4> {
        self.bones
            .iter()
            .map(move |(submodel, inverse_bind)| *whole * place(*submodel) * *inverse_bind)
    }
}

/// The matrices of the bones of the model which is looked at, worked out once for all that asks for them.
#[derive(Debug, Default)]
pub(crate) struct TurnedBones {
    matrices: Vec<Mat4>,
    /// Where those of each skeleton end.
    ends: Vec<usize>,
}

impl TurnedBones {
    /// Another model comes.
    pub fn clear(&mut self) {
        self.matrices.clear();
        self.ends.clear();
    }

    /// Takes the skeletons of a model as they are now.
    pub fn take(&mut self, bending: &Bending, whole: &Mat4, place: impl Fn(u32) -> Mat4) {
        self.clear();
        for skeleton in &bending.skeletons {
            self.matrices.extend(skeleton.matrices(whole, &place));
            self.ends.push(self.matrices.len());
        }
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// Of all skeletons.
    pub fn all(&self) -> &[Mat4] {
        &self.matrices
    }

    /// Of one of them.
    pub fn of(&self, skeleton: usize) -> &[Mat4] {
        let start = skeleton.checked_sub(1).and_then(|before| self.ends.get(before));
        let range = start.copied().unwrap_or(0)..self.ends.get(skeleton).copied().unwrap_or(0);
        self.matrices.get(range).unwrap_or_default()
    }
}

/// A ball around all places the matrices can take a ball to. A corner goes to a mean of the places the bones take it to, so it stays
/// within.
pub(crate) fn ball(matrices: impl Iterator<Item = Mat4>, centre: Vec3, radius: f32) -> Option<(Vec3, f32)> {
    let balls: Vec<(Vec3, f32)> = matrices
        .filter(Mat4::is_finite)
        .map(|matrix| (matrix.transform_point3(centre), radius * scale_of(&matrix)))
        .collect();
    let bounds = rsz_model::Aabb::around(balls.iter().map(|(centre, _)| *centre))?;
    let middle = bounds.centre();
    let reach = balls
        .iter()
        .map(|(centre, radius)| centre.distance(middle) + radius)
        .fold(0.0, f32::max);
    Some((middle, reach))
}

impl PreparedModel {
    /// Whether some mesh of it bends by bones.
    pub fn bends(&self) -> bool {
        !self.bending.skeletons.is_empty()
    }

    /// Lights a lamp whose corners share a mesh with others (`Rigged::light_vertices`), or puts it out: adds what has to be said of it to
    /// the states of a thing.
    pub fn light(&self, slot: u8, lit: bool, states: &mut Vec<SubmodelState>) {
        for (when, submodel) in &self.bending.lights {
            let visible = match when {
                LightVertex::Lit(number) if *number == slot => lit,
                LightVertex::Dark(number) if *number == slot => !lit,
                _ => continue,
            };
            states.push(SubmodelState {
                submodel: *submodel,
                visible: Some(visible),
                ..SubmodelState::default()
            });
        }
    }
}

/// The weights of all models, side by side in one buffer.
#[derive(Debug)]
pub(crate) struct WeightStore {
    lists: Vec<(u32, std::sync::Arc<[u32]>)>,
    /// The first corner of each model, by its number.
    firsts: std::collections::HashMap<u32, u32>,
    buffer: crate::buffers::Growing,
    stale: bool,
}

impl WeightStore {
    pub fn new(gpu: &crate::gpu::Gpu) -> Self {
        Self {
            lists: Vec::new(),
            firsts: std::collections::HashMap::new(),
            buffer: crate::buffers::Growing::new(gpu, "weights of bones", wgpu::BufferUsages::STORAGE),
            stale: false,
        }
    }

    /// Takes the weights of a model in place of those it had.
    pub fn put(&mut self, model: u32, weights: Vec<u32>) {
        let there = self.firsts.remove(&model).is_some();
        if there {
            self.lists.retain(|(other, _)| *other != model);
        }
        if !weights.is_empty() {
            self.lists.push((model, weights.into()));
            self.firsts.insert(model, 0);
        }
        self.stale |= there || self.firsts.contains_key(&model);
    }

    /// Sends them after a change: there are few such models, and they come seldom.
    pub fn send(&mut self, gpu: &crate::gpu::Gpu) {
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let mut all: Vec<u32> = Vec::new();
        for (model, weights) in &self.lists {
            self.firsts.insert(*model, (all.len() / WEIGHT) as u32);
            all.extend_from_slice(weights);
        }
        self.buffer.write(gpu, &all);
    }

    /// The first corner of a model in the buffer.
    pub fn first(&self, model: u32) -> Option<u32> {
        self.firsts.get(&model).copied()
    }

    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer.buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_add_up_whatever_they_were() {
        for weights in [
            [0.25; 4],
            [1.0, 0.0, 0.0, 0.0],
            [0.333_333, 0.333_333, 0.333_333, 0.0],
            [0.0; 4],
            [f32::NAN, 0.5, 0.5, -3.0],
            [1e-9, 1e-9, 0.0, 0.0],
        ] {
            let parts = shares(weights);
            assert_eq!(
                parts.iter().map(|part| u32::from(*part)).sum::<u32>(),
                255,
                "{weights:?}"
            );
        }
        assert_eq!(shares([0.5, 0.5, 0.0, 0.0])[2..], [0, 0]);
    }

    #[test]
    fn the_ball_holds_what_bends() {
        let matrices = [
            Mat4::IDENTITY,
            Mat4::from_translation(Vec3::X * 10.0),
            Mat4::from_translation(Vec3::Y * 4.0) * Mat4::from_scale(Vec3::splat(2.0)),
        ];
        let (centre, radius) = ball(matrices.into_iter(), Vec3::Z, 1.0).expect("three balls");
        for matrix in matrices {
            for corner in [Vec3::ZERO, Vec3::new(0.0, 0.7, 1.7), Vec3::new(1.0, 0.0, 1.0)] {
                assert!(matrix.transform_point3(corner).distance(centre) <= radius + 1e-5);
            }
        }
        assert!(ball(std::iter::empty(), Vec3::ZERO, 1.0).is_none());
    }
}
