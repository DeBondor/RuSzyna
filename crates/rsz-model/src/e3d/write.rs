// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp (TModel3d::SaveToBinFile)
//! Writes a binary model.

use std::collections::HashMap;

use bytemuck::Zeroable;
use rsz_core::glam::{Mat4, Vec2, Vec4};
use rsz_text::{decode, encode_1250};
use thiserror::Error;

use super::pack::{f32_to_half, pack_snorm};
use super::{RECORD, flag, kind, light};
use crate::geometry::Vertex;
use crate::model::{Kind, Light, Model, Passes, Submodel, SubmodelId, Surface};

/// How exactly the vertices are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Precision {
    /// 48 bytes for a vertex, nothing is lost.
    #[default]
    Full,
    /// 20 bytes for a vertex. The coordinates have 11 bits: a millimetre at two metres, and nothing beyond 65 km.
    Packed,
}

/// Why a model can't be written.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum WriteError {
    /// A model without submodels can't be read by anything.
    #[error("the model has no submodels")]
    Empty,
    /// The sizes in the file have 32 bits.
    #[error("the model is too large for the format: {bytes} bytes")]
    TooLarge {
        /// How large it would be.
        bytes: usize,
    },
}

/// Writes a model as an `.e3d` file, which the original reads as well.
///
/// The format has no place for all a [`Model`] can say. What is worked out as a file is read is not in it: whether the submodel
/// is [visible](Submodel::visible) and what its [`Normals`](crate::Normals) need. A mesh without triangles becomes a group, a mesh
/// with a material but [`Passes::None`] is read back as [`Passes::ByMaterial`], and the characters which end a text (zeros) are
/// left out of the names. The submodels are read back in the order they are drawn in.
pub fn write(model: &Model, precision: Precision) -> Result<Vec<u8>, WriteError> {
    if model.is_empty() {
        return Err(WriteError::Empty);
    }
    let mut writer = Writer {
        precision,
        user_data: model
            .iter()
            .any(|(_, submodel)| submodel.geometry().is_some_and(|g| !g.user_data().is_empty())),
        names: Texts::default(),
        materials: Texts::default(),
        transforms: Vec::new(),
        indices: Vec::new(),
        vertices: Vec::new(),
        vertex_count: 0,
    };
    // the number 0 is a colour without a material
    writer.materials.number("");
    let mut records = Vec::with_capacity(model.len() * RECORD);
    for (id, submodel) in model.iter() {
        let siblings = submodel
            .parent()
            .map_or(model.roots(), |parent| model[parent].children());
        let place = siblings.binary_search(&id).unwrap_or(siblings.len());
        writer.record(submodel, siblings.get(place + 1).copied(), &mut records);
    }
    writer.file(records)
}

/// The texts of a chunk, each once.
#[derive(Default)]
struct Texts {
    numbers: HashMap<String, i32>,
    bytes: Vec<u8>,
}

impl Texts {
    fn number(&mut self, text: &str) -> i32 {
        let next = self.numbers.len() as i32;
        if let Some(&number) = self.numbers.get(text) {
            return number;
        }
        // as the original writes it, unless that can't be read back
        let mut bytes = encode_1250(text);
        if decode(&bytes) != text {
            bytes = text.as_bytes().to_vec();
        }
        bytes.retain(|&byte| byte != 0);
        self.bytes.extend(bytes);
        self.bytes.push(0);
        self.numbers.insert(text.to_owned(), next);
        next
    }
}

struct Writer {
    precision: Precision,
    /// There are four numbers for the shader with each vertex.
    user_data: bool,
    names: Texts,
    materials: Texts,
    transforms: Vec<Mat4>,
    indices: Vec<u32>,
    vertices: Vec<u8>,
    vertex_count: usize,
}

impl Writer {
    fn record(&mut self, submodel: &Submodel, next: Option<SubmodelId>, records: &mut Vec<u8>) {
        let number = |id: Option<SubmodelId>| id.map_or(-1, |id| id.index() as i32);
        let first_vertex = self.vertex_count as i32;
        let first_index = self.indices.len() as i32;
        let no_light = Light::default();
        let mut light = &no_light;
        let kind = match &submodel.kind {
            Kind::Group => kind::GROUP,
            Kind::Text => kind::TEXT,
            Kind::Mesh(geometry) => {
                let user_data = geometry
                    .user_data()
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(Vec4::ZERO));
                for (vertex, user_data) in geometry.vertices().iter().zip(user_data) {
                    self.vertex(vertex, user_data);
                }
                self.indices.extend(geometry.indices());
                if geometry.vertices().is_empty() {
                    kind::GROUP
                } else {
                    kind::TRIANGLES
                }
            }
            Kind::Light(own) => {
                light = own;
                // the original draws the point of light as a vertex
                self.vertex(&Vertex::zeroed(), Vec4::ZERO);
                kind::LIGHT
            }
            Kind::Stars(stars) => {
                for star in stars {
                    let vertex = Vertex {
                        position: star.position,
                        normal: star.colour,
                        uv: Vec2::ZERO,
                        tangent: Vec4::ZERO,
                    };
                    self.vertex(&vertex, Vec4::ZERO);
                }
                kind::STARS
            }
        };
        let (name, texture) = self.texts(submodel);
        let (near_start, near_end) = light.near_fade.unwrap_or_default();
        let light_flags = [
            (light.shades_own_model, light::SHADES_OWN_MODEL),
            (!light.casts_shadows, light::NO_SHADOWS),
            (light.soft_falloff, light::SOFT_FALLOFF),
            (light.unseen, light::UNSEEN),
        ];
        let light_flags = light_flags
            .iter()
            .filter(|(set, _)| *set)
            .fold(0, |all, (_, flag)| all | flag);

