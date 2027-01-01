// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_load.cpp
//! Makes a model of the tables.

use std::collections::HashMap;

use rsz_core::glam::{Mat4, Vec3, Vec4};
use rsz_text::{Diagnostics, Severity};

use super::check::Budget;
use super::components::{Attached, BindingTarget, Component, JointData, Target, Value};
use super::details::{Details, Level, VertexGroup, vertices_of};
use super::format::*;
use super::store::BlockSource;
use super::{ComponentId, Contents, Error, ReadOptions};
use crate::animation::Animation;
use crate::e3d::{self, Odd, flag, follow_name, look_of, passes_of, scale_of, triangles_of};
use crate::geometry::{Geometry, Vertex};
use crate::load::LoadOptions;
use crate::model::{Kind, Light, Model, Normals, Passes, Star, Submodel, SubmodelId, Surface};
use crate::rig::{
    Binding, Bone, Channel, Clip, ClipPart, Driven, Joint, Marker, Rig, Skeleton, Skin, Trs, TurnTrack,
    VectorKeys, VectorTrack, VertexWeights,
};

/// A model with what makes it move and what its parts are for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rigged {
    /// The submodels, as of any other format. The nodes of the file come first, in its order.
    pub model: Model,
    /// The bones, the clips and the channels.
    pub rig: Rig,
    /// What the parts of the model are for, by [`ComponentId`]. A model of an older format has none.
    pub components: Vec<Attached>,
    /// For meshes made of several parts of lamps: which light slot each vertex belongs to.
    pub light_vertices: Vec<(SubmodelId, Vec<LightVertex>)>,
}

/// Which light slot a vertex belongs to, and when it is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LightVertex {
    /// To none: it is always seen.
    Always,
    /// It is seen while the slot is lit.
    Lit(u8),
    /// It is seen while the slot is dark.
    Dark(u8),
}

impl Rigged {
    /// The component, if the id is of this model.
    pub fn component(&self, id: ComponentId) -> Option<&Component> {
        self.components
            .get(id.index())
            .map(|attached| &attached.component)
    }

    /// The components of a submodel.
    pub fn components_of(&self, id: SubmodelId) -> impl Iterator<Item = &Component> {
        let own = move |attached: &&Attached| attached.target == Target::Submodel(id);
        self.components
            .iter()
            .filter(own)
            .map(|attached| &attached.component)
    }
}

/// Reads a model. `name` stands for the file in the messages about what is odd but doesn't stop the reading; `blocks` has the
/// geometry which isn't in the file, see [`Store`](super::Store).
pub fn read(
    bytes: &[u8],
    name: &str,
    options: &LoadOptions<'_>,
    blocks: Option<&dyn BlockSource>,
    diagnostics: &Diagnostics,
) -> Result<Rigged, Error> {
    let options_of_reading = ReadOptions {
        blocks,
        ..ReadOptions::default()
    };
    let contents = Contents::read(bytes, &options_of_reading)?;
    if contents.nodes.is_empty() {
        return Err(Error::Empty);
    }
    let mut build = Build {
        contents: &contents,
        options,
        odd: Odd::default(),
        budget: Budget::new(),
        matrices: HashMap::new(),
        rigged: Rigged::default(),
    };
    build.check_sizes()?;
    build.run()?;
    build.odd.report(name, diagnostics);
    Ok(build.rigged)
}

struct Build<'c> {
    contents: &'c Contents,
    options: &'c LoadOptions<'c>,
    odd: Odd,
    budget: Budget,
    matrices: HashMap<u32, Mat4>,
    rigged: Rigged,
}

/// What a node says of itself in its components.
#[derive(Default)]
struct Legacy<'c> {
    light: Option<(&'c Light, Vec4)>,
    material: Option<u32>,
    animation: Option<Animation>,
    text: bool,
    stars: Option<&'c [Vec3]>,
}

/// The primitives of a mesh which are drawn close by.
fn is_finest(primitive: &PrimitiveRecord) -> bool {
    level_of(primitive) == 0
}

