// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/scenewalk.cpp
//! A model made ready for the graphics card. This needs no card, so it can be done on any thread.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use rsz_model::eu07m::{LightVertex, Rigged};
use rsz_model::{Animation, Kind, Model, Passes, Submodel, SubmodelId, Surface};

use crate::bending::Bending;
use crate::ids::MaterialId;
use crate::material::ModelMaterials;

/// A corner of a triangle on the card.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuVertex {
    /// Metres.
    pub position: [f32; 3],
    /// Place in the texture.
    pub uv: [f32; 2],
    /// Normal; the sign of the last number is that of the direction across the tangent, its size the number of the corner in the
    /// textures of [`Features::VERTEX_ANIMATION`], from 1.
    ///
    /// [`Features::VERTEX_ANIMATION`]: crate::material::Features::VERTEX_ANIMATION
    pub normal: [i16; 4],
    /// Direction the texture runs in.
    pub tangent: [i8; 4],
}

impl GpuVertex {
    /// Its layout for a pipeline, from shader location 0.
    pub(crate) const ATTRIBUTES: [wgpu::VertexAttribute; 4] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Snorm16x4, 3 => Snorm8x4];

    /// Packs a corner.
    pub fn new(position: Vec3, uv: [f32; 2], normal: Vec3, tangent: Vec4) -> Self {
        let normal = normal.normalize_or(Vec3::Y);
        let short = |value: f32| (value * 32767.0).round() as i16;
        let byte = |value: f32| (value.clamp(-1.0, 1.0) * 127.0).round() as i8;
        let along = tangent.truncate().normalize_or(Vec3::X);
        Self {
            position: position.to_array(),
            uv,
            normal: [
                short(normal.x),
                short(normal.y),
                short(normal.z),
                if tangent.w < 0.0 { -32767 } else { 32767 },
            ],
            tangent: [byte(along.x), byte(along.y), byte(along.z), 0],
        }
    }

    /// The same with its number in the textures which move it. Numbers which can't be kept leave it without one.
    #[must_use]
    pub fn numbered(mut self, number: f32) -> Self {
        let number = (number + 0.5).floor();
        if (0.0..32766.0).contains(&number) {
            self.normal[3] = self.normal[3].signum() * (number as i16 + 1);
        }
        self
    }
}

/// What a part is covered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PartSurface {
    /// The diffuse colour.
    Colour,
    /// A material.
    Material(MaterialId),
    /// The skin of this number of the instance.
    Skin(u8),
}

/// Triangles drawn at a time.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The first index and how many there are.
    pub first_index: u32,
    /// How many indices.
    pub index_count: u32,
    /// The submodel whose transform moves the part: its own, or one it is fixed to. `None`: it is fixed to the model.
    pub submodel: Option<u32>,
    /// The first submodel it was made of: it goes by the state the application gives to that one.
    pub origin: u32,
    /// What covers it.
    pub surface: PartSurface,
    /// When it is drawn.
    pub passes: Passes,
    /// Diffuse colour of the submodel, as authored.
    pub diffuse: Vec3,
    /// Brightness of the specular colour.
    pub specular: f32,
    /// It shines when the light around is below this.
    pub self_illumination: f32,
    /// How strongly it shines.
    pub light_level: f32,
    /// It is drawn from this distance on, squared.
    pub nearest: f32,
    /// And up to this one.
    pub farthest: f32,
    /// Middle of a ball around it, in the frame of the submodel or the model.
    pub centre: Vec3,
    /// Radius of that ball.
    pub radius: f32,
    /// The number of the skeleton it bends by.
    pub skeleton: Option<u32>,
}

/// A light of a model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelLamp {
    /// Its submodel.
    pub submodel: u32,
    /// How it shines.
    pub light: rsz_model::Light,
    /// Its colour, as authored.
    pub colour: Vec3,
    /// It shines when the light around is below this.
    pub self_illumination: f32,
    /// It is seen from this distance on, squared.
    pub nearest: f32,
    /// And up to this one.
    pub farthest: f32,
}

/// Points of light of a model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelStars {
    /// Their submodel.
    pub submodel: u32,
    /// They shine when the light around is below this.
    pub self_illumination: f32,
    /// Where they are, and their linear colours.
    pub stars: Vec<(Vec3, Vec3)>,
    /// They are seen from this distance on, squared.
    pub nearest: f32,
    /// And up to this one.
    pub farthest: f32,
}

