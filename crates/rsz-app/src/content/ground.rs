// SPDX-License-Identifier: MPL-2.0
//! The triangles written into a scenery, packed. A large scenery has forty million of them, four gigabytes as they are read. Here
//! equal corners are kept once, in 24 bytes, and what is over a limit of memory goes to a file which is gone with the program.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;
use rsz_core::glam::{DVec3, Vec2, Vec3};
use rsz_render::mesh::MeshVertex;
use rsz_scenery::cache::StoredScenery;
use rsz_scenery::heightmap::Heightmap;
use rsz_scenery::{CELL, Name, Surface, Triangles};

use crate::content::heights::Heights;

/// A square of a kilometre, by its number to the west and to the north.
pub type Square = (i32, i32);

/// The square a place is in.
pub fn square_of(place: DVec3) -> Square {
    ((place.x / CELL).floor() as i32, (place.z / CELL).floor() as i32)
}

/// Squares unpacked at a time for who looks for the ground under something.
const OPEN: usize = 9;
/// Vertices packed at a time, on all processors.
const BATCH: usize = 1_000_000;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Pod, Zeroable)]
struct Packed {
    /// The bits of the place, the normal in two numbers, the bits of the place in the texture.
    position: [u32; 3],
    normal: [i16; 2],
    uv: [u32; 2],
}

/// A unit vector as a point of an octahedron laid flat.
fn pack_normal(normal: Vec3) -> [i16; 2] {
    let sum = normal.abs().element_sum();
    if !sum.is_finite() || sum < 1e-12 {
        return pack_normal(Vec3::Y);
    }
    let n = normal / sum;
    let flat = if n.y >= 0.0 {
        Vec2::new(n.x, n.z)
    } else {
        let sign = |value: f32| if value >= 0.0 { 1.0 } else { -1.0 };
        Vec2::new((1.0 - n.z.abs()) * sign(n.x), (1.0 - n.x.abs()) * sign(n.z))
    };
    [flat.x, flat.y].map(|value| (value.clamp(-1.0, 1.0) * 32767.0).round() as i16)
}

fn unpack_normal(packed: [i16; 2]) -> Vec3 {
    let [x, z] = packed.map(|value| f32::from(value) / 32767.0);
    let y = 1.0 - x.abs() - z.abs();
    let under = (-y).max(0.0);
    let away = |value: f32| {
        if value >= 0.0 {
            value - under
        } else {
            value + under
        }
    };
    Vec3::new(away(x), y, away(z)).normalize_or(Vec3::Y)
}

/// How triangles of the ground look, and from where they are seen.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundSurface {
    /// The material, as the scenery names it.
    pub material: Option<Name>,
    /// Its colour without one, 0 to 1.
    pub colour: [f32; 3],
    /// Metres it isn't seen nearer than.
    pub nearest: f32,
    /// Metres it isn't seen farther than; infinite for no limit.
    pub farthest: f32,
}

impl GroundSurface {
    fn of(surface: &Surface) -> Self {
        Self {
            material: surface.material.clone(),
            colour: surface.diffuse,
            nearest: surface.range_min.max(0.0),
            farthest: surface.range_max.unwrap_or(f32::INFINITY),
        }
    }
}

#[derive(Clone, Debug)]
enum Place {
    Memory(Arc<[u8]>),
    Disk(u64),
}

/// Triangles of one surface in a square.
#[derive(Clone, Debug)]
struct Blob {
    surface: u32,
    origin: DVec3,
    vertices: u32,
    indices: u32,
    place: Place,
}

/// Triangles of one surface, unpacked.
#[derive(Clone, Debug)]
pub struct GroundMesh {
    /// The number of the surface in [`GroundStore::surfaces`].
    pub surface: u32,
    /// What the places are counted from.
    pub origin: DVec3,
    /// The corners.
    pub vertices: Vec<MeshVertex>,
    /// Three for each triangle.
    pub indices: Vec<u32>,
}

/// All triangles of a scenery.
#[derive(Default)]
pub struct GroundStore {
    /// How they look.
    pub surfaces: Vec<GroundSurface>,
    squares: BTreeMap<Square, Vec<Blob>>,
    triangles: u64,
    memory: usize,
    file: Option<File>,
    on_disk: u64,
    open: Mutex<VecDeque<(Square, Arc<Vec<GroundMesh>>)>>,
    /// The ground which is given as heights.
    heights: Vec<Heights>,
    /// The squares there is any of it in.
    high: BTreeSet<Square>,
    /// The triangles which stay in the cache of the scenery.
    stored: Option<Stored>,
}

