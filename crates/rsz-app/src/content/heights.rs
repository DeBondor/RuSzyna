// SPDX-License-Identifier: MPL-2.0
//! The ground given as a grid of heights, as meshes beside the triangles of the text. The heights stay on the disk; a square of the ground
//! is made of them when it is needed.

use rsz_core::glam::{DVec2, DVec3, Vec2, Vec3};
use rsz_render::mesh::MeshVertex;
use rsz_scenery::heightmap::{Heightmap, Mesh, TILE, Tile, TileKey, max_stride, water_triangles};
use rsz_scenery::{CELL, Name, Surface, Triangles};

use crate::content::ground::{GroundMesh, GroundSurface, Square};

/// The points of the ground nearby are at least so far from each other, metres; where tracks were cut in the files have them closer.
const FINE: f64 = 2.0;
/// The same for the ground far away.
const COARSE: f64 = 20.0;
/// Squares farther away than this are the coarse ones, metres.
pub const FAR: f64 = 1500.0;
/// The size of a texture which says none, metres.
const USUAL_SIZE: f32 = 8.0;

/// A terrain of heights, with the numbers its materials have among the surfaces of the ground.
pub struct Heights {
    map: Heightmap,
    /// The surface of the first material for the ground nearby. Two for each follow: nearby and far away.
    first: u32,
    /// How often the texture of each repeats in a metre, and how it is turned.
    turns: Vec<Vec2>,
}

impl Heights {
    /// Puts the materials of a terrain at the end of the surfaces.
    pub fn new(map: Heightmap, surfaces: &mut Vec<GroundSurface>) -> Self {
        let first = surfaces.len() as u32;
        let layers = &map.manifest().layers;
        for layer in layers {
            let near = GroundSurface {
                material: Some(layer.material.as_str().into()),
                colour: [1.0; 3],
                nearest: 0.0,
                farthest: FAR as f32,
            };
            let far = GroundSurface {
                // a square is looked at by its nearest point and by its farthest: so one takes over from the other
                nearest: (FAR + CELL * std::f64::consts::FRAC_1_SQRT_2) as f32,
                farthest: f32::INFINITY,
                ..near.clone()
            };
            surfaces.extend([near, far]);
        }
        let turns = layers
            .iter()
            .map(|layer| {
                let size = layer.size.filter(|size| *size > 0.0).unwrap_or(USUAL_SIZE);
                Vec2::from_angle(layer.rotation.to_radians()) / size
            })
            .collect();
        Self { map, first, turns }
    }

    /// The squares of a kilometre it reaches into.
    pub fn squares(&self) -> impl Iterator<Item = Square> {
        self.map.tiles().iter().map(|tile| {
            let middle = tile.corner() + DVec2::splat(TILE * 0.5);
            ((middle.x / CELL).floor() as i32, (middle.y / CELL).floor() as i32)
        })
    }

    /// The ground of a square of a kilometre, counted from its middle at height 0 as the triangles of the text are.
    /// `fine` is that for places nearer than [`FAR`], the coarse one is for the others.
    pub fn read(&self, square: Square, fine: bool) -> Vec<GroundMesh> {
        let (far, spacing) = if fine { (0, FINE) } else { (1, COARSE) };
        let corner = DVec2::new(f64::from(square.0), f64::from(square.1)) * CELL;
        let middle = corner + DVec2::splat(CELL * 0.5);
        let origin = DVec3::new(middle.x, 0.0, middle.y);
        let count = (CELL / TILE).round() as i32;
        let mut meshes = Vec::new();
        for (x, z) in (0..count).flat_map(|x| (0..count).map(move |z| (x, z))) {
            let place = corner + (DVec2::new(f64::from(x), f64::from(z)) + 0.5) * TILE;
            let Some(tile) = self.map.tile(TileKey::at(place)) else {
                continue;
            };
            let mesh = self.map.mesh(&tile, stride(&tile, spacing));
            self.split(&tile, &mesh, far, origin, &mut meshes);
        }
        meshes
    }