/// What is left of a submodel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// The submodel it hangs on.
    pub parent: Option<u32>,
    /// Whether it is shown when the application says nothing.
    pub visible: bool,
    /// Its place when nothing moves, from its own frame to that of the model.
    pub rest: Mat4,
    /// The submodel which turns to the camera: this one, or one it hangs on.
    pub billboard: Option<u32>,
}

/// A model ready to be sent to the card.
#[derive(Clone, Debug, Default)]
pub struct PreparedModel {
    pub(crate) vertices: Vec<GpuVertex>,
    pub(crate) indices: Vec<u32>,
    pub(crate) parts: Vec<Part>,
    pub(crate) lamps: Vec<ModelLamp>,
    pub(crate) stars: Vec<ModelStars>,
    pub(crate) joints: Vec<Joint>,
    /// Its corners may be moved by textures.
    pub(crate) moves: bool,
    /// Some submodel is hidden until the application shows it.
    pub(crate) any_hidden: bool,
    /// Some submodel turns to the camera.
    pub(crate) any_billboard: bool,
    /// Nothing of it is seen from farther away, squared.
    pub(crate) farthest: f32,
    pub(crate) centre: Vec3,
    pub(crate) radius: f32,
    pub(crate) bending: Bending,
}

/// Whether a submodel stays on its own.
pub type StaysAlone<'a> = dyn Fn(SubmodelId, &Submodel) -> bool + Sync + 'a;

/// How a model is made ready.
#[derive(Clone, Copy, Default)]
pub struct PrepareOptions<'a> {
    /// Submodels which stay on their own although nothing in the file says that they move: the ones the application moves, hides,
    /// lights or gives a picture. All others are joined by their materials with what they are fixed to, so they are drawn together.
    /// `None`: nothing is joined.
    pub join: Option<&'a StaysAlone<'a>>,
}

impl std::fmt::Debug for PrepareOptions<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrepareOptions")
            .field("join", &self.join.is_some())
            .finish()
    }
}

/// A corner of a mesh made in code.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshVertex {
    /// Metres.
    pub position: Vec3,
    /// Away from the surface.
    pub normal: Vec3,
    /// Place in the texture.
    pub uv: Vec2,
}

/// Parts which may be drawn as one.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Likeness {
    anchor: Option<u32>,
    surface: PartSurface,
    passes: Passes,
    numbers: [u32; 8],
}

impl PreparedModel {
    /// Makes a model ready. A name of a material which is not in `materials` leaves its submodels with their plain colour.
    pub fn new(model: &Model, materials: &ModelMaterials, options: &PrepareOptions<'_>) -> Self {
        Self::make(model, None, materials, options)
    }

    /// The same for a model with bones: its meshes bend by the transforms of their bones in [`Instance::pose`], which a rig gives with
    /// `Animator::apply` and `Model::pose`.
    ///
    /// [`Instance::pose`]: crate::frame::Instance::pose
    pub fn rigged(rigged: &Rigged, materials: &ModelMaterials, options: &PrepareOptions<'_>) -> Self {
        Self::make(&rigged.model, Some(rigged), materials, options)
    }

