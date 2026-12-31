// SPDX-License-Identifier: MPL-2.0
//! The triangles of what is laid along a curve cut into pieces for drawing.

use std::collections::{BTreeMap, HashMap};

use rsz_core::glam::DVec3;

use super::copies::SweepShape;
use crate::mesh::Vertex;

/// A piece of a shape: near enough to its origin for numbers of single precision, and small enough to be left out on its own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SweepChunk {
    /// What the vertices are against, in the world.
    pub origin: DVec3,
    /// The corners, each once.
    pub vertices: Vec<Vertex>,
    /// The triangles, by the numbers of the vertices.
    pub indices: Vec<u32>,
}

impl SweepShape {
    /// The triangles by the squares of the world they lie in, `side` metres wide.
    pub fn chunks(&self, side: f64) -> Vec<SweepChunk> {
        let side = side.max(1.0);
        let mut squares: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
        let triangles = self.vertices.as_chunks::<3>().0;
        for (index, triangle) in triangles.iter().enumerate() {
            let middle = (triangle[0].position + triangle[1].position + triangle[2].position) / 3.0;
            if !middle.is_finite() {
                continue;
            }
            let square = [middle.x, middle.z].map(|at| (at / side).floor() as i64);
            squares.entry((square[0], square[1])).or_default().push(index);
        }
        squares.into_values().map(|own| piece(triangles, &own)).collect()
    }
}

fn piece(triangles: &[[super::SweepVertex; 3]], own: &[usize]) -> SweepChunk {
    let first = own
        .first()
        .map_or(DVec3::ZERO, |index| triangles[*index][0].position);
    let mut chunk = SweepChunk {
        origin: first.round(),
        ..SweepChunk::default()
    };
    let mut known: HashMap<[u32; 8], u32> = HashMap::new();
    for corner in own.iter().flat_map(|index| &triangles[*index]) {
        let position = (corner.position - chunk.origin).as_vec3();
        let [x, y, z] = position.to_array();
        let [nx, ny, nz] = corner.normal.to_array();
        let key = [x, y, z, nx, ny, nz, corner.uv.x, corner.uv.y].map(f32::to_bits);
        let next = chunk.vertices.len() as u32;
        let index = *known.entry(key).or_insert(next);
        if index == next {
            chunk.vertices.push(Vertex {
                position,
                normal: corner.normal,
                uv: corner.uv,
            });
        }
        chunk.indices.push(index);
    }
    chunk
}
