// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.cpp, world/SleeperModels.cpp, world/Track.cpp in where the files are looked for
//! What the scenery lays along its tracks from files of its own: models along curves (`node … sweep … endsweep`), and the models of
//! sleepers and timbers and the profiles of rails [`rsz_track::look`] asks for. The triangles are made by `rsz-track`; here the files
//! are found, and the triangles get their materials.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use rayon::prelude::*;
use rsz_core::glam::{DVec3, Mat3};
use rsz_model::{LoadOptions, Model, Surface};
use rsz_render::mesh::MeshVertex;
use rsz_render::{MaterialId, PreparedModel, Resources};
use rsz_scenery::{Entry, Name};
use rsz_text::{Diagnostics, Files, Location, Severity};
use rsz_track::catenary::Detail;
use rsz_track::look::{Look, ModelPlaces};
use rsz_track::mesh::{RailProfile, Vertex};
use rsz_track::sweep::{SweepLook, Sweeps};
use rsz_vfs::Vfs;

use crate::content::materials::{MaterialSpec, Materials};
use crate::content::models::{material_folder, model_file};
use crate::stage::book::{Book, Use};
use crate::stage::line::laid::Square;

/// The profile of the rails of tracks which name none.
pub const USUAL: &str = "default";
/// Where the profiles of rails are.
const PROFILES: &str = "models/tory/railprofile_";
/// Where the skins given in a scenery are looked for.
const SKINS: &str = "textures/";
/// What stands between the folder of a model and the name of a material in it.
const BESIDE: char = '|';

/// The profile of a rail, as the original looks for it: `models/tory/railprofile_<name>.txt`.
pub fn profile(files: &Vfs, name: &str) -> Option<RailProfile> {
    let path = format!("{PROFILES}{}.txt", name.replace('\\', "/"));
    let bytes = files.find(&path)?.read_limited(1 << 20).ok()?;
    RailProfile::parse(&rsz_text::decode(&bytes))
}

/// The models and the profiles of rails laid along tracks, each read once, and had name their materials with the folder these are looked
/// for in.
#[derive(Debug, Default)]
pub struct Found {
    models: Mutex<HashMap<String, Option<Arc<Model>>>>,
    profiles: Mutex<HashMap<String, Option<RailProfile>>>,
}

fn lock<T>(known: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Found {
    /// The profile of a rail, as the original looks for it: see [`profile`].
    pub fn profile(&self, files: &Vfs, name: &str) -> Option<RailProfile> {
        if let Some(known) = lock(&self.profiles).get(name) {
            return known.clone();
        }
        let found = profile(files, name);
        lock(&self.profiles).insert(name.to_owned(), found.clone());
        found
    }

    /// The model of a name. One which isn't there is told of once.
    pub fn model(&self, files: &Vfs, name: &str, diagnostics: &Diagnostics) -> Option<Arc<Model>> {
        if let Some(known) = lock(&self.models).get(name) {
            return known.clone();
        }
        // two threads may read the same file at once, which does no harm
        let found = read_model(files, name, diagnostics).map(Arc::new);
        let before = lock(&self.models).insert(name.to_owned(), found.clone());
        if found.is_none() && before.is_none() {
            let message = format!("the model \"{name}\" laid along a track can't be read");
            diagnostics.report(Severity::Warning, Location::new(name, 0), message);
        }
        found
    }
}

fn read_model(files: &Vfs, name: &str, diagnostics: &Diagnostics) -> Option<Model> {
    let path = model_file(files, name)?;
    let files: &dyn Files = files;
    let mut model = Model::load(files, &path, &LoadOptions::scenery(), diagnostics).ok()?;
    let folder = material_folder(name);
    let ids: Vec<_> = model.iter().map(|(id, _)| id).collect();
    for id in ids {
        if let Surface::Material(name) = &mut model[id].surface {
            *name = format!("{folder}{BESIDE}{name}");
        }
    }
    Some(model)
}

/// The looks which are drawn alike have the same.
fn key(look: &SweepLook) -> String {
    match &look.surface {
        Surface::Colour => format!("{:?}", look.diffuse.to_array().map(f32::to_bits)),
        Surface::Material(name) => name.clone(),
        Surface::Skin(skin) => format!("{} {}", skin.index(), look.skin.as_deref().unwrap_or_default()),
    }
}

/// The material which covers a look, if its file is there.
pub fn spec_of(look: &SweepLook, materials: &Materials) -> Option<Arc<MaterialSpec>> {
    match &look.surface {
        Surface::Colour => None,
        Surface::Material(whole) => {
            let (folder, name) = whole.split_once(BESIDE).unwrap_or((SKINS, whole));
            materials.find(folder, name)
        }
        Surface::Skin(skin) => {
            let mut skins = materials.skins(SKINS, look.skin.as_deref()?);
            skins.get_mut(skin.index())?.take()
        }
    }
}

/// What covers a look, found on any thread: its file, and whether it is cut out of its texture.
#[derive(Clone, Debug)]
pub struct Cover {
    look: SweepLook,
    spec: Option<(Arc<MaterialSpec>, bool)>,
}

/// Finds the files of the materials of some looks, each once.
pub fn covers_of<'l>(looks: impl IntoIterator<Item = &'l SweepLook>, materials: &Materials) -> Vec<Cover> {
    let mut known: BTreeMap<String, &SweepLook> = BTreeMap::new();
    for look in looks {
        known.entry(key(look)).or_insert(look);
    }
    let cover = |look: &SweepLook| Cover {
        look: look.clone(),
        spec: spec_of(look, materials).map(|spec| {
            let has_holes = materials.has_holes(&spec);
            (spec, has_holes)
        }),
    };
    known.into_values().map(cover).collect()
}