    fn make(
        model: &Model,
        rigged: Option<&Rigged>,
        materials: &ModelMaterials,
        options: &PrepareOptions<'_>,
    ) -> Self {
        let mut prepared = Self::default();
        // corners which belong to lamps are parted at the end, so that the numbers of the submodels stay
        let mut of_lamps: Vec<(usize, &[LightVertex], usize)> = Vec::new();
        let rest = model.rest_transforms();
        // the ranges of distance of a submodel hold for all under it
        let mut ranges: Vec<(f32, f32)> = Vec::with_capacity(model.len());
        // the submodel each one moves with: itself, or the nearest one above it which can move; `None` is the model
        let mut anchors: Vec<Option<u32>> = Vec::with_capacity(model.len());
        let mut joined: HashMap<Likeness, (Part, Vec<GpuVertex>, Vec<u32>)> = HashMap::new();
        let mut order: Vec<Likeness> = Vec::new();

        for (id, submodel) in model.iter() {
            let index = id.index() as u32;
            let parent = submodel.parent().map(SubmodelId::index);
            let above = parent
                .and_then(|parent| ranges.get(parent).copied())
                .unwrap_or((0.0, f32::INFINITY));
            let range = (
                submodel.min_distance_squared.max(above.0),
                submodel.max_distance_squared.min(above.1),
            );
            ranges.push(range);
            let turned = parent
                .and_then(|parent| prepared.joints.get(parent))
                .and_then(|joint: &Joint| joint.billboard);
            let billboard = if submodel.animation == Animation::Billboard {
                Some(index)
            } else {
                turned
            };
            prepared.any_billboard |= billboard.is_some();
            let transform = rest.get(id.index()).copied().unwrap_or(Mat4::IDENTITY);
            let above = parent.and_then(|parent| anchors.get(parent).copied()).flatten();
            let from_anchor = match above.and_then(|anchor| prepared.joints.get(anchor as usize)) {
                Some(joint) => joint.rest.inverse() * transform,
                None => transform,
            };
            let skin = rigged.filter(|rigged| rigged.rig.skins.iter().any(|(mesh, _)| *mesh == id));
            let lamps = rigged
                .and_then(|rigged| rigged.light_vertices.iter().find(|(mesh, _)| *mesh == id))
                .map(|(_, corners)| corners.as_slice());
            let alone =
                skin.is_some() || lamps.is_some() || options.join.is_none_or(|alone| alone(id, submodel));
            // what textures move is where they say, in the frame of the submodel itself
            let numbered = submodel.geometry().is_some_and(|geometry| {
                matches!(submodel.surface, Surface::Material(_) | Surface::Skin(_))
                    && geometry.user_data().iter().any(|data| data.x != 0.0)
            });
            prepared.moves |= numbered;
            let still = !alone
                && !numbered
                && !submodel.animated
                && submodel.animation == Animation::None
                && submodel.visible
                && from_anchor.is_finite();
            let anchor = if still { above } else { Some(index) };
            anchors.push(anchor);
            prepared.any_hidden |= !submodel.visible;
            prepared.joints.push(Joint {
                parent: parent.map(|parent| parent as u32),
                visible: submodel.visible,
                rest: transform,
                billboard,
            });
            match &submodel.kind {
                Kind::Mesh(geometry) => {
                    if submodel.passes == Passes::None || geometry.indices().is_empty() {
                        continue;
                    }
                    let part = part_of(submodel, index, range, materials, anchor);
                    let number = |corner: usize| {
                        geometry
                            .user_data()
                            .get(corner)
                            .filter(|_| numbered)
                            .map_or(f32::MAX, |data| data.x)
                    };
                    let corner = |(place, vertex): (usize, &rsz_model::Vertex)| {
                        GpuVertex::new(
                            vertex.position,
                            vertex.uv.to_array(),
                            vertex.normal,
                            vertex.tangent,
                        )
                        .numbered(number(place))
                    };
                    if !alone {
                        let from_anchor = if still { from_anchor } else { Mat4::IDENTITY };
                        let likeness = likeness(&part);
                        let (_, vertices, indices) = joined.entry(likeness.clone()).or_insert_with(|| {
                            order.push(likeness);
                            (part, Vec::new(), Vec::new())
                        });
                        let base = vertices.len() as u32;
                        let turned = Mat3::from_mat4(from_anchor);
                        let normals = turned.inverse().transpose();
                        let normals = if normals.is_finite() { normals } else { turned };
                        vertices.extend(geometry.vertices().iter().enumerate().map(|(place, vertex)| {
                            GpuVertex::new(
                                from_anchor.transform_point3(vertex.position),
                                vertex.uv.to_array(),
                                normals * vertex.normal,
                                (turned * vertex.tangent.truncate()).extend(vertex.tangent.w),
                            )
                            .numbered(number(place))
                        }));
                        indices.extend(geometry.indices().iter().map(|index| base + index));
                    } else {
                        let vertices: Vec<_> = geometry.vertices().iter().enumerate().map(corner).collect();
                        let first = prepared.vertices.len();
                        prepared.push(part, &vertices, geometry.indices());
                        if let (Some(rigged), Some(part)) = (skin, prepared.parts.last_mut()) {
                            part.skeleton = prepared.bending.add(&rigged.rig, id, first, vertices.len());
                        }
                        if let Some(corners) = lamps.filter(|corners| corners.len() == vertices.len()) {
                            of_lamps.push((prepared.parts.len() - 1, corners, first));
                        }
                    }
                }
                Kind::Light(light) => prepared.lamps.push(ModelLamp {
                    submodel: index,
                    light: light.clone(),
                    colour: submodel.diffuse,
                    self_illumination: submodel.self_illumination,
                    nearest: range.0,
                    farthest: range.1,
                }),
                Kind::Stars(stars) => prepared.stars.push(ModelStars {
                    submodel: index,
                    self_illumination: submodel.self_illumination,
                    stars: stars
                        .iter()
                        .map(|star| (star.position, star.colour.max(Vec3::ZERO).powf(2.2)))
                        .collect(),
                    nearest: range.0,
                    farthest: range.1,
                }),
                Kind::Group | Kind::Text => {}
            }
        }
        for likeness in order {
            if let Some((part, vertices, indices)) = joined.remove(&likeness) {
                prepared.push(part, &vertices, &indices);
            }
        }
        for (part, corners, first) in of_lamps {
            prepared.part_lamps(part, corners, first);
        }
        prepared.surround();
        prepared
    }