fn level_of(primitive: &PrimitiveRecord) -> u8 {
    ((primitive.flags & primitive_flag::LEVEL) >> primitive_flag::LEVEL_SHIFT) as u8
}

impl<'c> Build<'c> {
    /// Nodes can share meshes, and tracks can share keys, so a small file could make a huge model.
    fn check_sizes(&self) -> Result<(), Error> {
        let contents = self.contents;
        let mut submodels = contents.nodes.len() as u64;
        let (mut vertices, mut indices) = (0, 0);
        for node in &contents.nodes {
            for (at, primitive) in self.all_primitives(node).enumerate() {
                vertices += u64::from(primitive.vertex_count);
                let corners = match primitive.flags & primitive_flag::TOPOLOGY {
                    topology::TRIANGLE_STRIP | topology::TRIANGLE_FAN => 3,
                    _ => 1,
                };
                indices += u64::from(primitive.index_count) * corners;
                submodels += u64::from(at > 0);
                if submodels > Model::MAX_SUBMODELS as u64 {
                    break;
                }
            }
        }
        let tracks = contents.clips.iter().flat_map(|clip| self.tracks(clip));
        let keys: u64 = tracks.map(|track| u64::from(track.key_count)).sum();
        let bones: u64 = contents
            .skins
            .iter()
            .map(|skin| u64::from(skin.joint_count))
            .sum();
        // what is shared a few times is what the format is for, and what is small does no harm
        let limit = |there: usize, small: u64| there as u64 * 4 + small;
        let available = contents.indices16.len() + contents.indices32.len();
        let limits = [
            ("submodels", submodels, Model::MAX_SUBMODELS as u64),
            ("vertices", vertices, limit(contents.positions.len(), 1 << 21)),
            ("indices", indices, limit(available * 3, 1 << 23)),
            ("keys", keys, limit(contents.key_times.len(), 1 << 20)),
            ("bones", bones, limit(contents.joints.len(), 1 << 20)),
        ];
        match limits.into_iter().find(|(_, total, limit)| total > limit) {
            Some((what, total, _)) => Err(Error::TooMuch { what, total }),
            None => Ok(()),
        }
    }

    fn primitives(&self, node: &NodeRecord) -> impl Iterator<Item = &'c PrimitiveRecord> + use<'c> {
        self.all_primitives(node).filter(|primitive| is_finest(primitive))
    }

    fn all_primitives(&self, node: &NodeRecord) -> impl Iterator<Item = &'c PrimitiveRecord> + use<'c> {
        let mesh = usize::try_from(node.mesh)
            .ok()
            .map(|mesh| self.contents.meshes[mesh]);
        let range = mesh.map_or(0..0, |mesh| {
            let first = mesh.primitive_first as usize;
            first..first + mesh.primitive_count as usize
        });
        self.contents.primitives[range].iter()
    }

