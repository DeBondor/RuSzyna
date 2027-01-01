// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/geometrybank.cpp, model/Model3d.cpp
//! Triangles, and what is worked out of them as a model is read.

use bytemuck::{Pod, Zeroable};
use rsz_core::glam::{Mat4, Vec2, Vec3, Vec4};

use crate::bounds::Aabb;

/// A corner of a triangle, laid out as a vertex buffer has it: 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    /// In the frame of the submodel, m.
    pub position: Vec3,
    /// Of unit length, unless [`Normals`](crate::Normals) says otherwise.
    pub normal: Vec3,
    /// The place in the texture.
    pub uv: Vec2,
    /// The direction `u` grows in, and in `w` the sign of the direction `v` does.
    pub tangent: Vec4,
}

impl Vertex {
    /// Puts something in place of what is no number: the middle of the submodel for the position, up for the normal, which has to
    /// have a length as well. Tells whether there was any.
    pub(crate) fn mend_place(&mut self) -> bool {
        let position = self.position.is_finite();
        let normal = self.normal.length_squared().is_finite();
        let uv = self.uv.is_finite();
        if !position {
            self.position = Vec3::ZERO;
        }
        if !normal {
            self.normal = Vec3::Y;
        }
        if !uv {
            self.uv = Vec2::ZERO;
        }
        !(position && normal && uv)
    }

    /// Puts a direction across the normal in place of a tangent which is no number, as thousands of the binary models of the
    /// game have for some of their vertices.
    pub(crate) fn mend_tangent(&mut self) -> bool {
        if self.tangent.is_finite() {
            return false;
        }
        let sign = if self.tangent.w == -1.0 { -1.0 } else { 1.0 };
        self.tangent = tangent_across(self.normal, Vec3::ZERO)
            .normalize_or(Vec3::X)
            .extend(sign);
        true
    }
}

/// The triangles of a submodel: every three indices make one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Geometry {
    pub(crate) vertices: Vec<Vertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) user_data: Vec<Vec4>,
    pub(crate) levels: Vec<crate::simplify::SimplifiedMesh>,
}

impl Geometry {
    /// Triangles of the vertices. Without indices every three vertices make one. `None` if an index is past the vertices,
    /// the last triangle isn't whole or there are too many vertices.
    pub fn new(vertices: Vec<Vertex>, indices: Option<Vec<u32>>) -> Option<Self> {
        let count = u32::try_from(vertices.len()).ok()?;
        let indices = indices.unwrap_or_else(|| (0..count).collect());
        let valid = indices.len().is_multiple_of(3) && indices.iter().all(|&index| index < count);
        valid.then_some(Self {
            vertices,
            indices,
            user_data: Vec::new(),
            levels: Vec::new(),
        })
    }

    /// Adds data for the shader of the material, four numbers for each vertex. `None` if there are more or fewer.
    pub fn with_user_data(mut self, user_data: Vec<Vec4>) -> Option<Self> {
        (user_data.len() == self.vertices.len()).then(|| {
            self.user_data = user_data;
            self
        })
    }

    /// The vertices.
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }

    /// Places in [`Geometry::vertices`], all of them valid, three for each triangle.
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    /// Data for the shader of the material, four numbers for each vertex; mostly empty.
    pub fn user_data(&self) -> &[Vec4] {
        &self.user_data
    }

    /// Simplified levels of detail, from finest to coarsest; empty unless [`LoadOptions::simplify`](crate::LoadOptions::simplify) was on.
    pub fn levels(&self) -> &[crate::simplify::SimplifiedMesh] {
        &self.levels
    }

    /// The corners of the triangles, in the frame of the submodel.
    pub fn triangles(&self) -> impl ExactSizeIterator<Item = [Vec3; 3]> + '_ {
        let corner = |index: u32| self.vertices[index as usize].position;
        let (triangles, _) = self.indices.as_chunks::<3>();
        triangles.iter().map(move |triangle| triangle.map(corner))
    }

    /// The box around the vertices, in the frame of the submodel.
    pub fn bounds(&self) -> Option<Aabb> {
        Aabb::around(self.vertices.iter().map(|vertex| vertex.position))
    }

    /// The height of the highest vertex after a transform, 0 if all are below that. The original measures the shoes of
    /// the pantographs with it.
    pub fn highest(&self, transform: &Mat4) -> f32 {
        self.vertices
            .iter()
            .map(|vertex| transform.transform_point3(vertex.position).y)
            .fold(0.0, f32::max)
    }

    /// Works the tangents out of the texture coordinates, by the method of E. Lengyel. Does nothing if they are there.
    pub(crate) fn calculate_tangents(&mut self) {
        if self.vertices.first().is_none_or(|vertex| vertex.tangent.w != 0.0) {
            return;
        }
        let mut along = vec![[Vec3::ZERO; 2]; self.vertices.len()];
        for triangle in self.indices.as_chunks::<3>().0 {
            let corners = triangle.map(|index| index as usize);
            let [a, b, c] = corners.map(|corner| self.vertices[corner]);
            let (e1, e2) = (b.position - a.position, c.position - a.position);
            let (s1, s2) = (b.uv.x - a.uv.x, c.uv.x - a.uv.x);
            let (t1, t2) = (b.uv.y - a.uv.y, c.uv.y - a.uv.y);
            let area = s1 * t2 - s2 * t1;
            let r = 1.0 / if area == 0.0 { 1.0 } else { area };
            let u = (e1 * t2 - e2 * t1) * r;
            let v = (e2 * s1 - e1 * s2) * r;
            for corner in corners {
                along[corner][0] += u;
                along[corner][1] += v;
            }
        }
        for (vertex, [u, v]) in self.vertices.iter_mut().zip(along) {
            let sign = if vertex.normal.cross(u).dot(v) < 0.0 {
                -1.0
            } else {
                1.0
            };
            vertex.tangent = tangent_across(vertex.normal, u)
                .normalize_or(Vec3::X)
                .extend(sign);
        }
    }

    /// Puts vertices which are the same, within a tolerance, together. As in the original each is only compared with those
    /// close after it, so that large meshes don't take for ever.
    pub(crate) fn weld(vertices: Vec<Vertex>, tolerance: f32) -> Self {
        const RANGE: usize = 1000;
        let near = |a: &Vertex, b: &Vertex| {
            let near = |a: f32, b: f32| (a - b).abs() < tolerance;
            near(a.position.x, b.position.x)
                && near(a.position.y, b.position.y)
                && near(a.position.z, b.position.z)
                && near(a.normal.x, b.normal.x)
                && near(a.normal.y, b.normal.y)
                && near(a.normal.z, b.normal.z)
                && near(a.uv.x, b.uv.x)
                && near(a.uv.y, b.uv.y)
        };
        let mut indices: Vec<u32> = (0..vertices.len() as u32).collect();
        let mut kept: Vec<Vertex> = Vec::new();
        for (at, vertex) in vertices.iter().enumerate() {
            if (indices[at] as usize) < at {
                continue; // put together with an earlier one
            }
            indices[at] = kept.len() as u32;
            let end = vertices.len().min(at + RANGE);
            for (other, index) in vertices[at + 1..end].iter().zip(&mut indices[at + 1..end]) {
                if near(vertex, other) {
                    *index = kept.len() as u32;
                }
            }
            kept.push(*vertex);
        }
        Self {
            vertices: kept,
            indices,
            user_data: Vec::new(),
            levels: Vec::new(),
        }
    }
}

