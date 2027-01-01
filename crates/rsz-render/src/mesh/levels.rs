// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/meshlevels.cpp, rendering/common/scenewalk.cpp
//! The simplified levels of the parts of a model (`gfx.models.simplify`): meshes of fewer triangles, drawn from afar in the place of their own.
//! They lie behind the meshes of the model in the same lists.

use glam::{Mat3, Mat4};
use rsz_model::simplify::{LEVEL_ERRORS, coarsest_within};
use rsz_model::{Geometry, SimplifiedMesh, Vertex};

use super::{GpuVertex, PreparedModel};
use crate::batches::Draw;

/// A simplified mesh of a [`Part`](super::Part).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshLevel {
    /// How far it may lie from the full mesh, metres of the model.
    pub error: f32,
    /// Its first index in the list of the model.
    pub first_index: u32,
    /// How many indices.
    pub index_count: u32,
}

/// The levels of all parts of a model.
#[derive(Clone, Debug, Default)]
pub(crate) struct Levels {
    all: Vec<MeshLevel>,
    /// Where those of each part begin in `all`, and how many there are. Parts past the end have none.
    of_parts: Vec<(u32, u32)>,
}

/// A submodel in a part: the numbers of its vertices begin at `base`, and `place` takes them to where the part has them.
pub(super) struct Piece<'a> {
    pub geometry: &'a Geometry,
    pub base: u32,
    pub place: Mat4,
}

impl PreparedModel {
    /// Adds the levels of the last part, which is made of `pieces`. At each error of the original a piece gives its coarsest level within it, or
    /// its own mesh, so none is farther from the truth than it would be alone.
    pub(super) fn push_levels(&mut self, pieces: &[Piece<'_>]) {
        if pieces.iter().all(|piece| piece.geometry.levels().is_empty()) {
            return;
        }
        let Some(part) = self.parts.len().checked_sub(1) else {
            return;
        };
        let start = self.levels.all.len();
        // where the vertices of the levels already used begin
        let mut bases: Vec<Vec<Option<u32>>> = pieces
            .iter()
            .map(|piece| vec![None; piece.geometry.levels().len()])
            .collect();
        let mut before = vec![None; pieces.len()];
        // the last one takes all there are: added up in floating point, the error of the coarsest may lie a hair past it
        for target in LEVEL_ERRORS[..LEVEL_ERRORS.len() - 1]
            .iter()
            .copied()
            .chain([f32::INFINITY])
        {
            let picked: Vec<_> = pieces
                .iter()
                .map(|piece| coarsest_within(piece.geometry.levels().iter().map(|level| level.error), target))
                .collect();
            if picked == before {
                continue;
            }
            let first_index = self.indices.len() as u32;
            let mut error = 0.0_f32;
            for ((piece, bases), &level) in pieces.iter().zip(&mut bases).zip(&picked) {
                let Some(number) = level else {
                    let own = piece.geometry.indices().iter();
                    self.indices.extend(own.map(|index| piece.base + index));
                    continue;
                };
                let level = &piece.geometry.levels()[number];
                error = error.max(level.error);
                let base = *bases[number].get_or_insert_with(|| self.push_vertices(level, &piece.place));
                self.indices
                    .extend(level.indices.iter().map(|index| base + index));
            }
            self.levels.all.push(MeshLevel {
                error,
                first_index,
                index_count: self.indices.len() as u32 - first_index,
            });
            before = picked;
        }
        self.levels.of_parts.resize(part, (0, 0));
        let count = self.levels.all.len() - start;
        self.levels.of_parts.push((start as u32, count as u32));
    }

    /// Adds the vertices of a level and gives the number of the first.
    fn push_vertices(&mut self, level: &SimplifiedMesh, place: &Mat4) -> u32 {
        let base = self.vertices.len() as u32;
        let vertices = level.vertices.iter().map(|vertex| placed(vertex, place));
        self.vertices.extend(vertices);
        let added = &self.vertices[base as usize..];
        self.places.extend(added.iter().map(|vertex| vertex.position));
        base
    }

    /// The simplified levels of a part, from the finest. None unless the model was loaded with them.
    pub fn levels(&self, part: usize) -> &[MeshLevel] {
        let Some(&(start, count)) = self.levels.of_parts.get(part) else {
            return &[];
        };
        &self.levels.all[start as usize..][..count as usize]
    }

    /// Whether any part has simplified levels.
    pub(crate) fn has_levels(&self) -> bool {
        !self.levels.all.is_empty()
    }

    /// The number to draw a part of `parts` by with an error of at most `allowed` metres of the model: its own, or past those of all the parts
    /// that of a level.
    pub(crate) fn level_number(&self, parts: usize, part: usize, allowed: f32) -> u32 {
        let levels = self.levels(part);
        let level = coarsest_within(levels.iter().map(|level| level.error), allowed);
        level
            .map(|level| parts + self.levels.of_parts[part].0 as usize + level)
            .filter(|&number| number <= Draw::LAST_PART as usize)
            .unwrap_or(part) as u32
    }

    /// The first index and how many of them what [`Self::level_number`] gave has.
    pub(crate) fn range_of(&self, number: u32) -> Option<(u32, u32)> {
        let number = number as usize;
        if let Some(part) = self.parts.get(number) {
            return Some((part.first_index, part.index_count));
        }
        let level = self.levels.all.get(number.checked_sub(self.parts.len())?)?;
        Some((level.first_index, level.index_count))
    }
}

/// A vertex of a submodel where `place` takes it, as [`PreparedModel::new`] puts those of the full mesh.
fn placed(vertex: &Vertex, place: &Mat4) -> GpuVertex {
    let turned = Mat3::from_mat4(*place);
    let normals = turned.inverse().transpose();
    let normals = if normals.is_finite() { normals } else { turned };
    GpuVertex::new(
        place.transform_point3(vertex.position),
        vertex.uv.to_array(),
        normals * vertex.normal,
        (turned * vertex.tangent.truncate()).extend(vertex.tangent.w),
    )
}

#[cfg(test)]
mod tests;