/// The materials of what is laid. They are made on the thread of the card, and used on any.
#[derive(Clone, Debug)]
pub struct Covers {
    known: HashMap<String, MaterialId>,
    grey: MaterialId,
}

impl Covers {
    /// Makes those which were found.
    pub fn new(found: &[Cover], book: &mut Book, resources: &mut Resources, grey: MaterialId) -> Self {
        let mut made = |cover: &Cover| match &cover.spec {
            Some((spec, true)) => book.make(resources, spec, Use::CutOut),
            Some((spec, false)) => book.material(resources, spec),
            None if cover.look.surface == Surface::Colour => {
                book.colour(resources, cover.look.diffuse.to_array())
            }
            None => grey,
        };
        let known = found
            .iter()
            .map(|cover| (key(&cover.look), made(cover)))
            .collect();
        Self { known, grey }
    }

    /// Those of the sleepers and timbers of a look.
    pub fn of_beams(
        look: &Look,
        materials: &Materials,
        book: &mut Book,
        resources: &mut Resources,
        grey: MaterialId,
    ) -> Self {
        let found = covers_of(look.model_shapes().map(|shape| &shape.look), materials);
        Self::new(&found, book, resources, grey)
    }

    fn get(&self, look: &SweepLook) -> MaterialId {
        self.known.get(&key(look)).copied().unwrap_or(self.grey)
    }
}

/// Triangles of one look, against the origin of what they are part of.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    look: SweepLook,
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

/// Corners nearer to each other than this are one at a detail, metres: about a pixel where the detail begins. The origins of the squares
/// are whole metres, so that neighbours have the same cubes.
fn grain(detail: Detail) -> Option<f32> {
    match detail {
        Detail::Near => None,
        Detail::Middle => Some(0.0625),
        Detail::Far => Some(0.25),
    }
}

/// The same triangles with the corners in each cube of a side drawn together. What gets no area by that is left out, and so is what would
/// lie on another one.
fn coarser(vertices: &[MeshVertex], indices: &[u32], side: f32) -> (Vec<MeshVertex>, Vec<u32>) {
    let mut cubes: HashMap<[i32; 3], (u32, rsz_core::glam::Vec3)> = HashMap::new();
    let drawn: Vec<(u32, rsz_core::glam::Vec3)> = (vertices.iter())
        .map(|vertex| {
            let next = cubes.len() as u32;
            let cube = (vertex.position / side).floor().as_ivec3().to_array();
            *cubes.entry(cube).or_insert((next, vertex.position))
        })
        .collect();
    let mut there = std::collections::HashSet::new();
    let mut moved: HashMap<[u32; 6], u32> = HashMap::new();
    let (mut corners, mut triangles) = (Vec::new(), Vec::new());
    for three in indices.as_chunks::<3>().0 {
        let Some([a, b, c]) = three
            .iter()
            .map(|index| Some(drawn.get(*index as usize)?.0))
            .collect::<Option<Vec<u32>>>()
            .and_then(|own| <[u32; 3]>::try_from(own).ok())
        else {
            continue;
        };
        // the same corners the same way round, from whichever they begin
        let first = a.min(b).min(c);
        let turned = match first {
            _ if first == a => [a, b, c],
            _ if first == b => [b, c, a],
            _ => [c, a, b],
        };
        if a == b || b == c || c == a || !there.insert(turned) {
            continue;
        }
        for index in three {
            let (cube, position) = drawn[*index as usize];
            let vertex = MeshVertex {
                position,
                ..vertices[*index as usize]
            };
            let [x, y, z] = vertex.normal.to_array();
            let key = [x, y, z, vertex.uv.x, vertex.uv.y].map(f32::to_bits);
            let key = [cube, key[0], key[1], key[2], key[3], key[4]];
            triangles.push(*moved.entry(key).or_insert_with(|| {
                corners.push(vertex);
                corners.len() as u32 - 1
            }));
        }
    }
    (corners, triangles)
}

