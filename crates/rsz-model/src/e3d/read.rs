// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp
//! Reads a binary model.

use std::ops::Range;

use rsz_core::glam::{DMat4, Mat4, Vec2, Vec3, Vec4};
use rsz_text::{Diagnostics, Location, Severity, decode};

use super::pack::{half_to_f32, unpack_snorm};
use super::{Error, RECORD, flag, kind, light};
use crate::animation::Animation;
use crate::geometry::{Geometry, Vertex};
use crate::load::{LoadOptions, Role};
use crate::model::{Kind, Light, Model, Normals, Passes, Skin, Star, Submodel, SubmodelId, Surface};

/// Together the submodels may have this many times the vertices and the indices of the file. In the game's own files they
/// have each once.
const MAX_REPEATS: usize = 4;
/// Together the names of the submodels and of their materials may have so many bytes, as those of an `.ng3d`. Any number of
/// submodels may refer to the same one, and each has it for itself.
const MAX_TEXT: usize = 1 << 26;

/// Reads a binary model. `name` stands for the file in the messages about what is odd but doesn't stop the reading.
pub fn read(
    bytes: &[u8],
    name: &str,
    options: &LoadOptions<'_>,
    diagnostics: &Diagnostics,
) -> Result<Model, Error> {
    let chunks = Chunks::find(bytes)?;
    let mut file = File {
        chunks,
        name,
        diagnostics,
        options,
        odd: Odd::default(),
        vertices: 0,
        indices: 0,
        text_left: MAX_TEXT,
    };
    let model = file.model()?;
    file.odd.report(name, diagnostics);
    Ok(model)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk);
    bytes.map_or(0, |bytes| u32::from_le_bytes(*bytes))
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    let bytes = bytes.get(at..).and_then(<[u8]>::first_chunk);
    bytes.map_or(0, |bytes| u16::from_le_bytes(*bytes))
}

fn f32_at(bytes: &[u8], at: usize) -> f32 {
    f32::from_bits(u32_at(bytes, at))
}

fn vec4_at(bytes: &[u8], at: usize) -> Vec4 {
    Vec4::from_array([0, 4, 8, 12].map(|part| f32_at(bytes, at + part)))
}