    /// Parts the triangles of a part by the lamps they belong to. What is always seen stays in it, each other kind gets a part of its own
    /// with a submodel to switch it by, which has no other use: it hangs on that of the mesh.
    fn part_lamps(&mut self, number: usize, corners: &[LightVertex], first: usize) {
        let part = self.parts[number].clone();
        let range = part.first_index as usize..(part.first_index + part.index_count) as usize;
        let kind_of = |three: &[u32; 3]| {
            let corner = (three[0] as usize).checked_sub(first);
            let kind = corner.and_then(|corner| corners.get(corner));
            kind.copied().unwrap_or(LightVertex::Always)
        };
        let mut kinds: Vec<(LightVertex, Vec<u32>)> = vec![(LightVertex::Always, Vec::new())];
        for three in self.indices[range].as_chunks::<3>().0 {
            let kind = kind_of(three);
            match kinds.iter_mut().find(|(other, _)| *other == kind) {
                Some((_, indices)) => indices.extend(three),
                None => kinds.push((kind, three.to_vec())),
            }
        }
        let mut next = part.first_index as usize;
        for (kind, indices) in kinds {
            self.indices[next..next + indices.len()].copy_from_slice(&indices);
            let mut own = Part {
                first_index: next as u32,
                index_count: indices.len() as u32,
                ..part.clone()
            };
            next += indices.len();
            if kind == LightVertex::Always {
                self.parts[number] = own;
                continue;
            }
            // dark until the application lights it
            let visible = matches!(kind, LightVertex::Dark(_));
            own.origin = self.joints.len() as u32;
            self.bending.lights.push((kind, own.origin));
            self.any_hidden |= !visible;
            self.joints.push(Joint {
                parent: Some(part.origin),
                visible,
                rest: Mat4::IDENTITY,
                billboard: None,
            });
            self.parts.push(own);
        }
    }