/// All that is laid along curves in a square.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swept {
    /// What it is counted from: whole metres.
    pub origin: DVec3,
    pieces: Vec<Piece>,
}

impl Swept {
    fn add(&mut self, look: &SweepLook, vertices: &[Vertex], indices: &[u32], origin: DVec3) {
        let by = (origin - self.origin).as_vec3();
        let piece = match self.pieces.iter().position(|piece| piece.look == *look) {
            Some(index) => &mut self.pieces[index],
            None => {
                self.pieces.push(Piece {
                    look: look.clone(),
                    vertices: Vec::new(),
                    indices: Vec::new(),
                });
                let last = self.pieces.len() - 1;
                &mut self.pieces[last]
            }
        };
        let first = piece.vertices.len() as u32;
        piece.vertices.extend(vertices.iter().map(|vertex| MeshVertex {
            position: vertex.position + by,
            normal: vertex.normal,
            uv: vertex.uv,
        }));
        piece.indices.extend(indices.iter().map(|corner| first + corner));
    }

    /// What it is covered with.
    pub fn looks(&self) -> impl Iterator<Item = &SweepLook> {
        self.pieces.iter().map(|piece| &piece.look)
    }

    /// The box around it, in the world.
    pub fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let corners = self.pieces.iter().flat_map(|piece| &piece.vertices);
        let ends = corners.map(|vertex| (vertex.position, vertex.position));
        let (low, high) = ends.reduce(|(low, high), (own, _)| (low.min(own), high.max(own)))?;
        Some((self.origin + low.as_dvec3(), self.origin + high.as_dvec3()))
    }

    /// Calls `visit` with the cover and the corners of every triangle which may reach into a box seen from above, for who walks on them.
    pub fn triangles_near(&self, low: DVec3, high: DVec3, mut visit: impl FnMut(&SweepLook, [DVec3; 3])) {
        let is_apart = |(least, most): (DVec3, DVec3)| {
            most.x < low.x || least.x > high.x || most.z < low.z || least.z > high.z
        };
        if self.bounds().is_none_or(is_apart) {
            return;
        }
        for piece in &self.pieces {
            for corners in piece.indices.as_chunks::<3>().0 {
                let corners = corners.map(|corner| {
                    let vertex = piece.vertices.get(corner as usize);
                    self.origin + vertex.map_or(DVec3::NAN, |vertex| vertex.position.as_dvec3())
                });
                let [a, b, c] = corners;
                if !is_apart((a.min(b).min(c), a.max(b).max(c))) {
                    visit(&piece.look, corners);
                }
            }
        }
    }

    /// How many triangles it has at a detail.
    pub fn triangles(&self, detail: Detail) -> usize {
        let of = |piece: &Piece| match grain(detail) {
            None => piece.indices.len() / 3,
            Some(side) => coarser(&piece.vertices, &piece.indices, side).1.len() / 3,
        };
        self.pieces.iter().map(of).sum()
    }

    /// Makes it for the card: one mesh for each look.
    pub fn model(&self, covers: &Covers, detail: Detail) -> PreparedModel {
        let mut model = PreparedModel::default();
        for piece in &self.pieces {
            let cover = covers.get(&piece.look);
            match grain(detail) {
                None => model.add_mesh(&piece.vertices, &piece.indices, cover),
                Some(side) => {
                    let (vertices, indices) = coarser(&piece.vertices, &piece.indices, side);
                    if indices.is_empty() {
                        continue;
                    }
                    model.add_mesh(&vertices, &indices, cover)
                }
            };
        }
        model
    }
}

