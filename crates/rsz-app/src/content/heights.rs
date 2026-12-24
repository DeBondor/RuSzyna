// SPDX-License-Identifier: MPL-2.0
//! The ground given as a grid of heights. The heights stay on the disk; a square of the ground is made of them when it is needed: small
//! ones with every point nearby, large ones with few points far away.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::glam::{DVec2, DVec3};
use rsz_render::nature::{BadGround, Ground, GroundLayer, MOST_LAYERS};
use rsz_scenery::heightmap::{
    Heightmap, Patch, PatchGround, TILE, Tile, TileKey, patch_triangles, water_triangles,
};
use rsz_scenery::{CELL, Name, Surface, Triangles, Vertex};

use crate::content::ground::{GroundSurface, Square};

/// The size of a texture which says none, metres.
const USUAL_SIZE: f32 = 8.0;
/// Cells and samples of the paint along the side of a large square.
const LARGE_CELLS: usize = 50;
const LARGE_PAINT: usize = 100;

/// A terrain of heights, with the numbers its materials have among the surfaces of the ground.
#[derive(Clone)]
pub struct Heights {
    /// The terrain.
    pub map: Arc<Heightmap>,
    /// The surface of the first material; the others follow.
    pub first: u32,
}

impl Heights {
    /// Puts the materials of a terrain at the end of the surfaces.
    pub fn new(map: Heightmap, surfaces: &mut Vec<GroundSurface>) -> Self {
        let first = surfaces.len() as u32;
        surfaces.extend(map.manifest().layers.iter().map(|layer| GroundSurface {
            material: Some(layer.material.as_str().into()),
            colour: [1.0; 3],
            nearest: 0.0,
            farthest: f32::INFINITY,
        }));
        Self {
            map: Arc::new(map),
            first,
        }
    }

    /// The squares of a kilometre it reaches into, with the small ones in each.
    pub fn squares(&self) -> HashMap<Square, Vec<TileKey>> {
        let mut squares: HashMap<Square, Vec<TileKey>> = HashMap::new();
        for tile in self.map.tiles() {
            let middle = tile.corner() + DVec2::splat(TILE * 0.5);
            let square = ((middle.x / CELL).floor() as i32, (middle.y / CELL).floor() as i32);
            squares.entry(square).or_default().push(*tile);
        }
        squares
    }

    /// The surface of the material there is most of at a place.
    fn surface_at(&self, point: DVec2) -> u32 {
        let tile = self.map.tile(TileKey::at(point));
        self.first + tile.map_or(0, |tile| u32::from(tile.layer_at(point)))
    }

    /// Goes through the triangles which touch a box seen from above, with their surfaces.
    pub fn near(&self, low: DVec2, high: DVec2, visit: &mut dyn FnMut(u32, [DVec3; 3])) {
        for triangle in self.map.triangles(low, high) {
            let middle = (triangle[0] + triangle[1] + triangle[2]) / 3.0;
            visit(self.surface_at(DVec2::new(middle.x, middle.z)), triangle);
        }
    }

    fn layer(&self, number: u16, layers: &[GroundLayer]) -> Option<GroundLayer> {
        layers.get(usize::from(number)).or(layers.first()).copied()
    }

    /// A small square with all there is on it. `layers` are all materials of the terrain, and `kinds` is the number of its first kind of
    /// grass.
    pub fn small(&self, key: TileKey, layers: &[GroundLayer], kinds: u16) -> Option<Ground> {
        let tile = self.map.tile(key)?;
        let made = self.made(&tile, layers, kinds);
        made.inspect_err(|error| tracing::warn!("terrain {} {key:?}: {error}", self.map.name()))
            .ok()
    }