/// The chunks of a file, checked to lie in it.
#[derive(Default)]
struct Chunks<'b> {
    /// The records and the size of one.
    submodels: Option<(&'b [u8], usize)>,
    transforms: Option<(&'b [u8], Matrices)>,
    /// The indices and the size of one.
    indices: Option<(&'b [u8], usize)>,
    vertices: Option<(&'b [u8], Layout)>,
    materials: Option<&'b [u8]>,
    names: Option<&'b [u8]>,
}

#[derive(Clone, Copy)]
enum Matrices {
    Single,
    Double,
}

/// How a vertex is laid out.
#[derive(Clone, Copy)]
struct Layout {
    packed: bool,
    tangent: bool,
    user_data: bool,
}

impl Layout {
    fn size(self) -> usize {
        let (vertex, tangent, user_data) = if self.packed { (16, 4, 8) } else { (32, 16, 16) };
        vertex + if self.tangent { tangent } else { 0 } + if self.user_data { user_data } else { 0 }
    }
}

impl<'b> Chunks<'b> {
    fn find(bytes: &'b [u8]) -> Result<Self, Error> {
        if !bytes.starts_with(b"E3D0") {
            let found = String::from_utf8_lossy(&bytes[..bytes.len().min(4)]).into_owned();
            return Err(Error::NotE3d { found });
        }
        let cut = |what: String, at: usize| Error::CutShort {
            what,
            at,
            length: bytes.len(),
        };
        let end = u32_at(bytes, 4) as usize;
        if bytes.len() < 8 || end > bytes.len() {
            return Err(cut("the model".into(), 0));
        }
        let mut chunks = Self::default();
        let mut at = 8;
        while at < end {
            let header = bytes.get(at..at + 8).ok_or_else(|| cut("a chunk".into(), at))?;
            let tag = [header[0], header[1], header[2], header[3]];
            let size = u32_at(header, 4);
            let chunk = String::from_utf8_lossy(&tag).into_owned();
            if size < 8 {
                return Err(Error::ChunkTooSmall { chunk, at, size });
            }
            let next = at.saturating_add(size as usize);
            let body = bytes
                .get(at + 8..next)
                .ok_or_else(|| cut(format!("the chunk {chunk}"), at))?;
            chunks.add(tag, body, chunk)?;
            at = next;
        }
        Ok(chunks)
    }

    fn add(&mut self, tag: [u8; 4], body: &'b [u8], chunk: String) -> Result<(), Error> {
        fn set<T>(place: &mut Option<T>, value: T, chunk: String) -> Result<(), Error> {
            match place.replace(value) {
                None => Ok(()),
                Some(_) => Err(Error::Duplicate { chunk }),
            }
        }
        let version = tag[3].wrapping_sub(b'0');
        match (&tag[..3], version) {
            (b"SUB", 0..=9) => set(
                &mut self.submodels,
                (body, RECORD + 64 * usize::from(version)),
                chunk,
            ),
            (b"TRA", 0) => set(&mut self.transforms, (body, Matrices::Single), chunk),
            (b"TRA", 1) => set(&mut self.transforms, (body, Matrices::Double), chunk),
            (b"IDX", 1 | 2 | 4) => set(&mut self.indices, (body, usize::from(version)), chunk),
            (b"VNT", 0 | 1 | 2 | 4 | 5 | 6) => {
                let layout = Layout {
                    packed: version & 3 == 1,
                    tangent: version & 3 != 0,
                    user_data: version & 4 != 0,
                };
                set(&mut self.vertices, (body, layout), chunk)
            }
            (b"TEX", 0) => set(&mut self.materials, body, chunk),
            (b"NAM", 0) => set(&mut self.names, body, chunk),
            (b"SUB" | b"TRA" | b"IDX" | b"VNT" | b"TEX" | b"NAM", _) => Err(Error::UnknownVersion { chunk }),
            _ => Ok(()),
        }
    }
}

/// The texts of a chunk, each ended by a zero but perhaps the last.
fn texts(chunk: Option<&[u8]>) -> Vec<&[u8]> {
    let chunk = chunk.unwrap_or_default();
    let mut texts: Vec<&[u8]> = chunk.split(|&byte| byte == 0).collect();
    if texts.last().is_some_and(|last| last.is_empty()) {
        texts.pop();
    }
    texts
}

/// A record of a submodel, as it is in the file.
#[derive(Clone, Copy)]
struct Record<'b>(&'b [u8]);

impl Record<'_> {
    fn int(self, field: usize) -> i32 {
        u32_at(self.0, field * 4) as i32
    }
    fn float(self, field: usize) -> f32 {
        f32_at(self.0, field * 4)
    }
    fn colour(self, field: usize) -> Vec4 {
        vec4_at(self.0, field * 4)
    }
    /// The submodel drawn after this one and what hangs on this one. The first in the table can be neither.
    fn next(self) -> i32 {
        self.int(0)
    }
    fn child(self) -> i32 {
        self.int(1)
    }
    fn kind(self) -> i32 {
        self.int(2)
    }
    fn name(self) -> i32 {
        self.int(3)
    }
    fn animation(self) -> i32 {
        self.int(4)
    }
    fn flags(self) -> u32 {
        self.int(5) as u32
    }
    fn matrix(self) -> i32 {
        self.int(6)
    }
    /// Count and offset.
    fn vertices(self) -> (i32, i32) {
        (self.int(7), self.int(8))
    }
    fn texture(self) -> i32 {
        self.int(9)
    }
    // field 10 is the visibility, not used
    fn self_illumination(self) -> f32 {
        self.float(11)
    }
    fn ambient(self) -> Vec4 {
        self.colour(12)
    }
    fn diffuse(self) -> Vec4 {
        self.colour(16)
    }
    fn specular(self) -> Vec4 {
        self.colour(20)
    }
    fn emission(self) -> Vec4 {
        self.colour(24)
    }
    // field 28 is the width of a wire, not used
    fn max_distance_squared(self) -> f32 {
        self.float(29)
    }
    fn min_distance_squared(self) -> f32 {
        self.float(30)
    }
    // fields 31 to 37 are the light, 38 is the view angle, not used
    /// Count and offset. Old files have other things here, but no chunk of indices.
    fn indices(self) -> (i32, i32) {
        (self.int(39), self.int(40))
    }
    /// The power of a light, and what its colour is to be divided by.
    fn power(self) -> (f32, f32) {
        let (old, own) = (self.float(41), self.float(42));
        if own > 0.0 {
            (own, 1.0)
        } else if old > 0.0 {
            // a file without the power of its own has it in the colour
            (old, old)
        } else {
            (1.0, 1.0)
        }
    }

    fn light(self) -> Light {
        let flags = self.int(44) as u32;
        let (cos_falloff, cos_hotspot) = light_cones(self.float(36), self.float(37));
        Light {
            power: self.power().0,
            radius: self.float(43).max(0.0),
            near_fade: (self.int(33) != 0).then(|| (self.float(31), self.float(32))),
            decay: self.int(34),
            decay_radius: self.float(35),
            cos_falloff,
            cos_hotspot,
            casts_shadows: flags & light::NO_SHADOWS == 0,
            shades_own_model: flags & light::SHADES_OWN_MODEL != 0,
            soft_falloff: flags & light::SOFT_FALLOFF != 0,
            unseen: flags & light::UNSEEN != 0,
        }
    }
}

/// The cosines of half of the cones of a light, which may be given as whole angles in degrees. A cone of the whole ball is that
/// of a light which shines and is seen all around.
pub(crate) fn light_cones(falloff: f32, hotspot: f32) -> (f32, f32) {
    let cosine = |cone: f32| {
        if cone > 1.0 {
            (0.5 * cone).to_radians().cos()
        } else {
            cone
        }
    };
    let (falloff, hotspot) = (cosine(falloff), cosine(hotspot));
    if falloff <= -0.9999 {
        (-1.0, -1.0)
    } else {
        (falloff, hotspot)
    }
}

/// Counts what is odd, so that one line can tell about all submodels it was seen in.
#[derive(Default)]
pub(crate) struct Odd {
    list: Vec<(Severity, &'static str, String, usize)>,
}

impl Odd {
    pub(crate) fn note(&mut self, severity: Severity, what: &'static str, submodel: &str) {
        match self.list.iter_mut().find(|(_, known, ..)| *known == what) {
            Some((.., count)) => *count += 1,
            None => self.list.push((severity, what, submodel.to_owned(), 1)),
        }
    }

    pub(crate) fn report(&self, file: &str, diagnostics: &Diagnostics) {
        for (severity, what, first, count) in &self.list {
            let others = match count - 1 {
                0 => String::new(),
                others => format!(" (and {others} more)"),
            };
            let message = format!("submodel \"{first}\"{others}: {what}");
            diagnostics.report(*severity, Location::new(file, 0), message);
        }
    }
}

struct File<'f> {
    chunks: Chunks<'f>,
    name: &'f str,
    diagnostics: &'f Diagnostics,
    options: &'f LoadOptions<'f>,
    odd: Odd,
    /// How many vertices and indices the submodels had so far.
    vertices: usize,
    indices: usize,
    /// How many bytes of texts they may still have.
    text_left: usize,
}

impl File<'_> {
    /// A name of the file for one more submodel.
    fn text(&mut self, text: &[u8]) -> Result<String, Error> {
        let text = decode(text);
        let left = self.text_left.checked_sub(text.len());
        self.text_left = left.ok_or(Error::LongNames { most: MAX_TEXT })?;
        Ok(text.into_owned())
    }

    fn model(&mut self) -> Result<Model, Error> {
        let (records, size) = self.chunks.submodels.ok_or(Error::NoSubmodels)?;
        let records: Vec<Record<'_>> = records.chunks_exact(size).map(Record).collect();
        if records.is_empty() {
            return Err(Error::NoSubmodels);
        }
        if records.len() > Model::MAX_SUBMODELS {
            return Err(Error::TooManySubmodels { count: records.len() });
        }
        let names = texts(self.chunks.names);
        let materials = texts(self.chunks.materials);
        let mut model = Model::default();
        let mut used = vec![false; records.len()];
        // which submodel is next, and what it hangs on
        let mut waiting: Vec<(usize, Option<SubmodelId>)> = vec![(0, None)];
        while let Some((number, parent)) = waiting.pop() {
            let record = records[number];
            if std::mem::replace(&mut used[number], true) {
                return Err(Error::NotATree { submodel: number });
            }
            let name = usize::try_from(record.name())
                .ok()
                .and_then(|name| names.get(name));
            let name = name.map(|name| self.text(name)).transpose()?.unwrap_or_default();
            let submodel = self.submodel(number, record, name, &materials)?;
            let id = model.add(parent, submodel);
            let mut follow =
                |odd: &mut Odd, other: i32, parent: Option<SubmodelId>| match usize::try_from(other) {
                    Ok(0) | Err(_) => {}
                    Ok(other) if other < records.len() => waiting.push((other, parent)),
                    Ok(_) => {
                        let what = "refers to a submodel which isn't there";
                        odd.note(Severity::Warning, what, &model[id].name);
                    }
                };
            // what hangs on it is drawn before the next one
            follow(&mut self.odd, record.next(), parent);
            follow(&mut self.odd, record.child(), Some(id));
        }
        let unused = used.iter().filter(|used| !**used).count();
        if unused > 0 {
            let message = format!(
                "{unused} of {} submodels hang on nothing and are left out",
                used.len()
            );
            self.diagnostics
                .report(Severity::Warning, Location::new(self.name, 0), message);
        }
        Ok(model)
    }

    fn submodel(
        &mut self,
        number: usize,
        record: Record<'_>,
        name: String,
        materials: &[&[u8]],
    ) -> Result<Submodel, Error> {
        let kind = self.kind(number, record, &name)?;
        let (surface, passes) = self.surface(record, &kind, &name, materials)?;
        let animated = record.flags() & flag::ANIMATED != 0;
        let (transform, normals) = self.transform(record, &name);
        let mut normals = normals;
        if let Kind::Mesh(geometry) = &kind
            && normals == Normals::Unit
            && self
                .chunks
                .vertices
                .is_some_and(|(_, layout)| !layout.packed && !layout.tangent)
            && geometry
                .vertices
                .iter()
                .any(|v| (v.normal.length_squared() - 1.0).abs() > 0.01)
        {
            self.odd
                .note(Severity::Info, "normals aren't of unit length", &name);
            normals = Normals::Normalize;
        }
        let mut submodel = Submodel::new(name, kind);
        submodel.animation = Animation::from_code(record.animation());
        submodel.animated = animated || (self.options.moves)(&submodel.name);
        submodel.transform = transform;
        submodel.normals = normals;
        submodel.surface = surface;
        submodel.passes = passes;
        submodel.ambient = record.ambient().truncate();
        submodel.diffuse = record.diffuse().truncate();
        submodel.specular = record.specular().truncate();
        if matches!(submodel.kind, Kind::Light(_)) {
            submodel.diffuse /= record.power().1;
        }
        submodel.self_illumination = record.self_illumination();
        submodel.light_level = record.emission().w;
        submodel.min_distance_squared = record.min_distance_squared();
        submodel.max_distance_squared = record.max_distance_squared();
        follow_name(&mut submodel, self.options.role);
        Ok(submodel)
    }

    fn transform(&mut self, record: Record<'_>, name: &str) -> (Mat4, Normals) {
        let flagged = record.flags() & (flag::ANIMATED | flag::TRANSFORM) != 0;
        let Ok(number) = usize::try_from(record.matrix()) else {
            return (Mat4::IDENTITY, Normals::Unit);
        };
        let Some(matrix) = self.matrix(number) else {
            self.odd
                .note(Severity::Warning, "refers to a transform which isn't there", name);
            return (Mat4::IDENTITY, Normals::Unit);
        };
        if matrix == Mat4::IDENTITY {
            return (matrix, Normals::Unit);
        }
        if !flagged {
            // as the original, which draws it where its parent is
            let what = "has a transform which isn't used, for its flags don't say so";
            self.odd.note(Severity::Warning, what, name);
            return (Mat4::IDENTITY, Normals::Unit);
        }
        let Some(matrix) = affine(matrix) else {
            self.odd
                .note(Severity::Warning, "has a transform which makes no sense", name);
            return (Mat4::IDENTITY, Normals::Unit);
        };
        let normals = scale_of(&matrix);
        if normals != Normals::Unit {
            self.odd.note(Severity::Info, "scaled by its transform", name);
        }
        (matrix, normals)
    }

    fn matrix(&self, number: usize) -> Option<Mat4> {
        let (chunk, matrices) = self.chunks.transforms?;
        match matrices {
            Matrices::Single => {
                let bytes = chunk.as_chunks::<64>().0.get(number)?;
                Some(Mat4::from_cols_array(&std::array::from_fn(|i| {
                    f32_at(bytes, i * 4)
                })))
            }
            Matrices::Double => {
                let bytes = chunk.as_chunks::<128>().0.get(number)?;
                let value = |i: usize| {
                    f64::from_bits(
                        u64::from(u32_at(bytes, i * 8 + 4)) << 32 | u64::from(u32_at(bytes, i * 8)),
                    )
                };
                Some(DMat4::from_cols_array(&std::array::from_fn(value)).as_mat4())
            }
        }
    }

    fn surface(
        &mut self,
        record: Record<'_>,
        kind: &Kind,
        name: &str,
        materials: &[&[u8]],
    ) -> Result<(Surface, Passes), Error> {
        let flags = record.flags();
        let surface = match record.texture() {
            0 => Surface::Colour,
            number @ 1.. => match materials
                .get(number as usize)
                .map(|material| Ok(self.text(material)?.replace('\\', "/")))
                .transpose()?
            {
                Some(material) if material.is_empty() || material == "colored" => Surface::Colour,
                Some(material) => Surface::Material(material),
                None => {
                    self.odd
                        .note(Severity::Error, "refers to a material which isn't there", name);
                    Surface::Colour
                }
            },
            number => match Skin::numbered(number.unsigned_abs()) {
                Some(skin) => Surface::Skin(skin),
                None => {
                    self.odd
                        .note(Severity::Error, "refers to a skin other than -1 to -4", name);
                    Surface::Colour
                }
            },
        };
        let passes = passes_of(flags).unwrap_or(match &surface {
            Surface::Material(_) => Passes::ByMaterial,
            Surface::Colour if record.texture() > 0 => Passes::Opaque,
            Surface::Colour | Surface::Skin(_) => Passes::None,
        });
        Ok(look_of(kind, surface, passes))
    }

    fn kind(&mut self, number: usize, record: Record<'_>, name: &str) -> Result<Kind, Error> {
        let stray = "has vertices nothing can be done with";
        Ok(match record.kind() {
            primitive @ (kind::TRIANGLES | kind::TRIANGLE_STRIP | kind::TRIANGLE_FAN) => {
                let vertices = self.vertices(number, record, name)?;
                if vertices.is_empty() {
                    return Ok(Kind::Group);
                }
                let user_data = self.user_data(record);
                let mut indices = self.indices(number, record, vertices.len())?;
                if primitive != kind::TRIANGLES {
                    indices = triangles_of(primitive, &indices);
                }
                if !indices.len().is_multiple_of(3) {
                    self.odd
                        .note(Severity::Warning, "its last triangle isn't whole", name);
                    indices.truncate(indices.len() / 3 * 3);
                }
                let mut geometry = Geometry {
                    vertices,
                    indices,
                    user_data,
                    levels: Vec::new(),
                };
                if self.chunks.vertices.is_some_and(|(_, layout)| !layout.tangent) {
                    geometry.calculate_tangents();
                }
                Kind::Mesh(geometry)
            }
            kind::STARS => {
                let star = |vertex: &Vertex| Star {
                    position: vertex.position,
                    colour: vertex.normal,
                };
                Kind::Stars(self.vertices(number, record, name)?.iter().map(star).collect())
            }
            kind::LIGHT => Kind::Light(record.light()),
            other => {
                if !matches!(other, kind::GROUP | kind::TEXT) {
                    self.odd
                        .note(Severity::Warning, "is of a kind which isn't known", name);
                } else if record.vertices().0 > 0 {
                    self.odd.note(Severity::Warning, stray, name);
                }
                if other == kind::TEXT {
                    Kind::Text
                } else {
                    Kind::Group
                }
            }
        })
    }

    fn vertices(&mut self, number: usize, record: Record<'_>, name: &str) -> Result<Vec<Vertex>, Error> {
        let (chunk, layout) = match (self.chunks.vertices, record.vertices().0) {
            (Some(chunk), 1..) => chunk,
            _ => return Ok(Vec::new()),
        };
        let size = layout.size();
        let available = chunk.len() / size;
        let range = range(number, "vertices", record.vertices(), available)?;
        self.vertices += range.len();
        check_total("vertices", self.vertices, available)?;
        let read = |bytes: &[u8]| {
            if layout.packed {
                let half = |at: usize| half_to_f32(u16_at(bytes, at));
                return Vertex {
                    position: Vec3::new(half(0), half(2), half(4)),
                    normal: unpack_snorm(u32_at(bytes, 8)).truncate(),
                    uv: Vec2::new(half(12), half(14)),
                    tangent: unpack_snorm(u32_at(bytes, 16)),
                };
            }
            let float = |at: usize| f32_at(bytes, at);
            Vertex {
                position: Vec3::new(float(0), float(4), float(8)),
                normal: Vec3::new(float(12), float(16), float(20)),
                uv: Vec2::new(float(24), float(28)),
                tangent: if layout.tangent {
                    vec4_at(bytes, 32)
                } else {
                    Vec4::ZERO
                },
            }
        };
        let bytes = chunk
            .get(range.start * size..range.end * size)
            .unwrap_or_default();
        let mut vertices: Vec<Vertex> = bytes.chunks_exact(size).map(read).collect();
        let (mut places, mut tangents) = (false, false);
        for vertex in &mut vertices {
            places |= vertex.mend_place();
            tangents |= vertex.mend_tangent();
        }
        if places {
            let what = "has vertices whose numbers aren't any, or beyond all sense";
            self.odd.note(Severity::Warning, what, name);
        }
        if tangents {
            self.odd
                .note(Severity::Info, "has tangents which aren't numbers", name);
        }
        Ok(vertices)
    }

    /// The data for the shader of vertices which were read already.
    fn user_data(&self, record: Record<'_>) -> Vec<Vec4> {
        let Some((chunk, layout)) = self.chunks.vertices.filter(|(_, layout)| layout.user_data) else {
            return Vec::new();
        };
        let size = layout.size();
        let (count, first) = record.vertices();
        let read = |bytes: &[u8]| {
            if layout.packed {
                Vec4::from_array([0, 2, 4, 6].map(|part| half_to_f32(u16_at(bytes, size - 8 + part))))
            } else {
                vec4_at(bytes, size - 16)
            }
        };
        let vertices = chunk.chunks_exact(size).skip(first.max(0) as usize);
        vertices.take(count.max(0) as usize).map(read).collect()
    }

    fn indices(&mut self, number: usize, record: Record<'_>, vertices: usize) -> Result<Vec<u32>, Error> {
        let (chunk, size) = match (self.chunks.indices, record.indices().0) {
            (Some(chunk), 1..) => chunk,
            _ => return Ok((0..vertices as u32).collect()),
        };
        let available = chunk.len() / size;
        let range = range(number, "indices", record.indices(), available)?;
        self.indices += range.len();
        check_total("indices", self.indices, available)?;
        let bytes = chunk
            .get(range.start * size..range.end * size)
            .unwrap_or_default();
        let indices: Vec<u32> = match size {
            1 => bytes.iter().map(|&index| u32::from(index)).collect(),
            2 => {
                let (indices, _) = bytes.as_chunks();
                indices
                    .iter()
                    .map(|&index| u32::from(u16::from_le_bytes(index)))
                    .collect()
            }
            _ => {
                let (indices, _) = bytes.as_chunks();
                indices.iter().map(|&index| u32::from_le_bytes(index)).collect()
            }
        };
        match indices.iter().find(|&&index| index as usize >= vertices) {
            Some(&index) => Err(Error::BadIndex {
                submodel: number,
                index,
                vertices,
            }),
            None => Ok(indices),
        }
    }
}