struct Stored {
    scenery: Arc<StoredScenery>,
    /// The number of the surface of each of its looks.
    surfaces: HashMap<SurfaceKey, u32>,
    squares: BTreeSet<Square>,
}

struct Raw {
    surface: u32,
    origin: DVec3,
    vertices: u32,
    indices: u32,
    bytes: Vec<u8>,
}

fn pack(surface: u32, triangles: &Triangles) -> Raw {
    let mut known: HashMap<Packed, u16> = HashMap::with_capacity(triangles.vertices.len() / 3);
    let mut corners: Vec<Packed> = Vec::with_capacity(triangles.vertices.len() / 3);
    let mut indices: Vec<u16> = Vec::with_capacity(triangles.vertices.len());
    for triangle in triangles.vertices.as_chunks::<3>().0 {
        if !triangle.iter().all(|corner| {
            corner
                .position
                .iter()
                .chain(&corner.uv)
                .all(|value| value.is_finite())
        }) {
            continue;
        }
        let numbers = triangle.map(|corner| {
            let packed = Packed {
                position: corner.position.map(f32::to_bits),
                normal: pack_normal(corner.normal.into()),
                uv: corner.uv.map(f32::to_bits),
            };
            *known.entry(packed).or_insert_with(|| {
                corners.push(packed);
                // a chunk has fewer vertices than 65 536
                (corners.len() - 1) as u16
            })
        });
        if numbers[0] != numbers[1] && numbers[1] != numbers[2] && numbers[0] != numbers[2] {
            indices.extend(numbers);
        }
    }
    let mut bytes = Vec::with_capacity(corners.len() * size_of::<Packed>() + indices.len() * 2);
    bytes.extend_from_slice(bytemuck::cast_slice(&corners));
    bytes.extend_from_slice(bytemuck::cast_slice(&indices));
    Raw {
        surface,
        origin: triangles.origin,
        vertices: corners.len() as u32,
        indices: indices.len() as u32,
        bytes,
    }
}

fn unpack(blob: &Blob, bytes: &[u8]) -> GroundMesh {
    let middle = blob.vertices as usize * size_of::<Packed>();
    let (corners, indices) = bytes.split_at_checked(middle).unwrap_or((&[], &[]));
    let vertices = corners
        .as_chunks::<{ size_of::<Packed>() }>()
        .0
        .iter()
        .map(|bytes| {
            let packed: Packed = bytemuck::pod_read_unaligned(bytes);
            MeshVertex {
                position: packed.position.map(f32::from_bits).into(),
                normal: unpack_normal(packed.normal),
                uv: packed.uv.map(f32::from_bits).into(),
            }
        });
    GroundMesh {
        surface: blob.surface,
        origin: blob.origin,
        vertices: vertices.collect(),
        indices: indices
            .as_chunks::<2>()
            .0
            .iter()
            .map(|bytes| u32::from(u16::from_le_bytes(*bytes)))
            .collect(),
    }
}

/// A file which the system deletes when the program ends, however it ends.
fn passing_file(folder: &Path) -> io::Result<File> {
    let path = folder.join(format!("ground-{}.tmp", std::process::id()));
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
        options.custom_flags(FILE_FLAG_DELETE_ON_CLOSE);
    }
    let file = options.open(&path)?;
    #[cfg(unix)]
    std::fs::remove_file(&path)?;
    Ok(file)
}

fn read_at(file: &File, offset: u64, bytes: &mut [u8]) -> io::Result<()> {
    let mut done = 0;
    while done < bytes.len() {
        #[cfg(windows)]
        let count = std::os::windows::fs::FileExt::seek_read(file, &mut bytes[done..], offset + done as u64)?;
        #[cfg(unix)]
        let count = std::os::unix::fs::FileExt::read_at(file, &mut bytes[done..], offset + done as u64)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        done += count;
    }
    Ok(())
}

/// What tells surfaces apart.
type SurfaceKey = (Option<Name>, [u32; 5]);

fn key_of(surface: &GroundSurface) -> SurfaceKey {
    // the colour only matters without a material
    let colour = if surface.material.is_some() {
        [0; 3]
    } else {
        surface.colour.map(f32::to_bits)
    };
    let [r, g, b] = colour;
    let ranges = [surface.nearest, surface.farthest].map(f32::to_bits);
    (surface.material.clone(), [r, g, b, ranges[0], ranges[1]])
}

/// Takes the triangles as they are read.
pub struct GroundBuilder {
    store: GroundStore,
    /// The surfaces with the same look and ranges, by their numbers.
    numbers: HashMap<SurfaceKey, u32>,
    waiting: Vec<(u32, Triangles)>,
    waiting_vertices: usize,
    limit: usize,
    folder: Option<std::path::PathBuf>,
}

