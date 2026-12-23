// SPDX-License-Identifier: MPL-2.0
//! The ground outside: chunks of triangles which come and go as the scenery is streamed.

use crate::geom::Aabb;
use crate::mesh::{Mesh, Surface, Triangle};
use rsz_core::glam::DVec3;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The name of a chunk, chosen by whoever adds it.
pub type ChunkId = u64;

/// A piece of the ground: terrain, a platform, a building. Its triangles are kept around an origin of its own, so that they
/// are as exact 100 km from the origin of the world as beside it. Making one takes time and needs nothing else, so it
/// can be done on another thread.
#[derive(Clone, Debug)]
pub struct GroundChunk {
    origin: DVec3,
    mesh: Mesh,
    bounds: Aabb,
}

impl GroundChunk {
    /// Triangles around `origin`.
    pub fn new(origin: DVec3, triangles: Vec<Triangle>) -> Self {
        let mesh = Mesh::build(triangles);
        let b = mesh.bounds();
        Self {
            origin,
            bounds: Aabb::new(b.min + origin, b.max + origin),
            mesh,
        }
    }

    /// Triangles as three indices each into points around `origin`. Indices past the points are left out.
    pub fn from_indexed(origin: DVec3, points: &[[f32; 3]], indices: &[u32], surface: Surface) -> Self {
        let at = |i: u32| points.get(i as usize).copied();
        let triangles = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|t| {
                Some(Triangle {
                    points: [at(t[0])?, at(t[1])?, at(t[2])?],
                    surface,
                })
            })
            .collect();
        Self::new(origin, triangles)
    }

    /// The place in the world its triangles are counted from.
    pub fn origin(&self) -> DVec3 {
        self.origin
    }

    /// The triangles, counted from [`Self::origin`].
    pub fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    /// The box of the chunk in the world.
    pub fn bounds(&self) -> Aabb {
        self.bounds
    }
}

const CELL: f64 = 128.0;
/// A chunk over more cells than this is looked at every time instead.
const MANY: i64 = 1024;

/// All chunks which are there now.
#[derive(Clone, Debug, Default)]
pub struct Ground {
    chunks: BTreeMap<ChunkId, Arc<GroundChunk>>,
    cells: BTreeMap<(i32, i32), Vec<ChunkId>>,
    wide: Vec<ChunkId>,
}

fn cell(v: f64) -> i32 {
    (v / CELL).floor().clamp(-1e9, 1e9) as i32
}

/// The cells of a box, or `None` when there are too many.
fn cells_of(b: &Aabb) -> Option<impl Iterator<Item = (i32, i32)> + use<>> {
    let (x0, x1, z0, z1) = (cell(b.min.x), cell(b.max.x), cell(b.min.z), cell(b.max.z));
    let count = (i64::from(x1) - i64::from(x0) + 1).saturating_mul(i64::from(z1) - i64::from(z0) + 1);
    (count <= MANY).then(|| (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| (x, z))))
}

impl Ground {
    /// Adds a chunk, in place of the one of the same name.
    pub fn insert(&mut self, id: ChunkId, chunk: Arc<GroundChunk>) {
        self.remove(id);
        if chunk.mesh.is_empty() || !chunk.origin.is_finite() {
            return;
        }
        match cells_of(&chunk.bounds) {
            Some(cells) => {
                for c in cells {
                    let list = self.cells.entry(c).or_default();
                    // kept in order, so that the result doesn't depend on the order of loading
                    if let Err(at) = list.binary_search(&id) {
                        list.insert(at, id);
                    }
                }
            }
            None => {
                if let Err(at) = self.wide.binary_search(&id) {
                    self.wide.insert(at, id);
                }
            }
        }
        self.chunks.insert(id, chunk);
    }

    /// Takes a chunk away. Returns whether it was there.
    pub fn remove(&mut self, id: ChunkId) -> bool {
        let Some(chunk) = self.chunks.remove(&id) else {
            return false;
        };
        for c in cells_of(&chunk.bounds).into_iter().flatten() {
            if let Some(list) = self.cells.get_mut(&c) {
                list.retain(|i| *i != id);
                if list.is_empty() {
                    self.cells.remove(&c);
                }
            }
        }
        self.wide.retain(|i| *i != id);
        true
    }

    /// How many chunks there are.
    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    /// Whether there is no ground at all.
    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// The chunks whose box touches a region of the world, each once, always in the same order.
    pub fn near(&self, region: &Aabb, mut visit: impl FnMut(&GroundChunk)) {
        let mut found: Vec<ChunkId> = self.wide.clone();
        let mut cells = 0;
        for c in cells_of(region).into_iter().flatten() {
            if let Some(list) = self.cells.get(&c) {
                found.extend(list);
                cells += 1;
            }
        }
        if cells > 1 || !self.wide.is_empty() {
            found.sort_unstable();
            found.dedup();
        }
        for id in found {
            if let Some(chunk) = self.chunks.get(&id).filter(|c| c.bounds.intersects(region)) {
                visit(chunk);
            }
        }
    }

    /// Whether any chunk lies over or under a place. Where there is none, the ground just isn't loaded yet.
    pub fn covers(&self, p: DVec3) -> bool {
        let column = Aabb::new(DVec3::new(p.x, f64::MIN, p.z), DVec3::new(p.x, f64::MAX, p.z));
        let mut any = false;
        self.near(&column, |_| any = true);
        any
    }

    /// The lowest point of the chunks over and under a place.
    pub fn lowest(&self, p: DVec3) -> Option<f64> {
        let column = Aabb::new(DVec3::new(p.x, f64::MIN, p.z), DVec3::new(p.x, f64::MAX, p.z));
        let mut low = f64::INFINITY;
        self.near(&column, |c| low = low.min(c.bounds.min.y));
        low.is_finite().then_some(low)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(origin: DVec3, half: f32) -> Arc<GroundChunk> {
        let p = [
            [-half, 0.0, -half],
            [half, 0.0, -half],
            [half, 0.0, half],
            [-half, 0.0, half],
        ];
        Arc::new(GroundChunk::from_indexed(
            origin,
            &p,
            &[0, 1, 2, 0, 2, 3, 0, 1, 99],
            Surface::Floor,
        ))
    }

    #[test]
    fn chunks_come_and_go() {
        let mut g = Ground::default();
        let far = DVec3::new(-120_000.0, 230.0, 80_000.0);
        g.insert(5, square(far, 50.0));
        g.insert(2, square(far + DVec3::X * 100.0, 50.0));
        g.insert(9, square(far, 200_000.0));
        assert_eq!(g.len(), 3);
        let region = Aabb::new(
            far + DVec3::new(45.0, -1.0, 0.0),
            far + DVec3::new(55.0, 1.0, 1.0),
        );
        let ids = |g: &Ground| {
            let mut n = Vec::new();
            g.near(&region, |c| n.push(c.bounds().size().x.round()));
            n
        };
        assert_eq!(ids(&g), [100.0, 100.0, 400_000.0]);
        assert!(g.remove(9) && !g.remove(9));
        assert_eq!(ids(&g), [100.0, 100.0]);
        assert!(g.covers(far) && !g.covers(DVec3::ZERO));
        assert_eq!(g.lowest(far), Some(230.0));
        g.remove(5);
        g.remove(2);
        assert!(g.is_empty() && g.cells.is_empty());
    }

    #[test]
    fn an_empty_chunk_is_no_ground() {
        let mut g = Ground::default();
        g.insert(1, Arc::new(GroundChunk::new(DVec3::ZERO, Vec::new())));
        assert!(!g.covers(DVec3::ZERO));
    }
}