    fn made(&self, tile: &Tile, layers: &[GroundLayer], kinds: u16) -> Result<Ground, BadGround> {
        let (corner, step) = (tile.key.corner(), tile.spacing());
        // the heights around the square, so that the light doesn't break at its edge
        let beyond = |x: i64, z: i64| self.map.height(corner + DVec2::new(x as f64, z as f64) * step);
        let mut ground = Ground::new(TILE, tile.cells, &tile.heights, &beyond)?;
        let own: Vec<GroundLayer> = (tile.layers.iter())
            .filter_map(|number| self.layer(*number, layers))
            .collect();
        match (&tile.paint, own.first()) {
            (Some(paint), Some(_)) => ground = ground.painted(own, paint.side, &paint.weights)?,
            (None, Some(first)) => ground = ground.covered(*first),
            _ => {}
        }
        if let Some(holes) = &tile.holes {
            ground = ground.cut(holes.side, &holes.mask)?;
        }
        if let Some(grass) = &tile.grass {
            let numbers = grass.kinds.iter().map(|kind| kinds.saturating_add(*kind)).collect();
            ground = ground.grown(numbers, grass.side, &grass.density)?;
        }
        Ok(ground)
    }

    /// A square of a kilometre with a point every 20 m, for the distance.
    pub fn large(&self, square: Square, tiles: &[TileKey], layers: &[GroundLayer]) -> Option<Ground> {
        let corner = DVec2::new(f64::from(square.0), f64::from(square.1)) * CELL;
        // from the disk, not from those kept for walking, which these would push out
        let read: HashMap<TileKey, Tile> = (tiles.iter())
            .filter_map(|key| Some((*key, self.map.read(*key).ok()?)))
            .collect();
        let find = |point: DVec2| {
            // the last points are on the edge of the next square
            let inside = point.min(corner + CELL - 0.01).max(corner);
            read.get(&TileKey::at(inside)).map(|tile| (tile, inside))
        };
        let step = CELL / LARGE_CELLS as f64;
        let height = |x: i64, z: i64| {
            let (tile, inside) = find(corner + DVec2::new(x as f64, z as f64) * step)?;
            Some(tile.height_of_grid(inside))
        };
        let side = LARGE_CELLS as i64 + 1;
        let known: Vec<Option<f64>> = (0..side * side)
            .map(|at| height(at % side, at / side))
            .collect();
        let count = known.iter().flatten().count();
        if count == 0 {
            return None;
        }
        let mean = known.iter().flatten().sum::<f64>() / count as f64;
        let heights: Vec<f32> = known
            .iter()
            .map(|height| height.unwrap_or(mean) as f32)
            .collect();
        let samples = LARGE_PAINT + 1;
        let place = |at: usize| {
            let at = DVec2::new((at % samples) as f64, (at / samples) as f64);
            corner + at * (CELL / LARGE_PAINT as f64)
        };
        let shown: Vec<Option<u16>> = (0..samples * samples)
            .map(|at| find(place(at)).map(|(tile, inside)| tile.layer_at(inside)))
            .collect();
        let mut counts: HashMap<u16, usize> = HashMap::new();
        for layer in shown.iter().flatten() {
            *counts.entry(*layer).or_default() += 1;
        }
        let mut most: Vec<(u16, usize)> = counts.into_iter().collect();
        most.sort_by_key(|(layer, count)| (std::cmp::Reverse(*count), *layer));
        most.truncate(MOST_LAYERS);
        let mut weights = vec![0_u8; most.len() * samples * samples];
        for (at, layer) in shown.iter().enumerate() {
            let plane = most.iter().position(|(other, _)| Some(*other) == *layer);
            if let Some(weight) = weights.get_mut(plane.unwrap_or(0) * samples * samples + at) {
                *weight = 255;
            }
        }
        let own: Vec<GroundLayer> = (most.iter())
            .filter_map(|(number, _)| self.layer(*number, layers))
            .collect();
        let beyond = |x: i64, z: i64| height(x.clamp(0, side - 1), z.clamp(0, side - 1));
        let mut ground = Ground::new(CELL, LARGE_CELLS, &heights, &beyond)
            .and_then(|ground| ground.painted(own, samples, &weights))
            .ok()?;
        if read.len() < 16 {
            // where there is no small square there is nothing to stand on either
            let mask: Vec<u8> = shown
                .iter()
                .map(|layer| if layer.is_none() { 255 } else { 0 })
                .collect();
            ground = ground.cut(samples, &mask).ok()?;
        }
        Some(ground)
    }
}