impl GroundBuilder {
    /// Keeps up to `limit` bytes in memory and the rest in a file in `folder`, if there is one.
    pub fn new(limit: usize, folder: Option<&Path>) -> Self {
        Self {
            store: GroundStore::default(),
            numbers: HashMap::new(),
            waiting: Vec::new(),
            waiting_vertices: 0,
            limit,
            folder: folder.map(Path::to_owned),
        }
    }

    /// For a ground whose triangles stay in the cache of the scenery. What is added is kept in memory.
    pub fn stored(scenery: Arc<StoredScenery>) -> Self {
        let mut builder = Self::new(usize::MAX, None);
        for surface in scenery.surfaces() {
            builder.number(GroundSurface::of(surface));
        }
        builder.store.triangles = scenery.summary().triangles;
        builder.store.stored = Some(Stored {
            surfaces: builder.numbers.clone(),
            squares: scenery.squares().map(|(square, _)| square).collect(),
            scenery,
        });
        builder
    }

    /// The number of a surface, a new one for a new surface.
    fn number(&mut self, surface: GroundSurface) -> u32 {
        let surfaces = &mut self.store.surfaces;
        *self.numbers.entry(key_of(&surface)).or_insert_with(|| {
            surfaces.push(surface);
            surfaces.len() as u32 - 1
        })
    }

    /// Adds triangles.
    pub fn add(&mut self, triangles: Triangles) {
        let number = self.number(GroundSurface::of(&triangles.surface));
        self.waiting_vertices += triangles.vertices.len();
        self.waiting.push((number, triangles));
        if self.waiting_vertices >= BATCH {
            self.pack();
        }
    }

    fn pack(&mut self) {
        let waiting = std::mem::take(&mut self.waiting);
        self.waiting_vertices = 0;
        let packed: Vec<Raw> = waiting
            .into_par_iter()
            .map(|(surface, triangles)| pack(surface, &triangles))
            .collect();
        for raw in packed {
            if raw.indices > 0 {
                self.store.keep(raw, self.limit, self.folder.as_deref());
            }
        }
    }

    /// All of it.
    pub fn finish(mut self) -> GroundStore {
        self.pack();
        self.store
    }
}

impl GroundStore {
    fn keep(&mut self, raw: Raw, limit: usize, folder: Option<&Path>) {
        self.triangles += u64::from(raw.indices / 3);
        let place = self.spill(&raw.bytes, limit, folder).unwrap_or_else(|| {
            self.memory += raw.bytes.len();
            Place::Memory(raw.bytes.into())
        });
        self.squares.entry(square_of(raw.origin)).or_default().push(Blob {
            surface: raw.surface,
            origin: raw.origin,
            vertices: raw.vertices,
            indices: raw.indices,
            place,
        });
    }

    /// Writes to the file when the memory is full. Nothing when it isn't, or the disk fails.
    fn spill(&mut self, bytes: &[u8], limit: usize, folder: Option<&Path>) -> Option<Place> {
        if self.memory + bytes.len() <= limit {
            return None;
        }
        let folder = folder?;
        if self.file.is_none() {
            match passing_file(folder) {
                Ok(file) => self.file = Some(file),
                Err(error) => {
                    tracing::warn!(%error, "the ground stays in memory, no file can be made for it");
                    return None;
                }
            }
        }
        let offset = self.on_disk;
        let file = self.file.as_mut()?;
        if let Err(error) = file.write_all(bytes) {
            tracing::warn!(%error, "the ground can't be written to the disk");
            // what is written after a part of a piece would be in the wrong place
            io::Seek::seek(file, io::SeekFrom::Start(offset)).ok()?;
            return None;
        }
        self.on_disk += bytes.len() as u64;
        Some(Place::Disk(offset))
    }

    /// How many triangles there are.
    pub fn triangles(&self) -> u64 {
        self.triangles
    }

    /// Bytes in memory and on the disk.
    pub fn bytes(&self) -> (usize, u64) {
        (self.memory, self.on_disk)
    }

    /// The squares there is something in.
    pub fn squares(&self) -> impl Iterator<Item = Square> {
        let stored = self.stored.iter().flat_map(|stored| &stored.squares);
        let all: BTreeSet<Square> = (self.squares.keys())
            .chain(&self.high)
            .chain(stored)
            .copied()
            .collect();
        all.into_iter()
    }

