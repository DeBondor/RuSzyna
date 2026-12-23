// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/skinning.cpp, model/skinning.h
//! Meshes which bend: bones, the weights of the vertices, and the matrices the graphics card moves them by.

use bytemuck::{Pod, Zeroable};
use rsz_core::glam::{Mat3, Mat4, Vec3};

use crate::geometry::Vertex;
use crate::model::SubmodelId;

/// A bone of a skeleton.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    /// The submodel which moves it.
    pub submodel: SubmodelId,
    /// From the frame of the model to that of the bone, as they were when the mesh was made.
    pub inverse_bind: Mat4,
}

/// Bones which move meshes. They are submodels of the model like any others, and hang on one another by its tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    /// The bones, as [`VertexWeights`] count them.
    pub bones: Vec<Bone>,
    /// The submodel the bones hang from, if the file says.
    pub root: Option<SubmodelId>,
}

impl Skeleton {
    /// The matrices which move the vertices of a mesh, in the order of the bones. A vertex goes to the sum of them by its
    /// weights, in the frame of the mesh, so the mesh is drawn with its own transform as any other.
    ///
    /// `mesh` is the submodel with the mesh, and `transforms` the matrices from the submodels to the model, as
    /// [`Model::pose`](crate::Model::pose) gives them. With everything as it was when the mesh was made all the matrices
    /// change nothing.
    pub fn palette(&self, mesh: SubmodelId, transforms: &[Mat4]) -> Vec<Mat4> {
        let transform = |id: SubmodelId| transforms.get(id.index()).copied().unwrap_or(Mat4::IDENTITY);
        let to_mesh = Some(transform(mesh).inverse()).filter(Mat4::is_finite);
        let to_mesh = to_mesh.unwrap_or(Mat4::IDENTITY);
        let bones = self.bones.iter();
        bones
            .map(|bone| to_mesh * transform(bone.submodel) * bone.inverse_bind)
            .collect()
    }
}

/// Whether the matrices leave the vertices where they are, so that the mesh can be drawn as one which doesn't bend. `reach` is
/// how far from the origin of the model the bones and the mesh are, m: the rounding of a shift grows with it.
pub fn at_rest(palette: &[Mat4], tolerance: f32, reach: f32) -> bool {
    palette.iter().all(|matrix| {
        let off = *matrix - Mat4::IDENTITY;
        let turned = off.x_axis.abs().max(off.y_axis.abs()).max(off.z_axis.abs());
        turned.max_element() <= tolerance && off.w_axis.abs().max_element() <= tolerance * reach.max(1.0)
    })
}

/// The bones a vertex follows and how much each, laid out as a vertex buffer has it: 32 bytes. The weights add up to 1.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct VertexWeights {
    /// Of the [`Skeleton`].
    pub bones: [u32; 4],
    /// How much of each.
    pub weights: [f32; 4],
}

impl VertexWeights {
    /// Wholly one bone.
    pub fn whole(bone: u32) -> Self {
        Self {
            bones: [bone, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }

    /// Any weights made to add up to 1. A vertex with none follows the first bone.
    pub fn new(bones: [u32; 4], weights: [f32; 4]) -> Self {
        let total: f32 = weights.iter().sum();
        if !(total.is_finite() && total > 0.0) || weights.iter().any(|weight| *weight < 0.0) {
            return Self::whole(0);
        }
        Self {
            bones,
            weights: weights.map(|weight| weight / total),
        }
    }

    /// The matrix the vertex goes by. A bone the palette hasn't moves nothing.
    pub fn matrix(&self, palette: &[Mat4]) -> Mat4 {
        let mut sum = Mat4::ZERO;
        for (bone, weight) in self.bones.iter().zip(self.weights) {
            if weight > 0.0 {
                sum += palette.get(*bone as usize).copied().unwrap_or(Mat4::IDENTITY) * weight;
            }
        }
        sum
    }
}

/// Moves vertices as the graphics card does: for picking, for shadows on the processor, and to check the shader by.
pub fn skin_vertices(rest: &[Vertex], weights: &[VertexWeights], palette: &[Mat4]) -> Vec<Vertex> {
    let moved = rest.iter().zip(weights).map(|(vertex, weights)| {
        let matrix = weights.matrix(palette);
        let axes = Mat3::from_mat4(matrix);
        let [x, y, z] = [axes.x_axis, axes.y_axis, axes.z_axis];
        // what is square to a surface stays so only by the inverse of the transposed matrix; its cofactors are the same but for
        // the length, and do for a flat one as well
        let cofactors = Mat3::from_cols(y.cross(z), z.cross(x), x.cross(y));
        let mirrors = if x.dot(y.cross(z)) < 0.0 { -1.0 } else { 1.0 };
        let direction = |moved: Vec3, still: Vec3| moved.try_normalize().unwrap_or(still);
        let tangent = vertex.tangent.truncate();
        Vertex {
            position: matrix.transform_point3(vertex.position),
            normal: direction(cofactors * vertex.normal * mirrors, vertex.normal),
            uv: vertex.uv,
            tangent: direction(axes * tangent, tangent).extend(vertex.tangent.w * mirrors),
        }
    });
    let mut moved: Vec<Vertex> = moved.collect();
    moved.extend(rest.iter().skip(weights.len()));
    moved
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use rsz_core::glam::Vec4;

    use super::*;

    fn vertex(position: Vec3, normal: Vec3) -> Vertex {
        Vertex {
            position,
            normal,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
            ..Vertex::default()
        }
    }

    /// The bone at the origin and one 2 m along z, which carry a mesh.
    fn skeleton() -> (Skeleton, [Mat4; 3]) {
        let tip = Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0));
        let bone = |submodel, bind: Mat4| Bone {
            submodel: SubmodelId(submodel),
            inverse_bind: bind.inverse(),
        };
        let skeleton = Skeleton {
            bones: vec![bone(1, Mat4::IDENTITY), bone(2, tip)],
            root: None,
        };
        (skeleton, [Mat4::IDENTITY, Mat4::IDENTITY, tip])
    }

