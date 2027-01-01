// SPDX-License-Identifier: MPL-2.0
//! The track in 3D. The squares of tracks near the camera are taken apart into the chunks of [`rsz_track::look`], each as fine as it is
//! near; a square farther away is one model of whole rails and ballast. While the chunks of a square are being made, its plain form stays.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rsz_core::TrackId;
use rsz_core::glam::{DVec3, Vec4};
use rsz_render::mesh::MeshVertex;
use rsz_render::nature::{MOST_PASSINGS, TrackPassing};
use rsz_render::{MaterialId, ModelId, PreparedModel, PreparedTexture, Resources, SectionId};
use rsz_scenery::{Name, TrackKind, Way};
use rsz_track::look::{Ballast, ChunkId, Level, Look, Mesh, Surface};

use crate::content::Content;
use crate::content::ground::height_in;
use crate::content::materials::MaterialSpec;
use crate::stage::book::{Book, Use};
use crate::stage::land::{Cell, cell_distance, cell_of};
use crate::stage::line::swept::{Covers, add_beams};

/// So much farther away a chunk keeps the level it has.
const SLACK: f64 = 1.15;
/// Words in the names of models of parts of switches, which are drawn here.
const PARTS: [&str; 7] = [
    "podrozjezdnic",
    "podrozjazdnic",
    "krzyzownic",
    "kierownic",
    "frog",
    "27138",
    "check_rail",
];

/// How far the finer forms go, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Fastenings and the bevels of sleepers.
    pub near: f64,
    /// Sleepers.
    pub middle: f64,
}

impl Reach {
    /// For a level of quality. Nothing at the lowest: there the tracks are drawn as the original draws them.
    pub fn of(quality: rsz_render::Quality, factor: f64) -> Option<Self> {
        let (near, middle) = match quality {
            rsz_render::Quality::Low => return None,
            rsz_render::Quality::Medium => (12.0, 90.0),
            rsz_render::Quality::High => (25.0, 180.0),
            rsz_render::Quality::Ultra => (60.0, 400.0),
        };
        Some(Self {
            near: near * factor,
            middle: middle * factor,
        })
    }

    /// The level of something this far away which has a level, or none, now.
    pub fn level(&self, away: f64, now: Option<Level>) -> Level {
        for (level, limit) in [(Level::Near, self.near), (Level::Middle, self.middle)] {
            let slack = if now.is_some_and(|now| now <= level) {
                SLACK
            } else {
                1.0
            };
            if away < limit * slack {
                return level;
            }
        }
        Level::Far
    }
}

/// Whether the look draws a track.
pub fn is_drawn(track: &rsz_track::Track) -> bool {
    track.way == Way::Rail
        && matches!(track.kind, TrackKind::Plain | TrackKind::Switch)
        && track.look.is_some()
}

/// Whether a model of a scenery is a part of a switch which the look draws itself.
pub fn is_part(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    PARTS.iter().any(|word| name.contains(word))
}

/// The materials of the tracks, for the other threads.
#[derive(Clone, Debug)]
pub struct Materials {
    /// By [`Surface`]: steel, wood, concrete, paint.
    surfaces: [MaterialId; 4],
    /// The ballast by its name: as the scenery has it, and without the sleepers painted on it.
    ballast: HashMap<Name, [MaterialId; 2]>,
    /// Those of the models of sleepers and timbers the scenery names.
    beams: Covers,
    grey: MaterialId,
}

impl Materials {
    /// Makes them.
    pub fn new(content: &Content, book: &mut Book, resources: &mut Resources, grey: MaterialId) -> Self {
        let surfaces = [Surface::Steel, Surface::Timber, Surface::Concrete, Surface::Paint]
            .map(|surface| painted(resources, surface));
        let ballast = content.track_materials.iter().filter_map(|(name, spec)| {
            let spec: &Arc<MaterialSpec> = spec.as_ref()?;
            let made = [false, true].map(|stones| {
                let needed = Use::Ballast { stones, passes: None };
                book.make(resources, spec, needed)
            });
            Some((name.clone(), made))
        });
        let ballast = ballast.collect();
        Self {
            surfaces,
            ballast,
            beams: Covers::of_beams(&content.look, &content.materials, book, resources, grey),
            grey,
        }
    }