/// What a scenery lays along curves, by the squares it is in. Nothing is read when there is none.
pub fn swept(
    files: &Vfs,
    entries: &[Entry],
    raise_cant: bool,
    diagnostics: &Diagnostics,
) -> BTreeMap<Square, Swept> {
    let mut squares: BTreeMap<Square, Swept> = BTreeMap::new();
    let sweeps = Sweeps::read(entries, raise_cant, diagnostics);
    if sweeps.is_empty() {
        return squares;
    }
    // they are read here alone, and go when all is made
    let found = Found::default();
    let find = |name: &str| found.model(files, name, diagnostics);
    let made: Vec<Vec<_>> = (sweeps.all.par_iter())
        .map(|sweep| {
            let shapes = sweep.shapes(&find, files, diagnostics);
            let cut = shapes
                .into_iter()
                .map(|shape| (shape.chunks(Square::SIDE), shape.look));
            cut.collect()
        })
        .collect();
    for (chunks, look) in made.into_iter().flatten() {
        for chunk in chunks {
            // the square a chunk was cut for is that of the middle of each of its triangles
            let Some(first) = chunk.indices.first_chunk::<3>() else {
                continue;
            };
            let corners = first.map(|index| chunk.vertices[index as usize].position.as_dvec3());
            let middle = chunk.origin + corners.iter().sum::<DVec3>() / 3.0;
            let square = squares.entry(Square::of(middle)).or_insert_with(|| Swept {
                origin: chunk.origin,
                pieces: Vec::new(),
            });
            square.add(&look, &chunk.vertices, &chunk.indices, chunk.origin);
        }
    }
    squares
}

/// The profiles of the rails of some tracks by their names, and the usual one.
pub fn profiles<'n>(
    files: &Vfs,
    found: &Found,
    names: impl IntoIterator<Item = &'n Name>,
) -> HashMap<Name, RailProfile> {
    let names = names.into_iter().cloned().chain([Name::from(USUAL)]);
    names
        .filter_map(|name| {
            let profile = found.profile(files, &name)?;
            Some((name, profile))
        })
        .collect()
}

