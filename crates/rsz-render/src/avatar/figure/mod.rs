// SPDX-License-Identifier: MPL-2.0
//! People of the installation, brought to life.
//!
//! The people of MaSzyna stand on platforms and sit in trains as still models: one file for each, without bones. But most of them are
//! there twice, once standing and once sitting, and both are one skin bent by the same skeleton. From the two poses the bones, the
//! joints and what of the skin follows which bone are found again ([`parts`], [`joints`], [`weights`]), so that the same
//! person can walk, climb and wave.

pub mod joints;
mod lent;
pub mod parts;
pub mod weights;

use std::fmt;

use glam::{DVec3, Mat4, Vec3};
use rsz_model::eu07m::Rigged;
use rsz_model::rig::{Rig, Skin as Bent, VertexWeights};
use rsz_model::{Geometry, Kind, Model, Submodel, SubmodelId, Vertex};

use self::joints::Bones;
use self::parts::{Rigid, Skin};
use self::weights::{Known, Shares};
use super::Motion;
use super::skeleton::{ALL, BONES, Bone, Build};

/// Why no figure can be made of two models.
#[derive(Clone, Debug, PartialEq)]
pub enum NoFigure {
    /// One of them has no mesh.
    Empty,
    /// They aren't the same skin: so many corners of triangles each.
    Unlike(usize, usize),
    /// More corners than a person has.
    TooMany(usize),
    /// Something of a body wasn't found.
    Lacks(&'static str),
    /// The skin with the bones which were found doesn't sit as the model does: off by so many metres.
    Off(f64),
}

impl fmt::Display for NoFigure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "a model of a person without a mesh"),
            Self::Unlike(one, other) => write!(
                f,
                "the standing and the sitting person should be the same mesh, but have {one} and {other} corners"
            ),
            Self::TooMany(count) => write!(f, "{count} corners are too many for a person"),
            Self::Lacks(what) => write!(f, "{what} wasn't found in the model of a person"),
            Self::Off(off) => write!(
                f,
                "the bones found in a person bend it {:.1} cm off its sitting model",
                off * 100.0
            ),
        }
    }
}

impl std::error::Error for NoFigure {}

/// The most indices of a skin which is looked at.
const MOST: usize = 120_000;
/// How far the bent skin may be off the sitting model: in the mean, and for nineteen corners of twenty, metres.
const OFF: [f64; 2] = [0.014, 0.030];

/// Somebody of the installation, who can move.
#[derive(Clone, Debug)]
pub struct Figure {
    /// The model with its bones, in the frame of a person: `x` to the left, `y` up, `z` ahead, the origin on the floor.
    pub rigged: Rigged,
    /// The measures.
    pub build: Build,
    /// How tall they are, metres.
    pub height: f32,
    /// How far the bent skin is off the sitting model, metres.
    pub off: f32,
    /// The submodel of the first bone; the others follow it.
    bones: usize,
}

/// A mesh of a model where it stands in it.
struct Mesh<'a> {
    id: SubmodelId,
    submodel: &'a Submodel,
    geometry: &'a Geometry,
    transform: Mat4,
}

fn meshes(model: &Model) -> Vec<Mesh<'_>> {
    let rest = model.rest_transforms();
    model
        .iter()
        .filter_map(|(id, submodel)| {
            let geometry = submodel.geometry()?;
            let transform = rest.get(id.index()).copied().unwrap_or(Mat4::IDENTITY);
            (!geometry.indices().is_empty() && transform.is_finite()).then_some(Mesh {
                id,
                submodel,
                geometry,
                transform,
            })
        })
        .collect()
}

/// The mesh of the most triangles: the skin seen from near by.
fn finest<'a, 'm>(meshes: &'a [Mesh<'m>]) -> Option<&'a Mesh<'m>> {
    meshes.iter().max_by_key(|mesh| mesh.geometry.indices().len())
}

/// Where the corners of all triangles are in the model.
fn corners(mesh: &Mesh<'_>) -> Vec<DVec3> {
    let vertices = mesh.geometry.vertices();
    let places: Vec<DVec3> = vertices
        .iter()
        .map(|vertex| mesh.transform.transform_point3(vertex.position).as_dvec3())
        .collect();
    mesh.geometry
        .indices()
        .iter()
        .map(|&index| places[index as usize])
        .collect()
}

/// A vertex of a mesh in the frame of the person.
fn placed(vertex: &Vertex, transform: &Mat4) -> Vertex {
    let normals = transform.inverse().transpose();
    let tangent = transform.transform_vector3(vertex.tangent.truncate());
    Vertex {
        position: transform.transform_point3(vertex.position),
        normal: normals.transform_vector3(vertex.normal).normalize_or(Vec3::Y),
        uv: vertex.uv,
        tangent: tangent.normalize_or(Vec3::X).extend(vertex.tangent.w),
    }
}

fn matrix(rigid: &Rigid) -> Mat4 {
    Mat4::from_rotation_translation(rigid.turn.as_quat(), rigid.shift.as_vec3())
}

/// The skin of somebody in both poses.
fn skin_of(standing: &Model, sitting: &Model) -> Result<Skin, NoFigure> {
    let (own, other) = (meshes(standing), meshes(sitting));
    let one = corners(finest(&own).ok_or(NoFigure::Empty)?);
    let two = corners(finest(&other).ok_or(NoFigure::Empty)?);
    if one.len() != two.len() {
        return Err(NoFigure::Unlike(one.len(), two.len()));
    }
    if one.len() > MOST {
        return Err(NoFigure::TooMany(one.len()));
    }
    Ok(Skin::new(&one, &two))
}