    fn tracks(&self, clip: &ClipRecord) -> &'c [TrackRecord] {
        let first = clip.track_first as usize;
        &self.contents.tracks[first..first + clip.track_count as usize]
    }

    fn text(&self, id: u32) -> Result<String, Error> {
        let text = self.contents.string(id).unwrap_or_default();
        if self.budget.text(text.len()) {
            return Ok(text.to_owned());
        }
        let total = text.len() as u64;
        Err(Error::TooMuch {
            what: "bytes of names",
            total,
        })
    }

    fn run(&mut self) -> Result<(), Error> {
        let contents = self.contents;
        let matrices = contents.matrices.iter().rev();
        self.matrices = matrices
            .map(|record| (record.node, Mat4::from_cols_array(&record.matrix)))
            .collect();
        let budget = Budget::new();
        for record in &contents.components {
            let component = Component::read(contents, record, &budget);
            let component = component.map_err(|_| Error::Content("a component is broken".into()))?;
            let target = match record.target_kind {
                target::NODE => Target::Submodel(SubmodelId(record.target)),
                target::MESH => Target::Mesh(record.target),
                target::VERTEX_GROUP => Target::VertexGroup(record.target),
                _ => Target::Model,
            };
            self.rigged.components.push(Attached { target, component });
        }
        let components = std::mem::take(&mut self.rigged.components);
        for (at, node) in contents.nodes.iter().enumerate() {
            let submodel = self.submodel(at, node, &components)?;
            let parent = u32::try_from(node.parent).ok().map(SubmodelId);
            let id = self.rigged.model.add(parent, submodel);
            if let Some(primitive) = self.primitives(node).next() {
                self.bend(id, primitive);
            }
        }
        for (at, node) in contents.nodes.iter().enumerate() {
            for primitive in self.primitives(node).skip(1) {
                self.further(SubmodelId(at as u32), node, primitive)?;
            }
        }
        self.rig(&components)?;
        self.rigged.rig.details = self.details()?;
        self.rigged.components = components;
        // a spring moves what it is of, though nothing else says so
        let of_springs: Vec<SubmodelId> = self.rigged.springs().map(|(id, _)| id).collect();
        for id in of_springs {
            self.rigged.model[id].animated = true;
        }
        Ok(())
    }

    fn submodel(&mut self, at: usize, node: &NodeRecord, components: &[Attached]) -> Result<Submodel, Error> {
        let first = node.component_first as usize;
        let own = &components[first..first + node.component_count as usize];
        let legacy = Legacy::of(own);
        let name = self.text(node.name)?;
        let primitive = self.primitives(node).next();
        let kind = match (primitive, legacy.light) {
            (Some(primitive), light) => {
                if light.is_some() {
                    let what = "has a light and a mesh; the mesh is taken";
                    self.odd.note(Severity::Warning, what, &name);
                }
                self.kind(primitive, legacy.stars, &name)
            }
            (None, Some((light, _))) => Kind::Light(light.clone()),
            (None, None) if legacy.text => Kind::Text,
            (None, None) => Kind::Group,
        };
        let mut submodel = Submodel::new(name, kind);
        let material = match primitive {
            Some(primitive) if primitive.material != NONE => Some(primitive.material),
            _ => legacy.material,
        };
        self.cover(&mut submodel, material, node.legacy_flags, primitive)?;
        if let (Kind::Light(_), Some((_, colour))) = (&submodel.kind, legacy.light) {
            submodel.diffuse = colour.truncate();
            if legacy.material.is_none() {
                // one which wasn't converted shines whenever it is shown
                submodel.self_illumination = 2.0;
            }
        }
        submodel.animation = legacy.animation.unwrap_or(Animation::None);
        let made_anew = node.legacy_flags == 0;
        submodel.animated = node.legacy_flags & flag::ANIMATED != 0
            || (made_anew && node.flags & node_flag::ANIMATED != 0)
            || (self.options.moves)(&submodel.name);
        (submodel.transform, submodel.normals) = self.transform(at, node, &submodel.name);
        submodel.min_distance_squared = node.range_min_squared;
        if node.range_max_squared > 0.0 {
            submodel.max_distance_squared = node.range_max_squared;
        }
        follow_name(&mut submodel, self.options.role);
        if made_anew && node.flags & node_flag::HIDDEN != 0 {
            submodel.visible = false;
        }
        Ok(submodel)
    }

    /// A primitive after the first one of a node.
    fn further(
        &mut self,
        parent: SubmodelId,
        node: &NodeRecord,
        primitive: &PrimitiveRecord,
    ) -> Result<(), Error> {
        let submodel = self.shape_of(parent, node, primitive)?;
        let id = self.rigged.model.add(Some(parent), submodel);
        self.bend(id, primitive);
        Ok(())
    }

    /// A primitive as a submodel on its own.
    fn shape_of(
        &mut self,
        parent: SubmodelId,
        node: &NodeRecord,
        primitive: &PrimitiveRecord,
    ) -> Result<Submodel, Error> {
        let kind = self.kind(primitive, None, &self.rigged.model[parent].name.clone());
        let mut submodel = Submodel::new("", kind);
        let material = Some(primitive.material).filter(|material| *material != NONE);
        self.cover(&mut submodel, material, 0, Some(primitive))?;
        submodel.min_distance_squared = node.range_min_squared;
        if node.range_max_squared > 0.0 {
            submodel.max_distance_squared = node.range_max_squared;
        }
        submodel.specular = submodel.specular.clamp(Vec3::ZERO, Vec3::ONE);
        submodel.normals = self.rigged.model[parent].normals;
        Ok(submodel)
    }

    /// The sizes, the coarser shapes and the vertices with a name.
    fn details(&mut self) -> Result<Details, Error> {
        let contents = self.contents;
        let mut details = Details::of(contents, &self.rigged.model.rest_transforms());
        for (at, node) in contents.nodes.iter().enumerate() {
            for primitive in self
                .all_primitives(node)
                .filter(|primitive| !is_finest(primitive))
            {
                let of = SubmodelId(at as u32);
                details.levels.push(Level {
                    of,
                    level: level_of(primitive),
                    submodel: self.shape_of(of, node, primitive)?,
                });
            }
        }
        for (at, group) in contents.vertex_groups.iter().enumerate() {
            let (vertices, weights) = vertices_of(contents, at);
            // groups may share their vertices, as nodes may
            if !self.budget.elements(vertices.len() as u64) {
                let total = vertices.len() as u64;
                let what = "named vertices";
                return Err(Error::TooMuch { what, total });
            }
            details.groups.push(VertexGroup {
                name: self.text(group.name)?,
                mesh: group.mesh,
                vertices,
                weights,
            });
        }
        Ok(details)
    }

    fn cover(
        &self,
        submodel: &mut Submodel,
        material: Option<u32>,
        legacy_flags: u32,
        primitive: Option<&PrimitiveRecord>,
    ) -> Result<(), Error> {
        let material = material.and_then(|material| self.contents.materials.get(material as usize));
        let mut named = false;
        let surface = match material {
            Some(material) => match crate::model::Skin::numbered(material.replaceable.unsigned_abs()) {
                Some(skin) => Surface::Skin(skin),
                None => {
                    let name = self.text(material.name)?.replace('\\', "/");
                    named = !name.is_empty();
                    match name.as_str() {
                        "" | "colored" | "none" => Surface::Colour,
                        _ => Surface::Material(name),
                    }
                }
            },
            None => Surface::Colour,
        };
        if let Some(material) = material {
            let colour = |colour: [f32; 4]| Vec4::from(colour).truncate();
            submodel.ambient = colour(material.ambient);
            submodel.diffuse = colour(material.diffuse);
            submodel.specular = colour(material.specular);
            submodel.self_illumination = material.self_illumination;
            submodel.light_level = material.emission[3];
        }
        let flags = primitive.map_or(0, |primitive| primitive.flags);
        let of_primitive = match (
            flags & primitive_flag::OPAQUE != 0,
            flags & primitive_flag::TRANSLUCENT != 0,
        ) {
            (true, true) => Some(Passes::Both),
            (true, false) => Some(Passes::Opaque),
            (false, true) => Some(Passes::Translucent),
            (false, false) => None,
        };
        let passes = passes_of(legacy_flags).or(of_primitive);
        let passes = passes.unwrap_or(match &surface {
            Surface::Material(_) => Passes::ByMaterial,
            Surface::Colour if named || legacy_flags == 0 => Passes::Opaque,
            Surface::Colour => Passes::None,
            Surface::Skin(skin) if legacy_flags == 0 => Passes::BySkin(*skin),
            Surface::Skin(_) => Passes::None,
        });
        (submodel.surface, submodel.passes) = look_of(&submodel.kind, surface, passes);
        Ok(())
    }

    fn local(&self, at: usize, node: &NodeRecord) -> Mat4 {
        let matrix = self.matrices.get(&(at as u32));
        let matrix = matrix.filter(|_| node.flags & node_flag::MATRIX != 0);
        matrix.copied().unwrap_or_else(|| node.parts().matrix())
    }

    fn transform(&mut self, at: usize, node: &NodeRecord, name: &str) -> (Mat4, Normals) {
        let still = (Mat4::IDENTITY, Normals::Unit);
        if node.flags & node_flag::NO_TRANSFORM != 0 {
            return still;
        }
        let matrix = self.local(at, node);
        if matrix == Mat4::IDENTITY {
            return still;
        }
        // a converted node has a transform only if its flags say so
        if node.legacy_flags != 0 && node.legacy_flags & (flag::ANIMATED | flag::TRANSFORM) == 0 {
            let what = "has a transform which isn't used, for its flags don't say so";
            self.odd.note(Severity::Warning, what, name);
            return still;
        }
        match e3d::affine(matrix) {
            Some(matrix) => (matrix, scale_of(&matrix)),
            None => {
                let what = "has a transform which makes no sense";
                self.odd.note(Severity::Warning, what, name);
                still
            }
        }
    }

    fn kind(&mut self, primitive: &PrimitiveRecord, stars: Option<&[Vec3]>, name: &str) -> Kind {
        if let Some(colours) = stars {
            let positions = &self.contents.positions[primitive.base_vertex as usize..];
            let positions = positions.iter().take(primitive.vertex_count as usize);
            let stars = positions.map(|position| Vec3::from(*position)).zip(colours);
            let stars = stars.filter(|(position, _)| position.is_finite());
            let star = |(position, colour): (Vec3, &Vec3)| Star {
                position,
                colour: *colour,
            };
            return Kind::Stars(stars.map(star).collect());
        }
        let shape = primitive.flags & primitive_flag::TOPOLOGY;
        if primitive.vertex_count == 0 {
            return Kind::Group;
        }
        if shape < topology::TRIANGLES {
            let what = "is made of points or lines, which aren't drawn";
            self.odd.note(Severity::Warning, what, name);
            return Kind::Group;
        }
        let range = primitive.base_vertex as usize..(primitive.base_vertex + primitive.vertex_count) as usize;
        let vertices = self.vertices(range.clone(), name);
        let first = primitive.first_index;
        let indices = first as usize..first as usize + primitive.index_count as usize;
        let mut indices: Vec<u32> = match primitive.index_size() {
            0 => (first..first + primitive.index_count).collect(),
            2 => self.contents.indices16[indices]
                .iter()
                .map(|index| u32::from(*index))
                .collect(),
            _ => self.contents.indices32[indices].to_vec(),
        };
        if shape != topology::TRIANGLES {
            indices = triangles_of(shape as i32, &indices);
        }
        if !indices.len().is_multiple_of(3) {
            self.odd
                .note(Severity::Warning, "its last triangle isn't whole", name);
            indices.truncate(indices.len() / 3 * 3);
        }
        let user_data = self.contents.user_data.get(range).unwrap_or_default();
        Kind::Mesh(Geometry {
            vertices,
            indices,
            user_data: user_data.iter().map(|data| Vec4::from(*data)).collect(),
            levels: Vec::new(),
        })
    }

    fn vertices(&mut self, range: std::ops::Range<usize>, name: &str) -> Vec<Vertex> {
        let positions = self.contents.positions[range.clone()].iter();
        let vertices = positions.zip(&self.contents.attributes[range]);
        let mut mended = false;
        let vertices = vertices.map(|(position, attributes)| {
            let (normal, tangent) = attributes.unpack();
            let mut vertex = Vertex {
                position: (*position).into(),
                normal,
                uv: attributes.uv.into(),
                tangent,
            };
            mended |= vertex.mend_place();
            vertex
        });
        let vertices = vertices.collect();
        if mended {
            let what = "has vertices whose numbers aren't any, or beyond all sense";
            self.odd.note(Severity::Warning, what, name);
        }
        vertices
    }

    /// The bones and the light slots of the vertices of a primitive.
    fn bend(&mut self, id: SubmodelId, primitive: &PrimitiveRecord) {
        if self.rigged.model[id].geometry().is_none() {
            return;
        }
        let contents = self.contents;
        let range = primitive.base_vertex as usize..(primitive.base_vertex + primitive.vertex_count) as usize;
        if let Ok(skeleton) = usize::try_from(primitive.skin) {
            let weights = if primitive.flags & primitive_flag::RIGID_JOINTS != 0 {
                let bindings = contents.bindings[range.clone()].iter();
                bindings
                    .map(|binding| VertexWeights::whole(binding.joint.into()))
                    .collect()
            } else if contents.weights.is_empty() {
                let weights = contents.wide_weights[range.clone()].iter();
                weights
                    .map(|w| VertexWeights::new(w.joints.map(u32::from), w.weights.map(f32::from)))
                    .collect()
            } else {
                let weights = contents.weights[range.clone()].iter();
                weights
                    .map(|w| VertexWeights::new(w.joints.map(u32::from), w.weights.map(f32::from)))
                    .collect()
            };
            self.rigged.rig.skins.push((id, Skin { skeleton, weights }));
        }
        if primitive.flags & primitive_flag::LIGHT_SLOTS != 0 {
            let vertices = contents.bindings[range].iter().map(|binding| match binding.role {
                1 => LightVertex::Lit(binding.slot),
                2 => LightVertex::Dark(binding.slot),
                _ => LightVertex::Always,
            });
            self.rigged.light_vertices.push((id, vertices.collect()));
        }
    }

    fn rig(&mut self, components: &[Attached]) -> Result<(), Error> {
        let contents = self.contents;
        let skins = std::mem::take(&mut self.rigged.rig.skins);
        let mut rig = Rig::new(&self.rigged.model);
        rig.skins = skins;
        for (at, node) in contents.nodes.iter().enumerate() {
            if node.flags & (node_flag::MATRIX | node_flag::NO_TRANSFORM) == 0 {
                rig.set_rest(SubmodelId(at as u32), node.parts());
            }
        }
        for skin in &contents.skins {
            let first = skin.joint_first as usize;
            let joints = contents.joints[first..first + skin.joint_count as usize].iter();
            let bones = joints.map(|joint| Bone {
                submodel: SubmodelId(joint.node),
                inverse_bind: Some(joint.inverse_bind())
                    .filter(Mat4::is_finite)
                    .unwrap_or_default(),
            });
            rig.skeletons.push(Skeleton {
                bones: bones.collect(),
                root: u32::try_from(skin.root).ok().map(SubmodelId),
            });
        }
        for record in &contents.clips {
            let clip = self.clip(record, &rig)?;
            rig.clips.push(clip);
        }
        for attached in components {
            match (&attached.component, attached.target) {
                (Component::Channel(data), _) => {
                    let bindings = data.bindings.iter().filter_map(|binding| {
                        Some(Binding {
                            driven: self.driven(binding.target, components)?,
                            scale: binding.scale,
                            offset: binding.offset,
                        })
                    });
                    rig.channels.push(Channel {
                        name: data.name.clone(),
                        range: (data.min, data.max),
                        initial: data.initial,
                        bindings: bindings.collect(),
                    });
                }
                (Component::Properties(properties), Target::Model) => {
                    for property in properties {
                        add_marker(&mut rig, &property.key, &property.value);
                    }
                }
                _ => {}
            }
        }
        rig.release(&mut self.rigged.model);
        self.rigged.rig = rig;
        Ok(())
    }

    fn driven(&self, target: BindingTarget, components: &[Attached]) -> Option<Driven> {
        match target {
            BindingTarget::None => None,
            BindingTarget::Clip(clip) => Some(Driven::Clip(clip)),
            BindingTarget::Variants(id) => Some(Driven::Variants(id)),
            BindingTarget::LightSlot(id) => Some(Driven::LightSlot(id)),
            BindingTarget::Joint(id) => {
                let Attached { target, component } = components.get(id.index())?;
                let (Target::Submodel(submodel), Component::Joint(joint)) = (*target, component) else {
                    return None;
                };
                Some(Driven::Joint(self.joint(submodel, joint)))
            }
        }
    }

    fn joint(&self, submodel: SubmodelId, data: &JointData) -> Joint {
        Joint {
            submodel,
            kind: data.kind,
            axis: data.axis,
            limits: data.limits,
            pitch: data.pitch,
            rest: data.rest,
            transform: self.rigged.model[submodel].transform,
        }
    }

    fn clip(&self, record: &ClipRecord, rig: &Rig) -> Result<Clip, Error> {
        let mut clip = Clip {
            name: self.text(record.name)?,
            duration: record.duration,
            looped: record.flags & clip_flag::LOOP != 0,
            autoplay: record.flags & clip_flag::AUTOPLAY != 0,
            ..Clip::default()
        };
        let mut places: HashMap<u32, usize> = HashMap::new();
        for track in self.tracks(record) {
            let place = *places.entry(track.node).or_insert_with(|| {
                let id = SubmodelId(track.node);
                clip.parts.push(ClipPart::new(
                    id,
                    rig.rest().get(id.index()).copied().unwrap_or(Trs::IDENTITY),
                ));
                clip.parts.len() - 1
            });
            self.track(track, &mut clip.parts[place]);
        }
        Ok(clip)
    }

    /// The tracks were checked, so there is nothing for the constructors to refuse.
    fn track(&self, record: &TrackRecord, part: &mut ClipPart) {
        let contents = self.contents;
        let count = record.key_count as usize;
        let first = record.time_first as usize;
        let times = contents.key_times[first..first + count].to_vec();
        let first = record.value_first as usize;
        if record.path == 1 {
            let keys = contents.key_rotations[first..first + count]
                .iter()
                .map(RotationRecord::unpack);
            part.rotation = TurnTrack::new(times, keys.collect(), record.interpolation == 0);
            return;
        }
        let vectors = |count: usize| {
            contents.key_vectors[first..first + count]
                .iter()
                .map(|key| Vec3::from(*key))
        };
        let keys = match record.interpolation {
            0 => VectorKeys::Step(vectors(count).collect()),
            1 => VectorKeys::Linear(vectors(count).collect()),
            _ => {
                let vectors: Vec<Vec3> = vectors(count * 3).collect();
                VectorKeys::Cubic(vectors.as_chunks().0.to_vec())
            }
        };
        let track = VectorTrack::new(times, keys);
        if record.path == 0 {
            part.translation = track;
        } else {
            part.scale = track;
        }
    }
}

impl<'c> Legacy<'c> {
    fn of(components: &'c [Attached]) -> Self {
        let mut legacy = Self::default();
        for attached in components {
            match &attached.component {
                Component::Light { light, colour } => legacy.light = Some((light, *colour)),
                Component::Material(material) => legacy.material = Some(*material),
                Component::Animation(animation) => legacy.animation = Some(*animation),
                Component::Text => legacy.text = true,
                Component::Stars(colours) => legacy.stars = Some(colours),
                _ => {}
            }
        }
        legacy
    }
}

/// `clip.<clip>.<marker>` is a moment of a clip, see the documentation of the module.
fn add_marker(rig: &mut Rig, key: &str, value: &Value) {
    let named = key.strip_prefix("clip.").and_then(|key| key.rsplit_once('.'));
    let (Some((clip, marker)), Value::Real(time)) = (named, value) else {
        return;
    };
    if let Some(clip) = rig.clip(clip).filter(|_| time.is_finite() && *time >= 0.0) {
        rig.clips[clip].markers.push(Marker {
            name: marker.to_owned(),
            time: *time,
        });
    }
}
