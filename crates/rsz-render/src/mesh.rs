// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/scenewalk.cpp
//! A model made ready for the graphics card. This needs no card, so it can be done on any thread.

mod levels;

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use rsz_model::eu07m::{LightVertex, Rigged};
use rsz_model::{Animation, Kind, Model, Passes, Submodel, SubmodelId, Surface};

use crate::bending::Bending;
use crate::ids::MaterialId;
use crate::material::ModelMaterials;
pub use crate::mesh::levels::MeshLevel;
use crate::mesh::levels::Piece;
pub use crate::tint::Tint;
use crate::trees::{Swaying, Tree, packed};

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
    pub diffuse: Tint,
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
    /// Half of the sides of a box around it with the same middle.
    pub half: Vec3,
    /// The number of the skeleton it bends by.
    pub skeleton: Option<u32>,
    /// The group of its submodel ([`Model::variant_groups`]), where the looks of its material are told apart by it.
    pub variant: u32,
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
    /// The places of the vertices once more.
    pub(crate) places: Vec<[f32; 3]>,
    pub(crate) indices: Vec<u32>,
    pub(crate) parts: Vec<Part>,
    pub(crate) levels: levels::Levels,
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
    /// Of a generated tree: how it sways, and its levels.
    pub(crate) tree: Option<Box<Tree>>,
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

/// A corner with a colour of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColouredVertex {
    /// Metres.
    pub position: Vec3,
    /// Away from the surface.
    pub normal: Vec3,
    /// Linear, 0 to 1.
    pub colour: Vec3,
}

impl ColouredVertex {
    /// Red and green where the place in the texture is, blue as its root in the direction of the texture.
    fn packed(&self) -> GpuVertex {
        let colour = self.colour.clamp(Vec3::ZERO, Vec3::ONE);
        GpuVertex {
            tangent: [(colour.z.sqrt() * 127.0).round() as i8, 0, 0, 0],
            ..GpuVertex::new(self.position, [colour.x, colour.y], self.normal, Vec4::X)
        }
    }
}

/// Parts which may be drawn as one.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Likeness {
    anchor: Option<u32>,
    surface: PartSurface,
    passes: Passes,
    numbers: [u32; 8],
    variant: u32,
}

/// How the corners of a part of a generated tree go in the wind, and whether it is of leaves which have the shade of their tree.
#[derive(Default)]
struct Leaning {
    sways: Vec<Swaying>,
    shaded: bool,
}

impl Leaning {
    /// The corners of a mesh follow. One which says nothing of them stands still.
    fn add(&mut self, geometry: &rsz_model::Geometry) {
        let own = geometry.user_data();
        let of = |corner: usize| own.get(corner).copied().unwrap_or(Vec4::ZERO);
        self.sways
            .extend((0..geometry.vertices().len()).map(|corner| packed(of(corner))));
        self.shaded |= own.iter().any(|data| rsz_trees::tree_leaf(true, *data));
    }
}

/// What is put together: the part, its vertices and indices, how a tree leans, and what its simplified levels are made of.
type Joined<'a> = (Part, Vec<GpuVertex>, Vec<u32>, Leaning, Vec<Piece<'a>>);

impl PreparedModel {
    /// Makes a model ready. A name of a material which is not in `materials` leaves its submodels with their plain colour.
    pub fn new(model: &Model, materials: &ModelMaterials, options: &PrepareOptions<'_>) -> Self {
        Self::make(model, None, materials, options, false)
    }

    /// The same for a tree of `rsz-trees`, whose `user_data` tell how each corner goes in the wind. Its materials are to be made with
    /// [`MaterialDesc::on_generated_tree`](crate::material::MaterialDesc::on_generated_tree). Nothing in it moves in any other way.
    pub fn tree(model: &Model, materials: &ModelMaterials) -> Self {
        let options = PrepareOptions {
            join: Some(&|_, _| false),
        };
        Self::make(model, None, materials, &options, true)
    }