    /// The triangles of a square which stay in the cache.
    fn read_stored(&self, square: Square) -> Vec<GroundMesh> {
        let Some(stored) = self.stored.as_ref().filter(|own| own.squares.contains(&square)) else {
            return Vec::new();
        };
        let shapes = stored.scenery.read_square(square).unwrap_or_else(|error| {
            tracing::error!("the ground can't be read back: {error}");
            Default::default()
        });
        let mesh = |triangles: &Triangles| {
            let surface = *stored
                .surfaces
                .get(&key_of(&GroundSurface::of(&triangles.surface)))?;
            let raw = pack(surface, triangles);
            let blob = Blob {
                surface,
                origin: raw.origin,
                vertices: raw.vertices,
                indices: raw.indices,
                place: Place::Disk(0),
            };
            (raw.indices > 0).then(|| unpack(&blob, &raw.bytes))
        };
        shapes.triangles.iter().filter_map(mesh).collect()
    }

    /// Adds ground which is given as heights.
    pub fn add_heights(&mut self, map: Heightmap) {
        let heights = Heights::new(map, &mut self.surfaces);
        self.high.extend(heights.squares());
        self.heights.push(heights);
    }

    /// The squares which have finer ground for those nearby.
    pub fn fine_squares(&self) -> impl Iterator<Item = Square> {
        self.high.iter().copied()
    }

    /// The finer ground of a square, for places nearer than [`FAR`](crate::content::heights::FAR).
    pub fn read_fine(&self, square: Square) -> Vec<GroundMesh> {
        let heights = self.heights.iter();
        heights.flat_map(|heights| heights.read(square, true)).collect()
    }

    /// The triangles of a square, unpacked, with the ground given as heights as it is seen from afar.
    pub fn read(&self, square: Square) -> Vec<GroundMesh> {
        let blobs = self.squares.get(&square).map(Vec::as_slice).unwrap_or_default();
        let written = blobs.iter().filter_map(|blob| match &blob.place {
            Place::Memory(bytes) => Some(unpack(blob, bytes)),
            Place::Disk(offset) => {
                let size = blob.vertices as usize * size_of::<Packed>() + blob.indices as usize * 2;
                let mut bytes = vec![0; size];
                match read_at(self.file.as_ref()?, *offset, &mut bytes) {
                    Ok(()) => Some(unpack(blob, &bytes)),
                    Err(error) => {
                        tracing::error!(%error, "a piece of the ground can't be read back");
                        None
                    }
                }
            }
        });
        let heights = self.heights.iter();
        written
            .chain(self.read_stored(square))
            .chain(heights.flat_map(|heights| heights.read(square, false)))
            .collect()
    }

    /// All of it, the finer ground too, kept for the next one who asks: for looking at the ground.
    pub fn open(&self, square: Square) -> Arc<Vec<GroundMesh>> {
        let lock = || self.open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = lock().iter().find(|(other, _)| *other == square) {
            return Arc::clone(known);
        }
        let mut meshes = self.read(square);
        meshes.extend(self.read_fine(square));
        let meshes = Arc::new(meshes);
        let mut open = lock();
        if open.len() >= OPEN {
            open.pop_front();
        }
        open.push_back((square, Arc::clone(&meshes)));
        meshes
    }

    /// Goes through the triangles which touch a box seen from above, given by two corners. The places are in the world.
    pub fn near(&self, low: DVec3, high: DVec3, mut visit: impl FnMut(u32, [DVec3; 3])) {
        // a triangle belongs to the square of its middle and may reach out of it
        const REACH: f64 = 100.0;
        let (from, to) = (square_of(low - REACH), square_of(high + REACH));
        for x in from.0..=to.0 {
            for z in from.1..=to.1 {
                let stored = self.stored.as_ref().is_some_and(|own| own.squares.contains(&(x, z)));
                if !stored && !self.squares.contains_key(&(x, z)) && !self.high.contains(&(x, z)) {
                    continue;
                }
                for mesh in self.open((x, z)).iter() {
                    let (low, high) = ((low - mesh.origin).as_vec3(), (high - mesh.origin).as_vec3());
                    for corners in mesh.indices.as_chunks::<3>().0 {
                        let points = corners.map(|corner| mesh.vertices[corner as usize].position);
                        let least = points[0].min(points[1]).min(points[2]);
                        let most = points[0].max(points[1]).max(points[2]);
                        if most.x >= low.x && least.x <= high.x && most.z >= low.z && least.z <= high.z {
                            visit(mesh.surface, points.map(|point| mesh.origin + point.as_dvec3()));
                        }
                    }
                }
            }
        }
    }