    /// Adds triangles made in code, fixed to the model: every three of `indices` make one, seen from the side their corners go round
    /// against the clock. Indices past the end are left out with their triangles.
    pub fn add_mesh(&mut self, vertices: &[MeshVertex], indices: &[u32], material: MaterialId) -> &mut Self {
        let known = |index: &u32| vertices.get(*index as usize);
        let indices: Vec<u32> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|three| three.iter().all(|index| known(index).is_some()))
            .flatten()
            .copied()
            .collect();
        let mut tangents = vec![(Vec3::ZERO, Vec3::ZERO); vertices.len()];
        for three in indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|corner| vertices[three[corner] as usize]);
            let (e1, e2, d1, d2) = (
                b.position - a.position,
                c.position - a.position,
                b.uv - a.uv,
                c.uv - a.uv,
            );
            let area = d1.x * d2.y - d2.x * d1.y;
            if area.abs() > 1e-12 {
                let (along, across) = ((e1 * d2.y - e2 * d1.y) / area, (e2 * d1.x - e1 * d2.x) / area);
                for &corner in three {
                    let sum = &mut tangents[corner as usize];
                    *sum = (sum.0 + along, sum.1 + across);
                }
            }
        }
        let packed: Vec<_> = vertices
            .iter()
            .zip(&tangents)
            .map(|(vertex, &(along, across))| {
                let side = if vertex.normal.cross(along).dot(across) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                GpuVertex::new(
                    vertex.position,
                    vertex.uv.to_array(),
                    vertex.normal,
                    along.extend(side),
                )
            })
            .collect();
        let origin = self.joints.len() as u32;
        self.joints.push(Joint {
            parent: None,
            visible: true,
            rest: Mat4::IDENTITY,
            billboard: None,
        });
        let part = Part {
            first_index: 0,
            index_count: 0,
            submodel: None,
            origin,
            surface: PartSurface::Material(material),
            passes: Passes::ByMaterial,
            diffuse: Vec3::ONE,
            specular: 0.0,
            self_illumination: 0.0,
            light_level: 0.0,
            nearest: 0.0,
            farthest: f32::INFINITY,
            centre: Vec3::ZERO,
            radius: 0.0,
            skeleton: None,
        };
        self.push(part, &packed, &indices);
        self.surround();
        self
    }

    fn push(&mut self, mut part: Part, vertices: &[GpuVertex], indices: &[u32]) {
        let base = self.vertices.len() as u32;
        part.first_index = self.indices.len() as u32;
        part.index_count = indices.len() as u32;
        let positions = || vertices.iter().map(|vertex| Vec3::from_array(vertex.position));
        if let Some(bounds) = rsz_model::Aabb::around(positions()) {
            part.centre = bounds.centre();
            part.radius = positions()
                .map(|p| p.distance_squared(part.centre))
                .fold(0.0, f32::max)
                .sqrt();
        }
        self.vertices.extend_from_slice(vertices);
        self.indices.extend(indices.iter().map(|index| base + index));
        self.parts.push(part);
    }

    /// A ball around everything at rest.
    fn surround(&mut self) {
        let mut balls: Vec<(Vec3, f32)> = Vec::new();
        for part in &self.parts {
            let place = part
                .submodel
                .and_then(|index| self.joints.get(index as usize))
                .map(|joint| joint.rest);
            let place = place.unwrap_or(Mat4::IDENTITY);
            balls.push((
                place.transform_point3(part.centre),
                part.radius * scale_of(&place),
            ));
        }
        let spots = self
            .lamps
            .iter()
            .map(|lamp| lamp.submodel)
            .chain(self.stars.iter().map(|stars| stars.submodel));
        for submodel in spots {
            if let Some(joint) = self.joints.get(submodel as usize) {
                balls.push((joint.rest.w_axis.truncate(), 0.1));
            }
        }
        let ranges = self.parts.iter().map(|part| part.farthest);
        let ranges = ranges.chain(self.lamps.iter().map(|lamp| lamp.farthest));
        self.farthest = ranges
            .chain(self.stars.iter().map(|stars| stars.farthest))
            .fold(0.0, f32::max);
        let corners = balls
            .iter()
            .flat_map(|&(centre, radius)| [centre - radius, centre + radius]);
        if let Some(bounds) = rsz_model::Aabb::around(corners) {
            self.centre = bounds.centre();
            self.radius = balls
                .iter()
                .map(|&(centre, radius)| centre.distance(self.centre) + radius)
                .fold(0.0, f32::max);
        }
    }

    /// Bytes it takes on the card.
    pub fn bytes(&self) -> u64 {
        (size_of_val(self.vertices.as_slice()) + size_of_val(self.indices.as_slice())) as u64
            + self.bending.bytes()
    }

    /// A ball around the model at rest: its middle and radius.
    pub fn ball(&self) -> (Vec3, f32) {
        (self.centre, self.radius)
    }

    /// The parts it is drawn in.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Triangles of all the parts.
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}

/// The largest scale of a transform.
pub(crate) fn scale_of(transform: &Mat4) -> f32 {
    let axes = [transform.x_axis, transform.y_axis, transform.z_axis];
    axes.iter()
        .map(|axis| axis.truncate().length_squared())
        .fold(0.0, f32::max)
        .sqrt()
}

fn part_of(
    submodel: &Submodel,
    index: u32,
    range: (f32, f32),
    materials: &ModelMaterials,
    anchor: Option<u32>,
) -> Part {
    let surface = match &submodel.surface {
        Surface::Colour => PartSurface::Colour,
        Surface::Skin(skin) => PartSurface::Skin(skin.index() as u8),
        Surface::Material(name) => materials
            .named
            .get(name)
            .map_or(PartSurface::Colour, |&material| PartSurface::Material(material)),
    };
    Part {
        first_index: 0,
        index_count: 0,
        submodel: anchor,
        origin: index,
        surface,
        passes: submodel.passes,
        diffuse: submodel.diffuse,
        specular: submodel.specular.max_element(),
        self_illumination: submodel.self_illumination,
        light_level: submodel.light_level,
        nearest: range.0,
        farthest: range.1,
        centre: Vec3::ZERO,
        radius: 0.0,
        skeleton: None,
    }
}