    /// The same for a model with bones: its meshes bend by the transforms of their bones in [`Instance::pose`], which a rig gives with
    /// `Animator::apply` and `Model::pose`.
    ///
    /// [`Instance::pose`]: crate::frame::Instance::pose
    pub fn rigged(rigged: &Rigged, materials: &ModelMaterials, options: &PrepareOptions<'_>) -> Self {
        Self::make(&rigged.model, Some(rigged), materials, options, false)
    }

    fn make(
        model: &Model,
        rigged: Option<&Rigged>,
        materials: &ModelMaterials,
        options: &PrepareOptions<'_>,
        is_tree: bool,
    ) -> Self {
        let mut prepared = Self {
            tree: is_tree.then(|| Box::new(Tree::of(model))),
            ..Self::default()
        };
        // corners which belong to lamps are parted at the end, so that the numbers of the submodels stay
        let mut of_lamps: Vec<(usize, &[LightVertex], usize)> = Vec::new();
        let rest = model.rest_transforms();
        // the same look for a thing as a whole, another one for the next. Parts of skins stay together, for all of them are of one
        let groups = if materials.varied.is_empty() {
            Vec::new()
        } else {
            model.variant_groups()
        };
        // the ranges of distance of a submodel hold for all under it
        let mut ranges: Vec<(f32, f32)> = Vec::with_capacity(model.len());
        // the submodel each one moves with: itself, or the nearest one above it which can move; `None` is the model
        let mut anchors: Vec<Option<u32>> = Vec::with_capacity(model.len());
        let mut joined: HashMap<Likeness, Joined<'_>> = HashMap::new();
        let mut order: Vec<Likeness> = Vec::new();
        // a tree keeps the levels it was made with: a simplified one would lose its leaves
        let simplified = !is_tree && model.is_simplified();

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
                !is_tree
                    && matches!(submodel.surface, Surface::Material(_) | Surface::Skin(_))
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
                    let mut part = part_of(submodel, index, range, materials, anchor);
                    if matches!(part.surface, PartSurface::Material(material) if materials.varied.contains(&material))
                    {
                        part.variant = groups.get(id.index()).copied().unwrap_or(0);
                    }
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
                        let (_, vertices, indices, leaning, pieces) =
                            joined.entry(likeness.clone()).or_insert_with(|| {
                                order.push(likeness);
                                (part, Vec::new(), Vec::new(), Leaning::default(), Vec::new())
                            });
                        if is_tree {
                            leaning.add(geometry);
                        }
                        let base = vertices.len() as u32;
                        if simplified {
                            pieces.push(Piece {
                                geometry,
                                base,
                                place: from_anchor,
                            });
                        }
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
                        if simplified && skin.is_none() && lamps.is_none() {
                            prepared.push_levels(&[Piece {
                                geometry,
                                base: first as u32,
                                place: Mat4::IDENTITY,
                            }]);
                        }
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
            if let Some((part, vertices, indices, leaning, mut pieces)) = joined.remove(&likeness) {
                let first = prepared.vertices.len() as u32;
                prepared.push(part, &vertices, &indices);
                pieces.iter_mut().for_each(|piece| piece.base += first);
                prepared.push_levels(&pieces);
                if let Some(tree) = &mut prepared.tree {
                    tree.sways.extend(leaning.sways);
                    tree.shaded.push(leaning.shaded);
                }
            }
        }
        for (part, corners, first) in of_lamps {
            prepared.part_lamps(part, corners, first);
        }
        if let Some(tree) = &mut prepared.tree {
            tree.measure(&prepared.parts);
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
        self.add_part(&packed, &indices, material);
        self
    }