        let start = records.len();
        let mut int = |value: i32| records.extend(value.to_le_bytes());
        int(number(next));
        int(number(submodel.children().first().copied()));
        int(kind);
        int(name);
        int(submodel.animation.code());
        int(flags(submodel) as i32);
        int(self.transform(&submodel.transform));
        int(self.vertex_count as i32 - first_vertex);
        int(first_vertex);
        int(texture);
        let mut floats = |values: &[f32]| records.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        floats(&[1.0, submodel.self_illumination]);
        for colour in [submodel.ambient, submodel.diffuse, submodel.specular] {
            floats(&colour.extend(1.0).to_array());
        }
        floats(&[0.0, 0.0, 0.0, submodel.light_level]);
        floats(&[0.0, submodel.max_distance_squared, submodel.min_distance_squared]);
        floats(&[near_start, near_end]);
        records.extend(u32::from(light.near_fade.is_some()).to_le_bytes());
        records.extend(light.decay.to_le_bytes());
        for value in [light.decay_radius, light.cos_falloff, light.cos_hotspot, 0.0] {
            records.extend(value.to_le_bytes());
        }
        records.extend((self.indices.len() as i32 - first_index).to_le_bytes());
        records.extend(first_index.to_le_bytes());
        // the 1 says that the colour isn't multiplied by the power
        for value in [1.0, light.power, light.radius] {
            records.extend(value.to_le_bytes());
        }
        records.extend(light_flags.to_le_bytes());
        records.resize(start + RECORD, 0);
    }

    fn texts(&mut self, submodel: &Submodel) -> (i32, i32) {
        let name = if submodel.name.is_empty() {
            -1
        } else {
            self.names.number(&submodel.name)
        };
        let texture = match &submodel.surface {
            Surface::Colour => 0,
            Surface::Material(material) => self.materials.number(material),
            Surface::Skin(skin) => -1 - skin.index() as i32,
        };
        (name, texture)
    }

    fn transform(&mut self, transform: &Mat4) -> i32 {
        if *transform == Mat4::IDENTITY {
            return -1;
        }
        self.transforms.push(*transform);
        self.transforms.len() as i32 - 1
    }

    fn vertex(&mut self, vertex: &Vertex, user_data: Vec4) {
        self.vertex_count += 1;
        let out = &mut self.vertices;
        match self.precision {
            Precision::Full => {
                out.extend(bytemuck::bytes_of(vertex));
                if self.user_data {
                    out.extend(bytemuck::bytes_of(&user_data));
                }
            }
            Precision::Packed => {
                let halves = |out: &mut Vec<u8>, values: &[f32]| {
                    out.extend(values.iter().flat_map(|&value| f32_to_half(value).to_le_bytes()));
                };
                halves(out, &vertex.position.extend(0.0).to_array());
                out.extend(pack_snorm(vertex.normal.extend(0.0)).to_le_bytes());
                halves(out, &vertex.uv.to_array());
                out.extend(pack_snorm(vertex.tangent).to_le_bytes());
                if self.user_data {
                    halves(out, &user_data.to_array());
                }
            }
        }
    }

    fn file(self, records: Vec<u8>) -> Result<Vec<u8>, WriteError> {
        let transforms: Vec<u8> = self
            .transforms
            .iter()
            .flat_map(Mat4::to_cols_array)
            .flat_map(f32::to_le_bytes)
            .collect();
        let largest = self.indices.iter().copied().max().unwrap_or(0);
        let index_size = match largest {
            0..=0xFF => 1,
            0x100..=0xFFFF => 2,
            _ => 4,
        };
        let bytes_of = |index: &u32| index.to_le_bytes().into_iter().take(index_size);
        let indices: Vec<u8> = self.indices.iter().flat_map(bytes_of).collect();
        let layout = match self.precision {
            Precision::Full => 2,
            Precision::Packed => 1,
        };
        let layout = b'0' + if self.user_data { layout | 4 } else { layout };
        let chunks: [(&[u8; 4], &[u8]); 6] = [
            (b"SUB0", &records),
            (b"TRA0", &transforms),
            (&[b'I', b'D', b'X', b'0' + index_size as u8], &indices),
            (&[b'V', b'N', b'T', layout], &self.vertices),
            (b"TEX0", &self.materials.bytes),
            (b"NAM0", &self.names.bytes),
        ];
        let bytes = 8 + chunks.iter().map(|(_, body)| 8 + body.len()).sum::<usize>();
        let size = i32::try_from(bytes).map_err(|_| WriteError::TooLarge { bytes })?;
        let mut file = Vec::with_capacity(bytes);
        file.extend(b"E3D0");
        file.extend(size.to_le_bytes());
        for (tag, body) in chunks {
            file.extend(tag);
            // less than the size of the file
            file.extend((body.len() as u32 + 8).to_le_bytes());
            file.extend(body);
        }
        Ok(file)
    }
}

fn flags(submodel: &Submodel) -> u32 {
    let passes = match submodel.passes {
        Passes::None | Passes::ByMaterial => 0,
        Passes::Opaque => flag::OPAQUE,
        Passes::Translucent => flag::TRANSLUCENT,
        Passes::Both => flag::OPAQUE | flag::TRANSLUCENT,
        Passes::BySkin(skin) => flag::SKIN << skin.index(),
    };
    let animated = if submodel.animated { flag::ANIMATED } else { 0 };
    let transform = if submodel.transform == Mat4::IDENTITY {
        0
    } else {
        flag::TRANSFORM
    };
    passes | animated | transform
}