    const MESH: SubmodelId = SubmodelId(0);

    #[test]
    fn vertices_stay_where_they_were_made() {
        let (skeleton, transforms) = skeleton();
        assert!(at_rest(&skeleton.palette(MESH, &transforms), 1e-5, 1.0));
        // where the model is makes no difference
        let place = Mat4::from_rotation_y(0.7) * Mat4::from_translation(Vec3::new(10.0, 5.0, -3.0));
        let placed = transforms.map(|transform| place * transform);
        assert!(at_rest(&skeleton.palette(MESH, &placed), 1e-4, 1.0));
        let far = Mat4::from_translation(Vec3::new(1500.0, 40.0, -2300.0));
        let placed = transforms.map(|transform| far * transform);
        assert!(at_rest(&skeleton.palette(MESH, &placed), 1e-5, 2300.0));
        let moved = [Mat4::from_translation(Vec3::new(0.0, 0.1, 0.0))];
        assert!(!at_rest(&moved, 1e-5, 1.0) && !at_rest(&moved, 1e-5, 2300.0));
    }

    #[test]
    fn turned_bone_moves_its_vertices_by_their_weights() {
        let (skeleton, mut transforms) = skeleton();
        // about x at its place: +z goes to -y, +y to +z
        transforms[2] *= Mat4::from_rotation_x(FRAC_PI_2);
        let palette = skeleton.palette(MESH, &transforms);
        assert!(!at_rest(&palette, 1e-5, 1.0));
        let rest = [1.0, 3.0, 2.0].map(|z| vertex(Vec3::new(0.0, 0.0, z), Vec3::Y));
        let half = VertexWeights::new([0, 1, 0, 0], [1.0, 1.0, 0.0, 0.0]);
        let weights = [VertexWeights::whole(0), VertexWeights::whole(1), half];
        let out = skin_vertices(&rest, &weights, &palette);
        let near = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-4), "{a} {b}");
        near(out[0].position, Vec3::new(0.0, 0.0, 1.0));
        near(out[0].normal, Vec3::Y);
        near(out[1].position, Vec3::new(0.0, -1.0, 2.0));
        near(out[1].normal, Vec3::Z);
        assert_eq!(out[1].tangent.w, 1.0);
        // the place it turns about stays whatever the weights are
        near(out[2].position, Vec3::new(0.0, 0.0, 2.0));
        assert!((out[2].normal.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn normals_stay_square_to_a_stretched_and_a_mirrored_surface() {
        let rest = [vertex(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0).normalize())];
        let weights = [VertexWeights::whole(0)];
        let skin = |scale| skin_vertices(&rest, &weights, &[Mat4::from_scale(scale)])[0];
        let stretched = skin(Vec3::new(2.0, 1.0, 1.0));
        let expected = Vec3::new(0.5, 1.0, 0.0).normalize();
        assert!(stretched.normal.abs_diff_eq(expected, 1e-5));
        assert_eq!(stretched.tangent.w, 1.0);
        let mirrored = skin(Vec3::new(-1.0, 1.0, 1.0));
        let expected = Vec3::new(-1.0, 1.0, 0.0).normalize();
        assert!(mirrored.normal.abs_diff_eq(expected, 1e-5));
        assert_eq!(mirrored.tangent.w, -1.0);
    }

    #[test]
    fn weights_add_up_and_missing_bones_move_nothing() {
        let weights = VertexWeights::new([0, 1, 0, 0], [128.0, 127.0, 0.0, 0.0]);
        assert_eq!(weights.weights[0], 128.0 / 255.0);
        assert!((weights.weights.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert_eq!(
            VertexWeights::new([5, 6, 0, 0], [0.0; 4]),
            VertexWeights::whole(0)
        );
        assert_eq!(VertexWeights::new([5; 4], [f32::NAN; 4]), VertexWeights::whole(0));
        let shift = [Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0))];
        assert_eq!(VertexWeights::whole(7).matrix(&shift), Mat4::IDENTITY);
        let rest = [vertex(Vec3::ONE, Vec3::Y)];
        assert_eq!(
            skin_vertices(&rest, &[], &shift),
            rest,
            "without weights nothing moves"
        );
    }
}