    fn surface(&self, surface: Surface) -> MaterialId {
        self.surfaces[surface as usize]
    }

    fn ballast(&self, name: &str, stones: bool) -> MaterialId {
        let found = self.ballast.get(name);
        found.map_or(self.grey, |both| both[usize::from(stones)])
    }
}

/// The material of a surface painted in code. A new card has its pictures given again, for they come from no file.
fn painted(resources: &mut Resources, surface: Surface) -> MaterialId {
    use rsz_render::material::{Features, MaterialDesc, Role};

    let picture = surface.picture();
    let size = (picture.width, picture.height);
    let mut texture = |part: &str, role: Role, texels: Vec<u8>| {
        let id = resources.texture(&format!("made|{surface:?}|{part}"), role);
        if let Some(texture) = PreparedTexture::of_rgba(size.0, size.1, texels) {
            resources.supply_texture(id, texture);
        }
        id
    };
    let colour = texture("colour", Role::Diffuse, picture.colour);
    let gloss = texture("gloss", Role::Gloss, picture.gloss);
    let desc = MaterialDesc {
        features: Features::GLOSS,
        specular: Some(1.0),
        reflection: 0.6,
        glossiness: 1.0,
        // concrete which has lain for some years, not that of the factory
        colour: (surface == Surface::Concrete).then_some(Vec4::new(0.8, 0.79, 0.76, 1.0)),
        ..MaterialDesc::default()
    };
    resources.material(desc.with(Role::Diffuse, colour).with(Role::Gloss, gloss))
}

/// The picture behind a name [`painted`] gave, for when the card has thrown it out.
pub fn picture(name: &str) -> Option<PreparedTexture> {
    let mut parts = name.strip_prefix("made|")?.split('|');
    let (surface, part) = (parts.next()?, parts.next()?);
    let surface = [Surface::Steel, Surface::Timber, Surface::Concrete, Surface::Paint]
        .into_iter()
        .find(|known| format!("{known:?}") == surface)?;
    let picture = surface.picture();
    let texels = if part == "gloss" {
        picture.gloss
    } else {
        picture.colour
    };
    PreparedTexture::of_rgba(picture.width, picture.height, texels)
}