    /// Splits a mesh by the material there is most of under each triangle.
    fn split(&self, tile: &Tile, mesh: &Mesh, far: u32, origin: DVec3, out: &mut Vec<GroundMesh>) {
        let moved = (mesh.origin - origin).as_vec3();
        let middle = DVec2::new(mesh.origin.x, mesh.origin.z);
        let mut parts: Vec<(u16, GroundMesh, Vec<u32>)> = Vec::new();
        for corners in mesh.indices.as_chunks::<3>().0 {
            let Some(points) = corners
                .iter()
                .map(|corner| mesh.vertices.get(*corner as usize))
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let centre = points
                .iter()
                .map(|point| DVec2::new(point.position[0].into(), point.position[2].into()))
                .sum::<DVec2>()
                / 3.0
                + middle;
            if tile.is_hole(centre) {
                continue;
            }
            let layer = tile.layer_at(centre);
            let layer = if usize::from(layer) < self.turns.len() {
                layer
            } else {
                0
            };
            let at = parts
                .iter()
                .position(|(own, ..)| *own == layer)
                .unwrap_or_else(|| {
                    let surface = self.first + u32::from(layer) * 2 + far;
                    let made = GroundMesh {
                        surface,
                        origin,
                        vertices: Vec::new(),
                        indices: Vec::new(),
                    };
                    parts.push((layer, made, vec![u32::MAX; mesh.vertices.len()]));
                    parts.len() - 1
                });
            let (_, part, known) = &mut parts[at];
            let turn = self.turns.get(usize::from(layer)).copied().unwrap_or(Vec2::X);
            for (corner, point) in corners.iter().zip(points) {
                let number = &mut known[*corner as usize];
                if *number == u32::MAX {
                    *number = part.vertices.len() as u32;
                    part.vertices.push(MeshVertex {
                        position: Vec3::from(point.position) + moved,
                        normal: Vec3::from(point.normal),
                        uv: turn.rotate(point.uv.into()),
                    });
                }
                part.indices.push(*number);
            }
        }
        out.extend(parts.into_iter().map(|(_, part, _)| part));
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

/// Every so many-th point is taken, so that they lie `spacing` metres apart or a little closer.
fn stride(tile: &Tile, spacing: f64) -> usize {
    let mut stride = 1;
    while (stride * 2) as f64 * tile.spacing() <= spacing && stride < max_stride(tile.cells) {
        stride *= 2;
    }
    stride
}

#[cfg(test)]
mod tests {
    use rsz_text::{Diagnostics, MemoryFiles};

    use super::*;

    #[test]
    fn points_lie_as_close_as_asked() {
        let tile = |spacing: f32| Tile::flat(TileKey::at(DVec2::ZERO), spacing, 1.0);
        assert_eq!(
            [0.5, 1.0, 2.0, 5.0].map(|spacing| stride(&tile(spacing), FINE)),
            [4, 2, 1, 1]
        );
        assert_eq!(stride(&tile(5.0), COARSE), 4);
    }

    #[test]
    fn a_tile_is_split_by_its_materials() {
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
        let files = MemoryFiles::default();
        let map = Heightmap::open(&files, &files, &Nothing, "flat", &Diagnostics::default());
        let mut surfaces = Vec::new();
        let heights = Heights::new(map, &mut surfaces);
        assert_eq!(surfaces.len(), 2);
        assert!(surfaces[1].nearest > surfaces[0].farthest);
        let tile = Tile::flat(TileKey::at(DVec2::ZERO), 5.0, 7.0);
        let mut meshes = Vec::new();
        heights.split(
            &tile,
            &tile.mesh(1, &|_| None),
            1,
            DVec3::new(500.0, 0.0, 500.0),
            &mut meshes,
        );
        assert_eq!(meshes.len(), 1);
        let mesh = &meshes[0];
        let corner = mesh.vertices[mesh.indices[0] as usize].position;
        assert!(
            corner.x < -240.0 && corner.z < -240.0,
            "from the middle of the square: {corner}"
        );
        assert_eq!(mesh.surface, 1);
        // the cells and the skirts around them
        assert!(mesh.indices.len() >= 50 * 50 * 6, "{}", mesh.indices.len());
        assert!(
            mesh.indices
                .iter()
                .all(|index| (*index as usize) < mesh.vertices.len())
        );
        assert!(heights.read((5, 5), true).is_empty());
    }
}