/// The part of a direction which is across the normal, or any direction across it if there is none.
fn tangent_across(normal: Vec3, direction: Vec3) -> Vec3 {
    let long = |vector: &Vec3| vector.length_squared() > 1e-12;
    let axis = if normal.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    Some(direction - normal * normal.dot(direction))
        .filter(long)
        .or_else(|| Some(normal.cross(axis)).filter(long))
        .unwrap_or(Vec3::X)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(x: f32, y: f32, u: f32, v: f32) -> Vertex {
        Vertex {
            position: Vec3::new(x, y, 0.0),
            normal: Vec3::Z,
            uv: Vec2::new(u, v),
            tangent: Vec4::ZERO,
        }
    }

    #[test]
    fn faulty_triangles_are_refused() {
        let vertices = vec![vertex(0.0, 0.0, 0.0, 0.0); 3];
        assert!(Geometry::new(vertices.clone(), None).is_some());
        assert!(Geometry::new(vertices.clone(), Some(vec![0, 1, 3])).is_none());
        assert!(Geometry::new(vertices.clone(), Some(vec![0, 1])).is_none());
        assert!(Geometry::new(vertices[..2].to_vec(), None).is_none());
        let geometry = Geometry::new(vertices, None).unwrap();
        assert!(geometry.clone().with_user_data(vec![Vec4::ONE; 2]).is_none());
        assert!(geometry.with_user_data(vec![Vec4::ONE; 3]).is_some());
    }

    #[test]
    fn tangents_run_with_the_texture() {
        let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
        // the texture as it is, turned by a right angle, mirrored, and one spot of it on the whole triangle
        for (texture, tangent) in [
            (
                [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)],
                Vec4::new(1.0, 0.0, 0.0, 1.0),
            ),
            (
                [(0.0, 0.0), (0.0, 1.0), (-1.0, 0.0)],
                Vec4::new(0.0, -1.0, 0.0, 1.0),
            ),
            (
                [(0.0, 0.0), (-1.0, 0.0), (0.0, 1.0)],
                Vec4::new(-1.0, 0.0, 0.0, -1.0),
            ),
            ([(0.5, 0.5); 3], Vec4::new(0.0, 1.0, 0.0, 1.0)),
        ] {
            let vertices = corners
                .iter()
                .zip(texture)
                .map(|(&(x, y), (u, v))| vertex(x, y, u, v))
                .collect();
            let mut geometry = Geometry::new(vertices, None).unwrap();
            geometry.calculate_tangents();
            for vertex in geometry.vertices() {
                assert_eq!(vertex.tangent, tangent, "{texture:?}");
            }
        }
    }

    #[test]
    fn same_vertices_are_put_together() {
        let square = [
            (0.0, 0.0),
            (1.0, 0.0),
            (1.0, 1.0),
            (0.0, 0.0),
            (1.0, 1.000_001),
            (0.0, 1.0),
        ];
        let vertices: Vec<_> = square.iter().map(|&(x, y)| vertex(x, y, x, y)).collect();
        let welded = Geometry::weld(vertices.clone(), 1e-5);
        assert_eq!(welded.indices(), [0, 1, 2, 0, 2, 3]);
        assert_eq!(welded.vertices().len(), 4);
        // but not if they differ by more
        let apart = Geometry::weld(vertices, 1e-7);
        assert_eq!(apart.indices(), [0, 1, 2, 0, 3, 4]);
    }

    #[test]
    fn height_is_measured_after_the_transform() {
        let vertices = vec![
            vertex(0.0, 1.0, 0.0, 0.0),
            vertex(0.0, 3.0, 0.0, 0.0),
            vertex(0.0, 2.0, 0.0, 0.0),
        ];
        let geometry = Geometry::new(vertices, None).unwrap();
        assert_eq!(geometry.highest(&Mat4::from_translation(Vec3::Y)), 4.0);
        assert_eq!(geometry.highest(&Mat4::from_translation(Vec3::Y * -9.0)), 0.0);
    }
}