/// Adds triangles of one material, moved.
#[derive(Default)]
struct Heap {
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

impl Heap {
    fn add(&mut self, mesh: &Mesh, moved: impl Fn(&rsz_track::mesh::Vertex) -> MeshVertex) {
        let first = self.vertices.len() as u32;
        self.vertices.extend(mesh.vertices.iter().map(moved));
        self.indices
            .extend(mesh.indices.iter().map(|corner| first + corner));
    }
}

fn shifted(by: DVec3) -> impl Fn(&rsz_track::mesh::Vertex) -> MeshVertex {
    let by = by.as_vec3();
    move |vertex| MeshVertex {
        position: vertex.position + by,
        normal: vertex.normal,
        uv: vertex.uv,
    }
}

fn finish(heaps: BTreeMap<MaterialId, Heap>, model: &mut PreparedModel) {
    for (material, heap) in heaps {
        if !heap.indices.is_empty() {
            model.add_mesh(&heap.vertices, &heap.indices, material);
        }
    }
}

/// The plain form of the tracks of a square: its rails and its ballast, against `origin`.
pub fn plain(look: &Look, chunks: &[ChunkId], materials: &Materials, origin: DVec3) -> [PreparedModel; 2] {
    let (mut steel, mut beds) = (BTreeMap::new(), BTreeMap::new());
    for chunk in chunks {
        let built = look.build(*chunk, Level::Far);
        let by = built.origin - origin;
        for (surface, mesh) in &built.batches {
            let heap: &mut Heap = steel.entry(materials.surface(*surface)).or_default();
            heap.add(mesh, shifted(by));
        }
        for bed in &built.ballast {
            let heap: &mut Heap = beds.entry(materials.ballast(&bed.texture, false)).or_default();
            heap.add(&bed.mesh, shifted(by));
        }
    }
    let mut models = [PreparedModel::default(), PreparedModel::default()];
    finish(steel, &mut models[0]);
    finish(beds, &mut models[1]);
    models
}

/// A chunk made for the card.
pub struct Part {
    /// What it is counted from.
    pub origin: DVec3,
    /// Rails, which cast shadows; the ballast; sleepers and what holds the rails.
    pub models: [PreparedModel; 3],
    /// Ballast which passes into that of its neighbours: each has a material of its own.
    pub passing: Vec<Ballast>,
}

/// Makes a chunk.
pub fn part(content: &Content, look: &Look, chunk: ChunkId, level: Level, materials: &Materials) -> Part {
    let mut under: Vec<[DVec3; 3]> = Vec::new();
    if let Some(plan) = look
        .chunks()
        .get(chunk.0 as usize)
        .filter(|_| level != Level::Far)
    {
        let reach = DVec3::new(plan.radius, 0.0, plan.radius);
        content
            .ground
            .near(plan.centre - reach, plan.centre + reach, |_, triangle| {
                under.push(triangle)
            });
    }
    // the ground at most so far under the rails, or over them, matters
    let height = |place: DVec3| {
        let heights = under.iter().filter_map(|triangle| height_in(triangle, place));
        heights
            .filter(|height| (place.y - 1.0..place.y + 0.1).contains(height))
            .reduce(f64::max)
    };
    let built = look.build_on(chunk, level, &height);
    let mut models = std::array::from_fn::<_, 3, _>(|_| PreparedModel::default());
    let mut heaps: [BTreeMap<MaterialId, Heap>; 3] = Default::default();
    for (surface, mesh) in &built.batches {
        let heap = heaps[0].entry(materials.surface(*surface)).or_default();
        heap.add(mesh, shifted(DVec3::ZERO));
    }
    let mut passing = Vec::new();
    for bed in built.ballast {
        if bed.passing.is_empty() {
            let stones = bed.beams && level != Level::Far;
            let material = materials.ballast(&bed.texture, stones);
            heaps[1]
                .entry(material)
                .or_default()
                .add(&bed.mesh, shifted(DVec3::ZERO));
        } else {
            passing.push(bed);
        }
    }
    // one model for all: thousands of things would take the processor longer than their triangles take the card
    for places in &built.places {
        let mesh = places.shape.mesh(level);
        let heap = heaps[2]
            .entry(materials.surface(places.shape.surface()))
            .or_default();
        for at in &places.at {
            let turned = rsz_core::glam::Mat3::from_mat4(*at).inverse().transpose();
            let turned = if turned.is_finite() {
                turned
            } else {
                rsz_core::glam::Mat3::IDENTITY
            };
            heap.add(&mesh, |vertex| MeshVertex {
                position: at.transform_point3(vertex.position),
                normal: (turned * vertex.normal).normalize_or(vertex.normal),
                uv: vertex.uv,
            });
        }
    }
    for (heaps, model) in heaps.into_iter().zip(&mut models) {
        finish(heaps, model);
    }
    add_beams(&mut models[2], &built.models, &materials.beams);
    Part {
        origin: built.origin,
        models,
        passing,
    }
}

/// A chunk near the camera.
#[derive(Default)]
struct Piece {
    /// What is there now, with the models of it.
    level: Option<Level>,
    models: Vec<ModelId>,
    section: Option<SectionId>,
    passings: Vec<TrackPassing>,
    /// What was asked for last.
    asked: Option<(Level, u32)>,
}

/// The tracks near the camera.
pub struct Rails {
    /// How the tracks look. Another one after a track was bent by the heat.
    pub look: Arc<Look>,
    /// The materials.
    pub materials: Arc<Materials>,
    /// The chunks by the squares their middles are in.
    pub chunks: Arc<HashMap<Cell, Vec<ChunkId>>>,
    pieces: HashMap<ChunkId, Piece>,
    /// The squares which are taken apart, and those of them with all their chunks there.
    near: HashSet<Cell>,
    whole: HashSet<Cell>,
    version: u32,
    /// The numbers of the tracks which pass into others.
    numbers: HashMap<(ChunkId, u16), u16>,
}

/// What has to be done after a look around.
#[derive(Default)]
pub struct Round {
    /// To be made: the chunk, its level, a number to bring back, and how far away it is.
    pub build: Vec<(ChunkId, Level, u32, f32)>,
    /// To be taken off the card.
    pub sections: Vec<SectionId>,
    /// Models nobody shows any more.
    pub models: Vec<ModelId>,
    /// Squares whose plain form is shown or hidden now.
    pub changed: Vec<Cell>,
}

impl Rails {
    /// Sorts the chunks of a look.
    pub fn new(look: Arc<Look>, materials: Materials) -> Self {
        let mut chunks: HashMap<Cell, Vec<ChunkId>> = HashMap::new();
        for (number, plan) in look.chunks().iter().enumerate() {
            if plan.centre.is_finite() {
                let cell = chunks.entry(cell_of(plan.centre)).or_default();
                cell.push(ChunkId(number as u32));
            }
        }
        Self {
            look,
            materials: Arc::new(materials),
            chunks: Arc::new(chunks),
            pieces: HashMap::new(),
            near: HashSet::new(),
            whole: HashSet::new(),
            version: 0,
            numbers: HashMap::new(),
        }
    }