    /// The height of the highest ground at a place which isn't above `below`.
    pub fn height(&self, place: DVec3, below: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        self.near(place, place, |_, triangle| {
            if let Some(height) = height_in(&triangle, place)
                && height <= below
                && best.is_none_or(|best| height > best)
            {
                best = Some(height);
            }
        });
        best
    }
}

/// The height of a triangle over a place seen from above. Nothing beside it, or for one which stands upright.
pub fn height_in(triangle: &[DVec3; 3], place: DVec3) -> Option<f64> {
    let [a, b, c] = *triangle;
    let area = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z);
    if area.abs() < 1e-9 {
        return None;
    }
    let u = ((place.x - a.x) * (c.z - a.z) - (c.x - a.x) * (place.z - a.z)) / area;
    let v = ((b.x - a.x) * (place.z - a.z) - (place.x - a.x) * (b.z - a.z)) / area;
    (u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9).then_some(a.y + (b.y - a.y) * u + (c.y - a.y) * v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_scenery::Vertex;
    use rsz_text::Location;

    fn chunk(x: f64, height: f32) -> Triangles {
        let corner = |x: f32, z: f32| Vertex {
            position: [x, height, z],
            normal: [0.0, 1.0, 0.0],
            uv: [x / 10.0, z / 10.0],
        };
        let square = [
            (-50.0, -50.0),
            (-50.0, 50.0),
            (50.0, 50.0),
            (-50.0, -50.0),
            (50.0, 50.0),
            (50.0, -50.0),
        ];
        Triangles {
            surface: Surface {
                material: Some("grass".into()),
                ..Surface::default()
            },
            origin: DVec3::new(x, 0.0, 500.0),
            vertices: square.map(|(x, z)| corner(x, z)).to_vec(),
            at: Location::new("ground.scm", 1),
        }
    }

    #[test]
    fn normals_come_back() {
        for normal in [
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::X,
            Vec3::NEG_Z,
            Vec3::new(0.3, -0.5, 0.81),
            Vec3::new(-0.6, 0.2, -0.7),
        ] {
            let normal = normal.normalize();
            let back = unpack_normal(pack_normal(normal));
            assert!(back.angle_between(normal) < 1e-3, "{normal} {back}");
        }
        assert_eq!(unpack_normal(pack_normal(Vec3::ZERO)), Vec3::Y);
        assert_eq!(unpack_normal(pack_normal(Vec3::NAN)), Vec3::Y);
    }

    #[test]
    fn equal_corners_are_kept_once_and_come_back() {
        let mut builder = GroundBuilder::new(usize::MAX, None);
        builder.add(chunk(500.0, 7.0));
        builder.add(chunk(90_500.0, 9.0));
        let store = builder.finish();
        assert_eq!((store.surfaces.len(), store.triangles()), (1, 4));
        assert_eq!(store.squares().collect::<Vec<_>>(), [(0, 0), (90, 0)]);
        let meshes = store.read((90, 0));
        assert_eq!((meshes[0].vertices.len(), meshes[0].indices.len()), (4, 6));
        assert_eq!(meshes[0].vertices[0].position, Vec3::new(-50.0, 9.0, -50.0));
        assert!(
            (store
                .height(DVec3::new(90_510.0, 0.0, 505.0), 1e9)
                .expect("ground")
                - 9.0)
                .abs()
                < 1e-6
        );
        assert_eq!(store.height(DVec3::new(90_510.0, 0.0, 505.0), 5.0), None);
        assert_eq!(store.height(DVec3::new(90_700.0, 0.0, 505.0), 1e9), None);
    }

    #[test]
    fn what_is_over_the_limit_goes_to_the_disk_and_comes_back() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut builder = GroundBuilder::new(0, Some(folder.path()));
        builder.add(chunk(500.0, 7.0));
        builder.add(chunk(1500.0, 8.0));
        let store = builder.finish();
        assert_eq!(store.bytes().0, 0);
        assert!(store.bytes().1 > 0);
        assert_eq!(store.read((1, 0))[0].vertices[0].position.y, 8.0);
        assert_eq!(store.read((0, 0))[0].indices.len(), 6);
        drop(store);
        assert_eq!(std::fs::read_dir(folder.path()).expect("the folder").count(), 0);
    }

    #[test]
    fn broken_triangles_are_left_out() {
        let mut broken = chunk(500.0, 7.0);
        broken.vertices[0].position[1] = f32::NAN;
        let mut builder = GroundBuilder::new(usize::MAX, None);
        builder.add(broken);
        assert_eq!(builder.finish().triangles(), 1);
    }
}