impl Figure {
    /// Makes somebody who can move of their standing model and the sitting one.
    pub fn new(standing: &Model, sitting: &Model) -> Result<Self, NoFigure> {
        let bones = Bones::find(&skin_of(standing, sitting)?)?;
        Self::with(standing, &bones)
    }

    /// The same with the bones of somebody else, found in `like`, the standing and the sitting model of them: many people were made with
    /// one skeleton, and not each of them wears clothes it is seen through.
    pub fn like(standing: &Model, sitting: &Model, like: [&Model; 2]) -> Result<Self, NoFigure> {
        let bones = Bones::find(&skin_of(like[0], like[1])?)?;
        let own = bones
            .lent(&skin_of(standing, sitting)?)
            .ok_or(NoFigure::Lacks("the skeleton of another one"))?;
        Self::with(standing, &own)
    }

    fn with(standing: &Model, bones: &Bones) -> Result<Self, NoFigure> {
        let shares = weights::of_skin(bones);
        let [mean, most] = weights::wrong(bones, &shares);
        if !(mean <= OFF[0] && most <= OFF[1]) {
            return Err(NoFigure::Off(mean));
        }
        let own = meshes(standing);
        let skin = finest(&own).ok_or(NoFigure::Empty)?.id;
        Ok(Self::assembled(&own, skin, bones, &shares, mean))
    }

    /// The model with its skeleton.
    fn assembled(own: &[Mesh<'_>], skin: SubmodelId, bones: &Bones, shares: &[Shares], off: f64) -> Self {
        let upright = matrix(&bones.upright);
        let mut model = Model::default();
        let mut bent: Vec<(SubmodelId, Vec<VertexWeights>)> = Vec::new();
        let skin_vertices: Vec<Vertex> = own
            .iter()
            .filter(|mesh| mesh.id == skin)
            .flat_map(|mesh| {
                let transform = upright * mesh.transform;
                mesh.geometry
                    .vertices()
                    .iter()
                    .map(move |vertex| placed(vertex, &transform))
            })
            .collect();
        // each vertex of the finest mesh is one of the corners the bones were found by
        let mut of_vertex = vec![0; skin_vertices.len()];
        for mesh in own.iter().filter(|mesh| mesh.id == skin) {
            for (&vertex, &corner) in mesh.geometry.indices().iter().zip(&bones.skin.of_index) {
                of_vertex[vertex as usize] = corner;
            }
        }
        let own_shares: Vec<Shares> = of_vertex.iter().map(|&corner| shares[corner]).collect();
        let known = Known {
            places: skin_vertices.iter().map(|vertex| vertex.position).collect(),
            normals: skin_vertices.iter().map(|vertex| vertex.normal).collect(),
            shares: &own_shares,
        };
        for mesh in own {
            let transform = upright * mesh.transform;
            let vertices: Vec<Vertex> = mesh
                .geometry
                .vertices()
                .iter()
                .map(|vertex| placed(vertex, &transform))
                .collect();
            let shares = if mesh.id == skin {
                own_shares.iter().map(weights::packed).collect()
            } else {
                let at = |vertex: &Vertex| weights::packed(&known.at(vertex.position, vertex.normal));
                vertices.iter().map(at).collect()
            };
            let Some(geometry) = Geometry::new(vertices, Some(mesh.geometry.indices().to_vec())) else {
                continue;
            };
            let mut submodel = mesh.submodel.clone();
            submodel.kind = Kind::Mesh(geometry);
            submodel.transform = Mat4::IDENTITY;
            bent.push((model.add(None, submodel), shares));
        }
        let first = model.len();
        let places = bones.build.stand.places(&bones.build);
        let numbers: Vec<SubmodelId> = ALL
            .iter()
            .map(|&bone| {
                let mut submodel = Submodel::new(format!("{bone:?}"), Kind::Group);
                submodel.transform = Mat4::from(places[bone as usize]);
                model.add(None, submodel)
            })
            .collect();
        let mut rig = Rig::new(&model);
        for (mesh, weights) in bent {
            let skeleton = rig.add_skeleton(&model, mesh, &numbers);
            rig.skins.push((mesh, Bent { skeleton, weights }));
        }
        rig.release(&mut model);
        Self {
            rigged: Rigged {
                model,
                rig,
                ..Rigged::default()
            },
            build: bones.build.clone(),
            height: bones.height as f32,
            off: off as f32,
            bones: first,
        }
    }

    /// Where the submodels are while the person does something, as [`Instance::pose`](crate::frame::Instance::pose) takes them.
    pub fn pose(&self, motion: &Motion, time: f32) -> Vec<Mat4> {
        let places = motion.pose(&self.build, time).places(&self.build);
        let mut all = vec![Mat4::IDENTITY; self.bones];
        all.extend(places.iter().map(|place| Mat4::from(*place)));
        debug_assert_eq!(all.len(), self.bones + BONES);
        all
    }

    /// Where a bone is among the submodels.
    pub fn submodel(&self, bone: Bone) -> usize {
        self.bones + bone as usize
    }
}

#[cfg(test)]
mod tests;