    /// Whether the finer forms of a square are all there, so that its plain one is hidden.
    pub fn is_whole(&self, cell: Cell) -> bool {
        self.whole.contains(&cell)
    }

    /// Decides what is to be there with the camera at a place.
    pub fn plan(&mut self, reach: Option<Reach>, eye: DVec3) -> Round {
        let mut round = Round::default();
        let limit = reach.map_or(0.0, |reach| reach.middle);
        let mut gone = Vec::new();
        for cell in &self.near {
            if reach.is_none() || cell_distance(*cell, eye) > limit * SLACK + 20.0 {
                gone.push(*cell);
            }
        }
        for cell in gone {
            self.near.remove(&cell);
            for chunk in self.chunks.get(&cell).into_iter().flatten() {
                if let Some(piece) = self.pieces.remove(chunk) {
                    round.sections.extend(piece.section);
                    round.models.extend(piece.models);
                }
            }
            if self.whole.remove(&cell) {
                round.changed.push(cell);
            }
        }
        let Some(reach) = reach else { return round };
        for cell in self.chunks.keys() {
            if cell_distance(*cell, eye) < limit {
                self.near.insert(*cell);
            }
        }
        for chunk in self
            .near
            .iter()
            .filter_map(|cell| self.chunks.get(cell))
            .flatten()
        {
            let Some(plan) = self.look.chunks().get(chunk.0 as usize) else {
                continue;
            };
            let away = (plan.centre.distance(eye) - plan.radius).max(0.0);
            let piece = self.pieces.entry(*chunk).or_default();
            let now = piece.asked.map(|(level, _)| level).or(piece.level);
            let level = reach.level(away, now);
            if now != Some(level) {
                self.version += 1;
                piece.asked = Some((level, self.version));
                round.build.push((*chunk, level, self.version, away as f32));
            }
        }
        round
    }

    /// Those of the chunks which are there, or on their way, with the joints of their rails.
    pub fn with_joints(&self, mut chunks: Vec<ChunkId>) -> Vec<ChunkId> {
        chunks.retain(|chunk| {
            let piece = self.pieces.get(chunk);
            piece
                .is_some_and(|piece| piece.asked.map(|(level, _)| level).or(piece.level) == Some(Level::Near))
        });
        chunks
    }

    /// These have another shape now.
    pub fn outdated(&mut self, look: Arc<Look>, chunks: &[ChunkId]) -> Vec<(ChunkId, Level, u32)> {
        self.look = look;
        let mut build = Vec::new();
        for chunk in chunks {
            if let Some(piece) = self.pieces.get_mut(chunk)
                && let Some(level) = piece.asked.map(|(level, _)| level).or(piece.level)
            {
                self.version += 1;
                piece.asked = Some((level, self.version));
                build.push((*chunk, level, self.version));
            }
        }
        build
    }

    /// The level a chunk is wanted at, with a new number to bring back: the card threw its triangles out.
    pub fn again(&mut self, chunk: ChunkId) -> Option<(Level, u32)> {
        let piece = self.pieces.get_mut(&chunk)?;
        let level = piece.asked.map(|(level, _)| level).or(piece.level)?;
        self.version += 1;
        piece.asked = Some((level, self.version));
        piece.asked
    }

