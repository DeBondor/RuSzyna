// SPDX-License-Identifier: MPL-2.0
//! The ground: triangles in the coordinates of the world cut into square pieces, each with an origin of its own, so that the numbers on
//! the card are small and whole pieces are left out when they aren't seen.

use std::collections::BTreeMap;

use glam::{DMat4, DVec3, Vec2, Vec3};

use crate::frame::Instance;
use crate::ids::{MaterialId, ModelId};
use crate::mesh::{MeshVertex, PreparedModel};

/// A corner of a triangle of the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundVertex {
    /// In the world, metres.
    pub position: DVec3,
    /// Away from the ground. Of no length: it is taken from the triangle.
    pub normal: Vec3,
    /// Place in the texture.
    pub uv: Vec2,
}

/// A piece of the ground.
#[derive(Clone, Debug)]
pub struct Piece {
    /// Its middle in the world.
    pub origin: DVec3,
    /// Its triangles.
    pub model: PreparedModel,
}

impl Piece {
    /// The instance to put into the [`Scenery`](crate::Scenery), once the model has been given to the
    /// [`Resources`](crate::Resources).
    pub fn instance(&self, model: ModelId) -> Instance {
        Instance {
            shadows: false,
            ..Instance::new(0, model, DMat4::from_translation(self.origin))
        }
    }
}

/// Cuts triangles into pieces `side` metres wide. A triangle belongs to the piece its middle lies in; triangles with broken numbers are
/// left out.
pub fn cut(triangles: impl IntoIterator<Item = (MaterialId, [GroundVertex; 3])>, side: f64) -> Vec<Piece> {
    let side = if side.is_finite() { side.max(1.0) } else { 500.0 };
    type Triangles = Vec<[GroundVertex; 3]>;
    let mut squares: BTreeMap<(i64, i64), BTreeMap<MaterialId, Triangles>> = BTreeMap::new();
    for (material, triangle) in triangles {
        if !triangle
            .iter()
            .all(|corner| corner.position.is_finite() && corner.uv.is_finite())
        {
            continue;
        }
        let middle = (triangle[0].position + triangle[1].position + triangle[2].position) / 3.0;
        // the numbers become whole ones of a limited size for anything finite
        let square = ((middle.x / side).floor() as i64, (middle.z / side).floor() as i64);
        squares
            .entry(square)
            .or_default()
            .entry(material)
            .or_default()
            .push(triangle);
    }
    let mut pieces = Vec::with_capacity(squares.len());
    for materials in squares.into_values() {
        let corners = || {
            materials
                .values()
                .flatten()
                .flatten()
                .map(|corner| corner.position)
        };
        let low = corners().fold(DVec3::INFINITY, DVec3::min);
        let high = corners().fold(DVec3::NEG_INFINITY, DVec3::max);
        let origin = (low + high) * 0.5;
        let mut model = PreparedModel::default();
        for (material, triangles) in &materials {
            let vertices: Vec<_> = triangles
                .iter()
                .flat_map(|triangle| {
                    let edge = |to: usize| triangle[to].position - triangle[0].position;
                    let flat = edge(1).cross(edge(2)).normalize_or(DVec3::Y).as_vec3();
                    triangle.map(|corner| MeshVertex {
                        position: (corner.position - origin).as_vec3(),
                        normal: if corner.normal.length_squared() > 1e-6 {
                            corner.normal
                        } else {
                            flat
                        },
                        uv: corner.uv,
                    })
                })
                .collect();
            let indices: Vec<u32> = (0..vertices.len() as u32).collect();
            model.add_mesh(&vertices, &indices, *material);
        }
        pieces.push(Piece { origin, model });
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle(x: f64, z: f64) -> [GroundVertex; 3] {
        [(0.0, 0.0), (0.0, 10.0), (10.0, 0.0)].map(|(dx, dz)| GroundVertex {
            position: DVec3::new(x + dx, 100.0, z + dz),
            normal: Vec3::ZERO,
            uv: Vec2::new(dx as f32, dz as f32) / 10.0,
        })
    }

    #[test]
    fn far_ground_is_cut_into_pieces_with_small_numbers() {
        let (grass, sand) = (MaterialId(1), MaterialId(2));
        let ground = [
            (grass, triangle(90_000.0, -70_000.0)),
            (sand, triangle(90_020.0, -70_000.0)),
            (grass, triangle(90_600.0, -70_000.0)),
        ];
        let pieces = cut(ground, 500.0);
        assert_eq!(pieces.len(), 2);
        let whole: usize = pieces.iter().map(|piece| piece.model.triangles()).sum();
        assert_eq!(whole, 3);
        let first = pieces
            .iter()
            .find(|piece| piece.model.parts().len() == 2)
            .expect("two materials in a square");
        assert!(
            (first.origin - DVec3::new(90_015.0, 100.0, -69_995.0)).length() < 1e-6,
            "{}",
            first.origin
        );
        assert!(first.model.ball().1 < 30.0);
    }

    #[test]
    fn broken_triangles_are_left_out() {
        let mut broken = triangle(0.0, 0.0);
        broken[1].position.y = f64::NAN;
        assert!(cut([(MaterialId(0), broken)], 100.0).is_empty());
        assert_eq!(cut([(MaterialId(0), triangle(1e300, 0.0))], 100.0).len(), 1);
    }
}