/// The waters on a terrain, as triangles of a scenery.
pub fn waters(map: &Heightmap) -> impl Iterator<Item = Triangles> {
    let manifest = map.manifest();
    manifest.water.iter().map(|water| {
        let size = water.size.filter(|size| *size > 0.0).unwrap_or(USUAL_SIZE);
        let (origin, vertices) = water_triangles(water, size.into());
        let material = water.material.as_ref().unwrap_or(&manifest.water_material);
        Triangles {
            surface: Surface {
                material: Some(Name::from(material.as_str())),
                ..Surface::default()
            },
            origin,
            vertices,
            at: rsz_text::Location::new(format!("terrain/{}", map.name()), 0),
        }
    })
}

/// The pieces of a terrain with a surface of their own, as triangles of a scenery. Those which are painted on the ground are in the paint
/// of its squares.
pub fn patches(map: &Heightmap) -> Vec<Triangles> {
    /// Triangles of one surface in one piece.
    const MOST: usize = 20_000;
    let manifest = map.manifest();
    let drawn = |patch: &&Patch| !matches!(patch.ground, PatchGround::Painted { .. });
    let mut all = Vec::new();
    for patch in manifest.patches.iter().filter(drawn) {
        let triangles = patch_triangles(patch, &|point| map.height(point));
        let size = f64::from(patch.size.filter(|size| *size > 0.0).unwrap_or(USUAL_SIZE));
        let (sin, cos) = f64::from(patch.rotation).to_radians().sin_cos();
        for some in triangles.chunks(MOST) {
            let first = some[0][0];
            // the squares of the ground are counted from their middles
            let middle = |along: f64| (along / CELL).floor() * CELL + CELL * 0.5;
            let origin = DVec3::new(middle(first.x), 0.0, middle(first.z));
            let corner = |triangle: &[DVec3; 3], at: usize| {
                let normal = (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
                let normal = normal.normalize_or(DVec3::Y);
                let point = triangle[at];
                Vertex {
                    position: (point - origin).as_vec3().to_array(),
                    normal: (normal * normal.y.signum()).as_vec3().to_array(),
                    uv: [
                        ((point.x * cos + point.z * sin) / size) as f32,
                        ((point.z * cos - point.x * sin) / size) as f32,
                    ],
                }
            };
            all.push(Triangles {
                surface: Surface {
                    material: Some(Name::from(patch.material_of(manifest))),
                    ..Surface::default()
                },
                origin,
                vertices: some
                    .iter()
                    .flat_map(|triangle| [0, 1, 2].map(|at| corner(triangle, at)))
                    .collect(),
                at: rsz_text::Location::new(format!("terrain/{}", map.name()), 0),
            });
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use rsz_render::MaterialId;
    use rsz_text::{Diagnostics, MemoryFiles};

    use super::*;

    struct Nothing;
    impl rsz_scenery::world::Listing for Nothing {
        fn folders(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn files(&self, _: &str) -> Vec<String> {
            Vec::new()
        }
        fn state(&self, _: &str) -> Option<rsz_scenery::world::FileState> {
            None
        }
    }

    fn heights(description: &str) -> (Heights, Vec<GroundSurface>) {
        let mut files = MemoryFiles::default();
        files.insert("terrain/flat/terrain.yaml", description);
        let map = Heightmap::open(&files, &files, &Nothing, "flat", &Diagnostics::default());
        let mut surfaces = Vec::new();
        (Heights::new(map, &mut surfaces), surfaces)
    }

    #[test]
    fn a_tile_is_made_with_the_materials_painted_on_it() {
        let (heights, surfaces) = heights("version: 1\nlayers:\n  - grass\n  - sand\n");
        assert_eq!(surfaces.len(), 2);
        let layer = |material: u32| GroundLayer {
            material: MaterialId(material),
            size: 8.0,
            rotation: 0.0,
        };
        let mut tile = Tile::flat(TileKey::at(DVec2::ZERO), 5.0, 7.0);
        tile.layers = vec![1];
        let ground = heights.made(&tile, &[layer(4), layer(5)], 0).expect("it is sound");
        assert_eq!(ground.height(DVec2::splat(100.0)), Some(7.0));
        assert!(
            heights
                .small(TileKey::at(DVec2::ZERO), &[layer(4)], 0)
                .is_none()
        );
        assert!(heights.large((0, 0), &[], &[layer(4)]).is_none());
        assert!(heights.squares().is_empty());
    }
}