    /// Whether an answer is still wanted.
    pub fn wants(&self, chunk: ChunkId, version: u32) -> bool {
        let piece = self.pieces.get(&chunk);
        piece.is_some_and(|piece| piece.asked.is_some_and(|(_, asked)| asked == version))
    }

    /// Puts a chunk in the place of what was there of it. Returns what goes, and the square if that is whole now.
    pub fn put(
        &mut self,
        chunk: ChunkId,
        level: Level,
        models: Vec<ModelId>,
        section: Option<SectionId>,
        passings: Vec<TrackPassing>,
    ) -> Round {
        let mut round = Round::default();
        let Some(piece) = self.pieces.get_mut(&chunk) else {
            round.sections.extend(section);
            return round;
        };
        round.sections.extend(piece.section.take());
        let old = std::mem::replace(&mut piece.models, models);
        round
            .models
            .extend(old.into_iter().filter(|model| !piece.models.contains(model)));
        piece.section = section;
        piece.passings = passings;
        piece.level = Some(level);
        piece.asked = None;
        let cell = self
            .look
            .chunks()
            .get(chunk.0 as usize)
            .map(|plan| cell_of(plan.centre));
        if let Some(cell) = cell
            && !self.whole.contains(&cell)
            && self.chunks.get(&cell).is_some_and(|chunks| {
                let there = |chunk| self.pieces.get(chunk).is_some_and(|piece| piece.level.is_some());
                chunks.iter().all(there)
            })
        {
            self.whole.insert(cell);
            round.changed.push(cell);
        }
        round
    }

    /// The number of a track of a chunk which passes into its neighbours. None when there are no more.
    pub fn number(&mut self, chunk: ChunkId, place: usize) -> Option<u16> {
        let next = u16::try_from(self.numbers.len())
            .ok()
            .filter(|next| *next < MOST_PASSINGS);
        let key = (chunk, u16::try_from(place).ok()?);
        match self.numbers.get(&key) {
            Some(known) => Some(*known),
            None => {
                self.numbers.insert(key, next?);
                next
            }
        }
    }

    /// The tracks which pass into others and are there.
    pub fn passings(&self) -> impl Iterator<Item = TrackPassing> + '_ {
        self.pieces.values().flat_map(|piece| &piece.passings).copied()
    }
}

/// The blades of a switch as they lie, against its middle.
pub fn blades(
    look: &Look,
    materials: &Materials,
    track: TrackId,
    blades: &rsz_track::Blades,
    level: Level,
    origin: DVec3,
) -> Option<PreparedModel> {
    let mesh = look.moving(track, blades, level, origin);
    if mesh.indices.is_empty() {
        return None;
    }
    let mut heap = Heap::default();
    heap.add(&mesh, shifted(DVec3::ZERO));
    let mut model = PreparedModel::default();
    model.add_mesh(&heap.vertices, &heap.indices, materials.surface(Surface::Steel));
    Some(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_kept_a_little_longer() {
        let reach = Reach {
            near: 20.0,
            middle: 100.0,
        };
        assert_eq!(reach.level(19.0, None), Level::Near);
        assert_eq!(reach.level(21.0, None), Level::Middle);
        assert_eq!(reach.level(21.0, Some(Level::Near)), Level::Near);
        assert_eq!(reach.level(21.0, Some(Level::Far)), Level::Middle);
        assert_eq!(reach.level(110.0, Some(Level::Near)), Level::Middle);
        assert_eq!(reach.level(110.0, Some(Level::Far)), Level::Far);
    }

    #[test]
    fn parts_of_switches_are_known_by_their_names() {
        assert!(is_part("models/tory/podrozjezdnica_27138l"));
        assert!(is_part("models/tory/Krzyzownica_1_9"));
        assert!(!is_part("models/frogtown/house"));
        assert!(!is_part("models/wza"));
    }

    #[test]
    fn pictures_made_here_are_found_by_their_names() {
        assert!(picture("made|Steel|gloss").is_some() && picture("made|Timber|colour").is_some());
        assert!(picture("made|Gold|colour").is_none() && picture("textures/a.dds").is_none());
    }
}