fn likeness(part: &Part) -> Likeness {
    let numbers = [
        part.diffuse.x,
        part.diffuse.y,
        part.diffuse.z,
        part.specular,
        part.self_illumination,
        part.light_level,
        part.nearest,
        part.farthest,
    ];
    Likeness {
        anchor: part.submodel,
        surface: part.surface,
        passes: part.passes,
        numbers: numbers.map(f32::to_bits),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, vec3};
    use rsz_model::{Geometry, Vertex};

    fn triangle(at: Vec3) -> Kind {
        let corner = |x: f32, y: f32| Vertex {
            position: at + vec3(x, y, 0.0),
            normal: Vec3::Z,
            uv: Vec2::new(x, y),
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
        };
        let vertices = vec![corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0)];
        Kind::Mesh(Geometry::new(vertices, None).expect("a triangle"))
    }

    fn with(mut submodel: Submodel, change: impl FnOnce(&mut Submodel)) -> Submodel {
        change(&mut submodel);
        submodel
    }

    fn mesh(name: &str, at: Vec3) -> Submodel {
        with(Submodel::new(name, triangle(at)), |s| {
            (s.passes, s.max_distance_squared) = (Passes::Opaque, 1e6)
        })
    }

    const JOIN_ALL: PrepareOptions<'static> = PrepareOptions {
        join: Some(&|_, _| false),
    };

    #[test]
    fn still_submodels_are_joined_and_moving_ones_are_not() {
        let mut model = Model::default();
        let body = model.add(None, Submodel::new("body", Kind::Group));
        let mut placed = mesh("a", Vec3::ZERO);
        placed.transform = Mat4::from_translation(vec3(0.0, 5.0, 0.0));
        model.add(Some(body), placed);
        model.add(Some(body), mesh("b", Vec3::ZERO));
        let mut wheel = mesh("wheel", Vec3::ZERO);
        wheel.animated = true;
        let wheel = model.add(Some(body), wheel);
        model.add(Some(wheel), mesh("spoke", Vec3::ZERO));

        let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
        assert_eq!(prepared.parts.len(), 2, "the body, and the wheel with its spoke");
        assert!(
            prepared
                .parts
                .iter()
                .any(|part| part.submodel == Some(wheel.index() as u32) && part.index_count == 6)
        );
        let joined = prepared
            .parts
            .iter()
            .find(|part| part.submodel.is_none())
            .expect("a joined part");
        assert_eq!(joined.index_count, 6);
        assert!(
            (joined.centre.y - 3.0).abs() < 1e-5,
            "moved to the frame of the model: {}",
            joined.centre
        );
        assert!(
            prepared
                .indices
                .iter()
                .all(|&index| (index as usize) < prepared.vertices.len())
        );

        let apart = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
        assert_eq!(apart.parts.len(), 4);
        assert!((prepared.radius - apart.radius).abs() < 1.5);
    }

    #[test]
    fn what_the_application_changes_stays_alone() {
        let mut model = Model::default();
        let screen = model.add(None, mesh("screen", Vec3::ZERO));
        model.add(Some(screen), mesh("frame", vec3(0.0, 1.0, 0.0)));
        model.add(None, mesh("desk", Vec3::ZERO));
        let options = PrepareOptions {
            join: Some(&|_, submodel: &Submodel| submodel.name == "screen"),
        };
        let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &options);
        // the frame goes with the screen, but doesn't show its picture
        let of_screen: Vec<_> = prepared
            .parts
            .iter()
            .map(|part| (part.submodel, part.origin))
            .collect();
        assert_eq!(prepared.parts.len(), 3);
        for expected in [(Some(0), 0), (Some(0), 1), (None, 2)] {
            assert!(of_screen.contains(&expected), "{of_screen:?}");
        }
    }

    #[test]
    fn a_mesh_made_in_code_leaves_wrong_triangles_out() {
        let corner = |x: f32, y: f32| MeshVertex {
            position: vec3(x, y, 0.0),
            normal: Vec3::Z,
            uv: Vec2::new(x, -y),
        };
        let vertices = [corner(0.0, 0.0), corner(2.0, 0.0), corner(0.0, 2.0)];
        let mut model = PreparedModel::default();
        model.add_mesh(&vertices, &[0, 1, 2, 0, 1, 3, 0], MaterialId(7));
        assert_eq!(
            (model.triangles(), model.parts.len(), model.joints.len()),
            (1, 1, 1)
        );
        assert_eq!(
            model.vertices[0].tangent,
            [127, 0, 0, 0],
            "the texture runs along x"
        );
        assert_eq!(model.vertices[0].normal[3], -32767, "and is mirrored");
        assert!(
            (model.radius - 2_f32.sqrt()).abs() < 1e-5 && model.centre.distance(vec3(1.0, 1.0, 0.0)) < 1e-5
        );
        model.add_mesh(&vertices, &[0, 1, 2], MaterialId(8));
        assert_eq!(model.indices, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_child_is_drawn_no_farther_than_its_parent() {
        let mut model = Model::default();
        let near = with(Submodel::new("near", Kind::Group), |s| {
            s.max_distance_squared = 100.0
        });
        let near = model.add(None, near);
        let child = with(mesh("child", Vec3::ZERO), |s| s.min_distance_squared = 25.0);
        model.add(Some(near), child);
        let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &PrepareOptions::default());
        assert_eq!(
            (prepared.parts[0].nearest, prepared.parts[0].farthest),
            (25.0, 100.0)
        );
    }

    #[test]
    fn different_looks_stay_apart() {
        let mut model = Model::default();
        model.add(None, mesh("a", Vec3::ZERO));
        model.add(
            None,
            with(mesh("b", Vec3::ZERO), |s| s.diffuse = vec3(1.0, 0.0, 0.0)),
        );
        let hidden = with(mesh("light_on", Vec3::ZERO), |s| s.visible = false);
        model.add(None, hidden);
        let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
        assert_eq!(prepared.parts.len(), 3);
        assert!(prepared.any_hidden);
    }

    #[test]
    fn corners_moved_by_textures_keep_their_numbers() {
        let vertex = GpuVertex::new(Vec3::ZERO, [0.0; 2], Vec3::Y, Vec4::new(1.0, 0.0, 0.0, -1.0));
        assert_eq!(
            [0.0, 6.0, 32765.0].map(|number| vertex.numbered(number).normal[3]),
            [-1, -7, -32766]
        );
        assert_eq!(
            [-1.0, 32766.0, f32::NAN].map(|number| vertex.numbered(number).normal[3]),
            [-32767; 3]
        );

        let mut model = Model::default();
        let body = model.add(None, mesh("body", Vec3::ZERO));
        let mut person = mesh("person", Vec3::X);
        person.surface = Surface::Material("person".into());
        person.transform = Mat4::from_translation(Vec3::Y);
        let Kind::Mesh(geometry) = &person.kind else {
            panic!("a mesh")
        };
        let numbers = (0..geometry.vertices().len())
            .map(|number| Vec4::new(number as f32, 0.0, 0.0, 0.0))
            .collect();
        person.kind = Kind::Mesh(
            geometry
                .clone()
                .with_user_data(numbers)
                .expect("as many as corners"),
        );
        let person = model.add(Some(body), person);
        let prepared = PreparedModel::new(&model, &ModelMaterials::default(), &JOIN_ALL);
        assert!(prepared.moves);
        let part = prepared
            .parts
            .iter()
            .find(|part| part.submodel == Some(person.index() as u32));
        let part = part.expect("the frame of the person stays, the textures give places in it");
        let first = prepared.indices[part.first_index as usize] as usize;
        assert_eq!(prepared.vertices[first + 1].normal[3].abs(), 2);
    }

    #[test]
    fn corners_are_packed() {
        let vertex = GpuVertex::new(
            vec3(1.0, 2.0, 3.0),
            [0.5, 0.25],
            vec3(0.0, 0.0, 2.0),
            Vec4::new(0.0, 3.0, 0.0, -1.0),
        );
        assert_eq!(vertex.normal, [0, 0, 32767, -32767]);
        assert_eq!(vertex.tangent, [0, 127, 0, 0]);
        assert_eq!(size_of::<GpuVertex>(), 32);
    }
}