/// Adds the sleepers and timbers of a chunk of the track to a model, each look in one mesh.
pub fn add_beams(model: &mut PreparedModel, beams: &[ModelPlaces], covers: &Covers) {
    let mut meshes: BTreeMap<MaterialId, (Vec<MeshVertex>, Vec<u32>)> = BTreeMap::new();
    for places in beams {
        let mesh = &places.shape.mesh;
        let (vertices, indices) = meshes.entry(covers.get(&places.shape.look)).or_default();
        for at in &*places.at {
            // stretched along the beam, so that the normals turn otherwise
            let turned = Mat3::from_mat4(*at).inverse().transpose();
            let turned = if turned.is_finite() {
                turned
            } else {
                Mat3::IDENTITY
            };
            let first = vertices.len() as u32;
            vertices.extend(mesh.vertices.iter().map(|vertex| MeshVertex {
                position: at.transform_point3(vertex.position),
                normal: (turned * vertex.normal).normalize_or(vertex.normal),
                uv: vertex.uv,
            }));
            indices.extend(mesh.indices.iter().map(|corner| first + corner));
        }
    }
    for (material, (vertices, indices)) in meshes {
        model.add_mesh(&vertices, &indices, material);
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::{Vec2, Vec3};
    use rsz_vfs::{Layer, LayerSource};

    use super::*;

    fn look(name: &str) -> SweepLook {
        SweepLook {
            surface: Surface::Material(name.into()),
            skin: None,
            ambient: Vec3::ONE,
            diffuse: Vec3::ONE,
            specular: Vec3::ZERO,
        }
    }

    #[test]
    fn what_looks_alike_is_one_mesh_in_its_square() {
        let corners = [Vec3::ZERO, Vec3::X, Vec3::Z].map(|position| Vertex {
            position,
            normal: Vec3::Y,
            uv: Vec2::ZERO,
        });
        let mut square = Swept {
            origin: DVec3::new(1000.0, 0.0, 0.0),
            pieces: Vec::new(),
        };
        square.add(&look("brick"), &corners, &[0, 1, 2], DVec3::new(1010.0, 0.0, 0.0));
        square.add(&look("stone"), &corners, &[0, 1, 2], DVec3::new(1000.0, 0.0, 0.0));
        square.add(&look("brick"), &corners, &[0, 1, 2], DVec3::new(1020.0, 2.0, 0.0));
        assert_eq!(square.looks().count(), 2);
        let ends = (DVec3::new(1000.0, 0.0, 0.0), DVec3::new(1021.0, 2.0, 1.0));
        assert_eq!(square.bounds(), Some(ends));
        let brick = &square.pieces[0];
        assert_eq!(brick.indices, [0, 1, 2, 3, 4, 5]);
        assert_eq!(brick.vertices[0].position, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(brick.vertices[3].position, Vec3::new(20.0, 2.0, 0.0));
        assert_eq!(brick.vertices[0].uv, Vec2::ZERO);
    }

    #[test]
    fn files_are_looked_for_where_the_original_has_them() {
        let folder = tempfile::tempdir().expect("a folder");
        let tracks = folder.path().join("models/tory");
        std::fs::create_dir_all(&tracks).expect("a folder in it");
        let rail = "0.1 -0.15 1 0 0\n0.05 0 0 1 0\n0 0 0 1 0\n0 -0.15 -1 0 0\n";
        std::fs::write(tracks.join("railprofile_mine.txt"), format!("{rail}{rail}")).expect("a file");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("a layer");
        let files = Vfs::new(vec![layer.into()]).expect("one layer");
        let found = profile(&files, "mine").expect("the profile");
        assert!((found.height() - 0.15).abs() < 1e-6);
        assert!(profile(&files, "other").is_none());
        // a model which isn't there is told of once
        let diagnostics = Diagnostics::default();
        let models = Found::default();
        let find = || models.model(&files, "lost/sleeper", &diagnostics);
        assert!(find().is_none() && find().is_none());
        assert_eq!(diagnostics.len(), 1);
        // and a scenery without anything of the kind costs nothing
        assert!(swept(&files, &[], true, &diagnostics).is_empty());
        let known = profiles(&files, &models, [&Name::from("mine"), &Name::from("other")]);
        assert_eq!(known.keys().map(|name| &**name).collect::<Vec<_>>(), ["mine"]);
    }

    #[test]
    fn from_afar_small_things_go_and_walls_stay() {
        let corner = |x: f32, y: f32, z: f32| MeshVertex {
            position: Vec3::new(x, y, z),
            normal: Vec3::Y,
            uv: Vec2::new(x, z),
        };
        // a wall of 10 m with a thin back, a rail of 2 cm on it, and its front once more
        let vertices = [
            corner(0.1, 0.1, 0.1),
            corner(10.1, 0.1, 0.1),
            corner(0.1, 3.1, 0.1),
            corner(0.12, 0.1, 0.12),
            corner(10.12, 0.1, 0.12),
            corner(0.12, 3.1, 0.12),
            corner(5.10, 3.1, 0.1),
            corner(5.12, 3.1, 0.1),
            corner(5.10, 3.12, 0.1),
        ];
        let indices = [0, 1, 2, 3, 5, 4, 6, 7, 8, 4, 5, 3, 1, 2, 0];
        let (kept, triangles) = coarser(&vertices, &indices, 0.25);
        // the front once, the back which goes the other way round once
        assert_eq!(triangles.len(), 6);
        let at = |n: usize| kept[triangles[n] as usize].position;
        assert_eq!([at(0), at(1), at(2)], [0, 1, 2].map(|n| vertices[n].position));
        assert_eq!([at(3), at(4), at(5)], [0, 2, 1].map(|n| vertices[n].position));
        // what lies apart farther than the cubes are wide stays as it is
        let (kept, triangles) = coarser(&vertices[..3], &[0, 1, 2], 0.0625);
        assert_eq!(
            (kept.as_slice(), triangles.as_slice()),
            (&vertices[..3], &[0, 1, 2][..])
        );
        // and what has no triangle there is nothing
        assert!(coarser(&vertices[6..], &[0, 1, 2], 0.25).1.is_empty());
        assert!(coarser(&vertices[..3], &[0, 1, 9], 0.25).1.is_empty());
    }
}