/// In which passes a submodel with these flags is drawn, `None` if they don't say.
pub(crate) fn passes_of(flags: u32) -> Option<Passes> {
    let by_skin = (0..Skin::COUNT as u32).find(|skin| flags & flag::SKIN << skin != 0);
    match (flags & flag::OPAQUE != 0, flags & flag::TRANSLUCENT != 0) {
        (true, true) => Some(Passes::Both),
        (true, false) => Some(Passes::Opaque),
        (false, true) => Some(Passes::Translucent),
        (false, false) => Some(Passes::BySkin(Skin::numbered(by_skin? + 1)?)),
    }
}

/// What a submodel of the kind is covered with and when it is drawn, whatever the file says.
pub(crate) fn look_of(kind: &Kind, surface: Surface, passes: Passes) -> (Surface, Passes) {
    match kind {
        Kind::Group | Kind::Text => (surface, Passes::None),
        Kind::Stars(_) => (Surface::Material("stars".into()), Passes::Opaque),
        // the glare of a light is translucent, which files older than the glare don't know
        Kind::Light(_) if passes == Passes::Opaque => (surface, Passes::Both),
        Kind::Light(_) | Kind::Mesh(_) => (surface, passes),
    }
}

/// What the name of a submodel says of it.
pub(crate) fn follow_name(submodel: &mut Submodel, role: Role) {
    let name = submodel.name.as_str();
    // the lit part of a lamp lies where the dark one does
    let lit = name.starts_with("Light_On") || (role == Role::Vehicle && name.ends_with("_on"));
    submodel.visible = !lit;
    // the flat shadows of old models must not shine
    let shines = if name == "cien" { 0.0 } else { 1.0 };
    submodel.specular = submodel.specular.clamp(Vec3::ZERO, Vec3::ONE) * shines;
}