    fn add_part(&mut self, packed: &[GpuVertex], indices: &[u32], material: MaterialId) {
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
            diffuse: Tint::new(Vec3::ONE),
            specular: 0.0,
            self_illumination: 0.0,
            light_level: 0.0,
            nearest: 0.0,
            farthest: f32::INFINITY,
            centre: Vec3::ZERO,
            radius: 0.0,
            half: Vec3::ZERO,
            skeleton: None,
            variant: 0,
        };
        self.push(part, packed, indices);
        self.surround();
    }

    /// Adds triangles made in code with a colour at each corner, fixed to the model, for a material with
    /// [`Features::CORNER_COLOURS`](crate::material::Features::CORNER_COLOURS). Indices past the end are left out with their triangles.
    pub fn add_coloured(
        &mut self,
        vertices: &[ColouredVertex],
        indices: &[u32],
        material: MaterialId,
    ) -> &mut Self {
        let packed: Vec<GpuVertex> = vertices.iter().map(ColouredVertex::packed).collect();
        self.add_packed(&packed, indices, material);
        self
    }

    /// The same for a figure whose corners textures will move: each keeps its number. Its material comes with [`PreparedModel::cover`].
    pub(crate) fn add_figure(&mut self, mesh: &rsz_wildlife::figure::Mesh) {
        let packed: Vec<GpuVertex> = mesh
            .vertices
            .iter()
            .enumerate()
            .map(|(number, corner)| {
                ColouredVertex {
                    position: corner.position.into(),
                    normal: corner.normal.into(),
                    colour: corner.color.into(),
                }
                .packed()
                .numbered(number as f32)
            })
            .collect();
        let indices: Vec<u32> = mesh.indices.iter().map(|index| u32::from(*index)).collect();
        self.add_packed(&packed, &indices, MaterialId(0));
        self.moves = true;
    }

    /// Covers all that is made in code with a material.
    pub(crate) fn cover(&mut self, material: MaterialId) {
        for part in &mut self.parts {
            part.surface = PartSurface::Material(material);
        }
    }

    fn add_packed(&mut self, packed: &[GpuVertex], indices: &[u32], material: MaterialId) {
        let indices: Vec<u32> = indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|three| three.iter().all(|index| (*index as usize) < packed.len()))
            .flatten()
            .copied()
            .collect();
        self.add_part(packed, &indices, material);
    }

    fn push(&mut self, mut part: Part, vertices: &[GpuVertex], indices: &[u32]) {
        let base = self.vertices.len() as u32;
        part.first_index = self.indices.len() as u32;
        part.index_count = indices.len() as u32;
        let positions = || vertices.iter().map(|vertex| Vec3::from_array(vertex.position));
        if let Some(bounds) = rsz_model::Aabb::around(positions()) {
            part.centre = bounds.centre();
            part.half = bounds.size() * 0.5;
            part.radius = positions()
                .map(|p| p.distance_squared(part.centre))
                .fold(0.0, f32::max)
                .sqrt();
        }
        self.vertices.extend_from_slice(vertices);
        self.places.extend(vertices.iter().map(|vertex| vertex.position));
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
        let lists = [
            size_of_val(self.vertices.as_slice()),
            size_of_val(self.places.as_slice()),
            size_of_val(self.indices.as_slice()),
        ];
        let sways = self
            .tree
            .as_ref()
            .map_or(0, |tree| size_of_val(tree.sways.as_slice()));
        (lists.iter().sum::<usize>() + sways) as u64 + self.bending.bytes()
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
        diffuse: Tint::new(submodel.diffuse),
        specular: submodel.specular.max_element(),
        self_illumination: submodel.self_illumination,
        light_level: submodel.light_level,
        nearest: range.0,
        farthest: range.1,
        centre: Vec3::ZERO,
        radius: 0.0,
        half: Vec3::ZERO,
        skeleton: None,
        variant: 0,
    }
}

fn likeness(part: &Part) -> Likeness {
    let numbers = [
        part.diffuse.authored.x,
        part.diffuse.authored.y,
        part.diffuse.authored.z,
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
        variant: part.variant,
    }
}

#[cfg(test)]
mod tests;