/// What a submodel refers to, checked to be there.
fn range(
    submodel: usize,
    what: &'static str,
    (count, first): (i32, i32),
    available: usize,
) -> Result<Range<usize>, Error> {
    let end = i64::from(first) + i64::from(count);
    if first < 0 || count < 0 || end > available as i64 {
        return Err(Error::Outside {
            submodel,
            what,
            first: first.into(),
            count: count.into(),
            available,
        });
    }
    Ok(first as usize..end as usize)
}

fn check_total(what: &'static str, total: usize, available: usize) -> Result<(), Error> {
    if total > available.saturating_mul(MAX_REPEATS) {
        return Err(Error::Repeated {
            what,
            total,
            available,
        });
    }
    Ok(())
}

/// The triangles of a strip or a fan.
pub(crate) fn triangles_of(primitive: i32, indices: &[u32]) -> Vec<u32> {
    let mut triangles = Vec::with_capacity(indices.len().saturating_mul(3));
    for (at, window) in indices.windows(3).enumerate() {
        triangles.extend(match primitive {
            kind::TRIANGLE_FAN => [indices[0], window[1], window[2]],
            _ if at % 2 == 1 => [window[1], window[0], window[2]],
            _ => [window[0], window[1], window[2]],
        });
    }
    triangles
}

/// The transform as OpenGL applies it, whose last row may hold a scale. `None` if it can't be one.
pub(crate) fn affine(matrix: Mat4) -> Option<Mat4> {
    let row = matrix.row(3);
    let scaled = matrix * (1.0 / row.w);
    let plain = row.truncate() == Vec3::ZERO && scaled.is_finite();
    // only the scale is taken out, so that all the other matrices stay as they are to the last bit
    plain.then_some(if row.w == 1.0 { matrix } else { scaled })
}

/// What a transform does to the normals.
pub(crate) fn scale_of(matrix: &Mat4) -> Normals {
    let scale = Vec3::new(
        matrix.x_axis.truncate().length(),
        matrix.y_axis.truncate().length(),
        matrix.z_axis.truncate().length(),
    );
    if (scale - Vec3::ONE).abs().max_element() <= 0.01 {
        Normals::Unit
    } else if (scale.x - scale.y).abs() < 0.01 && (scale.y - scale.z).abs() < 0.01 {
        Normals::Rescale
    } else {
        Normals::Normalize
    }
}
