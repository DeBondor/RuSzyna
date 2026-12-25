// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailLayer.cpp, world/TrackSleepers.cpp, world/Track.cpp
//! The look of the track in 3D, as meshes and places of shapes: rails by their profile, blades, frogs and noses, check rails, sleepers
//! and timbers with their fastenings, joints, buffer stops, ballast. All shapes are worked out here; no model files are read.
//!
//! [`Look`] is a copy of what matters of a [`Network`], so that chunks can be built on other threads while the simulation goes on.
//! [`Stream`] tells which chunks to build, how finely, and which to drop, within a budget of memory.
//!
//! ```
//! use rsz_track::look::{Look, Options, Stream, Ranges};
//! use rsz_track::mesh::TextureInfo;
//! # use rsz_core::glam::DVec3;
//! # let network = rsz_track::Network::new([], &rsz_track::NoNames, Default::default(), &rsz_text::Diagnostics::default());
//! # let entries: Vec<rsz_scenery::Entry> = Vec::new();
//! let look = Look::new(&network, &entries, &|_texture| TextureInfo::default(), Options::default());
//! let mut stream = Stream::new(Ranges::default(), 512 << 20);
//! let plan = stream.plan(&look, DVec3::ZERO);
//! for (chunk, level) in plan.build {
//!     let built = look.build(chunk, level); // on any thread
//!     stream.built(chunk, level, built.bytes());
//!     // `built.batches`, `built.ballast` and `built.places` to the renderer, the old ones of the chunk away
//! }
//! for chunk in plan.drop {
//!     stream.dropped(chunk);
//! }
//! ```

mod ballast;
mod beams;
mod blades;
mod cap;
mod carve;
mod checks;
mod crossings;
mod fastenings;
mod gauge;
mod knots;
mod lay;
mod layout;
mod loft;
mod paint;
mod parts;
mod plan;
mod rules;
mod shape;
mod stops;
mod stream;
mod wear;
mod world;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rsz_core::TrackId;
use rsz_core::glam::{DMat4, DVec3, Mat4};
use rsz_dynamics::bufferstop::Definition;
use rsz_scenery::{Entry, Item, Name, TrackKind};

pub use ballast::passing_weights;
pub use paint::Picture;
pub use parts::Shape;
pub use shape::RailMeasures;
pub use stream::{Plan, Ranges, Stream};
pub use wear::Wear;

use crate::mesh::{Mesher, TextureInfo, Vertex};
use crate::network::Network;
use crate::state::Blades;
use gauge::plan as in_plan;
use lay::{Layer, Stretch};
use rules::RAIL_REACH;
use shape::RailShape;
use world::{Beams, Bed, Rail, World};

/// Metres along a rail to one length of the picture of steel.
const RAIL_TILE: f64 = 1.0;
/// How far under the top of the rails the ballast without beams lies, as sceneries have it.
const BED: f64 = 0.18;
/// How long the stretches long tracks are laid in are.
const STRETCH: f64 = 64.0;

/// How finely something is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// Everything, down to the bolts.
    Near,
    /// Rails with fewer edges and plainer beams, without fastenings and joints.
    Middle,
    /// Whole rails of a few faces, without beams.
    Far,
}

impl Level {
    /// All of them, the finest first.
    pub const ALL: [Self; 3] = [Self::Near, Self::Middle, Self::Far];

    /// How far a chord may be off a curve, metres.
    fn tolerance(self) -> f64 {
        match self {
            Self::Near => 0.002,
            Self::Middle => 0.01,
            Self::Far => 0.05,
        }
    }
}

/// What a sleeper is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SleeperKind {
    /// Tarred wood.
    Timber,
    /// Prestressed concrete.
    Concrete,
}

impl SleeperKind {
    /// What the name of a texture of ballast says: `tpd...` is stone with wooden sleepers, `tpb...` with concrete ones.
    pub fn guess(texture: &str) -> Option<Self> {
        let name = texture
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(texture)
            .to_ascii_lowercase();
        if name.starts_with("tpb") || name.contains("beton") {
            Some(Self::Concrete)
        } else if name.starts_with("tpd") || name.contains("drewn") {
            Some(Self::Timber)
        } else {
            None
        }
    }

    /// What the name of a model of a sleeper says: concrete where it is named, else wood.
    pub fn of_model(model: &str) -> Self {
        let name = model.to_ascii_lowercase();
        let words = ["beton", "concrete", "strun", "ps83", "ps93", "ps94", "inbk"];
        if words.iter().any(|word| name.contains(word)) {
            Self::Concrete
        } else {
            Self::Timber
        }
    }
}

/// Which rails are cut where they cross others, with frogs, wing rails and check rails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Crossings {
    /// None: rails run through each other, as in classic sceneries without the models of the crossings.
    Whole,
    /// Those of plain tracks and of the switches the scenery marks with `frogs`.
    Marked,
    /// All.
    #[default]
    Everywhere,
}

/// What lies under the rails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleepers {
    /// Nothing but the ballast.
    None,
    /// What the name of the texture of the ballast says; this where it says nothing.
    ByBallast(Option<SleeperKind>),
}

/// How the track is to look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Where rails cross.
    pub crossings: Crossings,
    /// Under tracks with ballast. The ballast is lowered under them.
    pub sleepers: Sleepers,
    /// Ballast with the texture of the scenery. Off: only for who draws it otherwise, and has no sleepers here.
    pub ballast: bool,
    /// The rails. None: as the name of the profile in the scenery says.
    pub rails: Option<RailMeasures>,
    /// The state of the rails. None: as the texture of the rails and the quality of the track say.
    pub wear: Option<Wear>,
    /// Over how many metres the state of the rails goes over into that of the next track, where the scenery says nothing.
    pub wear_passing: f32,
    /// The side of the chunks, metres.
    pub chunk: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            crossings: Crossings::default(),
            sleepers: Sleepers::ByBallast(Some(SleeperKind::Timber)),
            ballast: true,
            rails: None,
            wear: None,
            wear_passing: 6.0,
            chunk: 96.0,
        }
    }
}

/// What a surface is made of. Its picture is that of [`Surface::picture`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Surface {
    /// Rails and what holds them: `u` from rust over dark steel to bright steel, `v` along.
    Steel,
    /// Wooden beams.
    Timber,
    /// Concrete ones.
    Concrete,
    /// The beam of a buffer stop.
    Paint,
}

/// Triangles, their corners against the clock as seen from outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    /// The corners, against the origin of the chunk.
    pub vertices: Vec<Vertex>,
    /// Every three make a triangle.
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Adds triangles, but for those without an area.
    fn push_sound<const COUNT: usize>(&mut self, corners: [u32; COUNT]) {
        for triangle in corners.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|i| self.vertices[i as usize].position);
            if (b - a).cross(c - a).length_squared() > 1e-14 {
                self.indices.extend(triangle);
            }
        }
    }

    /// Adds another mesh.
    pub fn append(&mut self, other: &Self) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices
            .extend(other.indices.iter().map(|index| base + index));
    }

    /// How many triangles there are.
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    /// Bytes it takes.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.vertices[..]) + size_of_val(&self.indices[..])
    }
}

/// The ballast of a track.
#[derive(Clone, Debug, PartialEq)]
pub struct Ballast {
    /// As the scenery names it.
    pub texture: Name,
    /// Its triangles.
    pub mesh: Mesh,
    /// Beams are laid in it, so that sleepers painted on the texture are there twice.
    pub beams: bool,
    /// The textures of the tracks it passes into: at the start, at the end, at the end of the branch.
    pub neighbours: [Option<Name>; 3],
    /// For each corner how far it is into the track from those ends, as [`passing_weights`] takes it, best for each pixel. Empty: it
    /// passes into nothing.
    pub passing: Vec<[f32; 3]>,
}

/// One shape in many places.
#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    /// What is there; [`Shape::mesh`] makes it.
    pub shape: Shape,
    /// Where, against the origin of the chunk.
    pub at: Vec<Mat4>,
}

/// The height of the ground of the scenery under a place on the track, where it is known.
pub type Ground<'g> = &'g dyn Fn(DVec3) -> Option<f64>;

/// A piece of the track, built.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
    /// The place in the world everything is measured from.
    pub origin: DVec3,
    /// By surface.
    pub batches: Vec<(Surface, Mesh)>,
    /// One for each track with ballast of its own; those with one texture and nothing to pass into joined.
    pub ballast: Vec<Ballast>,
    /// Beams, fastenings and the like.
    pub places: Vec<Places>,
    /// The switches in it, whose blades [`Look::moving`] gives.
    pub switches: Vec<TrackId>,
}

impl Chunk {
    /// Bytes it takes, on the card about the same.
    pub fn bytes(&self) -> usize {
        let meshes: usize = self.batches.iter().map(|(_, mesh)| mesh.bytes()).sum();
        let beds = |bed: &Ballast| bed.mesh.bytes() + size_of_val(&bed.passing[..]);
        meshes
            + self.ballast.iter().map(beds).sum::<usize>()
            + self
                .places
                .iter()
                .map(|places| size_of_val(&places.at[..]))
                .sum::<usize>()
    }

    /// How many triangles are drawn, with those of the shapes in all their places.
    pub fn triangles(&self, level: Level) -> usize {
        let meshes: usize = self.batches.iter().map(|(_, mesh)| mesh.triangles()).sum();
        let beds: usize = self.ballast.iter().map(|bed| bed.mesh.triangles()).sum();
        let placed = |places: &Places| places.at.len() * places.shape.mesh(level).triangles();
        meshes + beds + self.places.iter().map(placed).sum::<usize>()
    }
}

/// The number of a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkId(pub u32);

/// A chunk before it is built.
#[derive(Clone, Debug)]
pub struct ChunkPlan {
    /// The middle of the tracks in it.
    pub centre: DVec3,
    /// All of it is within this many metres of the middle.
    pub radius: f64,
    /// Metres of path in it.
    pub length: f64,
    /// The stretches of the tracks.
    stretches: Vec<(usize, Stretch)>,
}

/// How the tracks of a scenery look. It takes no part in the simulation and is made anew, or in parts, when the tracks change.
#[derive(Debug)]
pub struct Look {
    world: World,
    options: Options,
    chunks: Vec<ChunkPlan>,
    stops: HashMap<usize, Vec<stops::Stop>>,
}

impl Look {
    /// Gets ready: nothing is built yet. `entries`: those the network was made of. `textures`: what the materials say of the textures.
    pub fn new<'a>(
        network: &Network,
        entries: impl IntoIterator<Item = &'a Entry>,
        textures: &dyn Fn(&str) -> TextureInfo,
        options: Options,
    ) -> Self {
        let mesher = Mesher::new(network, textures);
        let mut world = World::default();
        let mut shapes: Vec<RailMeasures> = Vec::new();
        let sources = (entries.into_iter()).filter_map(|entry| match &entry.item {
            Item::Track(track) => Some(&**track),
            _ => None,
        });
        // the tracks made for who ran off the rails have none
        let mut wanted_stops = Vec::new();
        for (index, source) in sources.enumerate() {
            let id = TrackId::from(index);
            let Some(track) = network.track(id).filter(|track| world::is_rail(track)) else {
                continue;
            };
            let gauge = f64::from(track.width.abs());
            let sound = |path: &crate::Segment| {
                let (low, high) = path.bounds();
                low.is_finite() && high.is_finite() && path.length() < 1e5
            };
            if !(0.3..=3.0).contains(&gauge) || !track.paths.iter().all(sound) {
                continue;
            }
            let look = track.look.as_ref();
            let texture = |path: usize| {
                look.and_then(|look| {
                    if path == 0 {
                        look.texture.as_deref()
                    } else {
                        look.side_texture.as_deref()
                    }
                })
            };
            let measures =
                (options.rails).unwrap_or_else(|| RailMeasures::named(track.rail_profile.as_deref()));
            let shape = shapes
                .iter()
                .position(|known| *known == measures)
                .unwrap_or_else(|| {
                    shapes.push(measures);
                    shapes.len() - 1
                });
            let switch = track.kind == TrackKind::Switch;
            let bed = mesher.ballast(id).filter(|_| look.is_some()).map(|texture| Bed {
                length: f64::from(
                    (textures(texture).length.filter(|length| *length > 0.0))
                        .or(look.map(|look| look.texture_length))
                        .unwrap_or(4.0),
                ),
                texture: texture.clone(),
                height: f64::from(track.bed_height()),
                width: look.map_or(0.9, |look| f64::from(look.width.abs())),
                slope: look.map_or(0.9, |look| f64::from(look.slope.abs())),
            });
            let kind = bed.as_ref().and_then(|bed| match options.sleepers {
                Sleepers::None => None,
                // a track with models of sleepers has some, whatever its ballast is called
                Sleepers::ByBallast(otherwise) => (SleeperKind::guess(&bed.texture))
                    .or_else(|| textures(&bed.texture).sleepers)
                    .or(otherwise)
                    .or_else(|| {
                        track
                            .sleepers
                            .as_ref()
                            .map(|own| SleeperKind::of_model(&own.model))
                    }),
            });
            let visible = texture(0).is_some();
            let state = |path: usize| {
                options
                    .wear
                    .unwrap_or_else(|| Wear::guess(texture(path).or(texture(0)).unwrap_or(""), track.quality))
            };
            if !switch {
                for (end, stop) in source.buffer_stops.iter().enumerate() {
                    let stop = stop
                        .as_ref()
                        .and_then(|stop| Definition::from_attribute(stop).ok());
                    wanted_stops.extend(stop.map(|stop| (world.rails.len(), end, stop)));
                }
            }
            let settles = track.is_uneven() || network.live[index].buckle.is_some();
            world.index.insert(id, world.rails.len());
            world.rails.push(Rail {
                id,
                name: track.name.clone(),
                switch,
                gauge,
                paths: track.paths.clone(),
                links: [[None; 2]; 2],
                turns_right: track.turns_right,
                visible,
                cut: visible
                    && match options.crossings {
                        Crossings::Whole => false,
                        Crossings::Marked => !switch || track.switch.frogs,
                        Crossings::Everywhere => true,
                    },
                movable_nose: track.switch.movable_nose,
                blades: track.switch.blades.unwrap_or_default(),
                joints: f64::from(track.joint_distance),
                shape,
                wear: [state(0), state(1)],
                beams: kind.filter(|_| visible).map(|kind| Beams {
                    kind,
                    half: 0.5 * gauge + RAIL_REACH + rules::BEAM_OVERHANG,
                }),
                bed: bed.filter(|_| options.ballast),
                blend: [
                    source.blend_rails.map(|end| end.unwrap_or(options.wear_passing)),
                    source.blend_trackbed.map(|end| end.unwrap_or(0.0)),
                ],
                settles,
                low: Default::default(),
                high: Default::default(),
            });
        }
        for rail in &mut world.rails {
            let links = network.live[rail.id.index()].links;
            rail.links = links.map(|ends| {
                ends.map(|link| link.and_then(|link| Some((*world.index.get(&link.track)?, link))))
            });
        }
        // the ballast of a switch often has a texture of its own, which tells nothing: its timbers are as the sleepers beside it
        let beside: Vec<Option<SleeperKind>> = (world.rails.iter())
            .map(|rail| {
                let bare = rail.switch && rail.beams.is_none() && rail.bed.is_some() && rail.visible;
                let links = rail.links.iter().flatten().flatten();
                let mut kinds = links.filter_map(|(other, _)| world.rails[*other].beams.map(|own| own.kind));
                kinds
                    .next()
                    .filter(|_| bare && options.sleepers != Sleepers::None)
            })
            .collect();
        for (rail, kind) in world.rails.iter_mut().zip(beside) {
            if let Some(kind) = kind {
                let half = 0.5 * rail.gauge + RAIL_REACH + rules::BEAM_OVERHANG;
                rail.beams = Some(Beams { kind, half });
            }
        }
        world.shapes = shapes.iter().map(RailShape::new).collect();
        world.ground = world
            .rails
            .iter()
            .any(|rail| rail.settles)
            .then(|| Arc::new(network.clone()));
        world.arrange();
        let mut stops: HashMap<usize, Vec<stops::Stop>> = HashMap::new();
        for (track, end, stop) in wanted_stops {
            stops
                .entry(track)
                .or_default()
                .extend(world.stop(track, end, &stop));
        }
        let chunks = chunks(&world, options.chunk);
        Self {
            world,
            options,
            chunks,
            stops,
        }
    }

    /// The options it was made with.
    pub fn options(&self) -> &Options {
        &self.options
    }

    /// The chunks, by their number.
    pub fn chunks(&self) -> &[ChunkPlan] {
        &self.chunks
    }

    /// Builds a chunk. An unknown one is empty.
    pub fn build(&self, chunk: ChunkId, level: Level) -> Chunk {
        self.build_on(chunk, level, &|_| None)
    }

    /// The same over a ground: the ballast between the beams lies deeper than sceneries reckon with, and isn't let sink into the ground.
    pub fn build_on(&self, chunk: ChunkId, level: Level, ground: Ground<'_>) -> Chunk {
        let Some(plan) = self.chunks.get(chunk.0 as usize) else {
            return Chunk::default();
        };
        let world = &self.world;
        let mut built = Chunk {
            origin: plan.centre,
            ..Chunk::default()
        };
        let mut meshes: BTreeMap<Surface, Mesh> = BTreeMap::new();
        let mut places: BTreeMap<Shape, Vec<Mat4>> = BTreeMap::new();
        for (track, stretch) in &plan.stretches {
            let (track, stretch) = (*track, *stretch);
            let rail = &world.rails[track];
            if rail.visible {
                let mut layer = Layer::new(world, track, level, stretch, built.origin);
                layer.rails();
                meshes.entry(Surface::Steel).or_default().append(&layer.mesh);
                if rail.switch {
                    built.switches.push(rail.id);
                }
            }
            if let Some(bed) = world.ballast(track, level, stretch, built.origin, ground) {
                let plain = bed.passing.is_empty();
                match built.ballast.iter_mut().find(|other| {
                    let same = other.texture == bed.texture && other.beams == bed.beams;
                    plain && other.passing.is_empty() && same
                }) {
                    Some(other) => other.mesh.append(&bed.mesh),
                    None => built.ballast.push(bed),
                }
            }
            if level != Level::Far {
                self.place_beams(track, stretch, level, built.origin, &mut places);
            }
            for stop in self.stops.get(&track).into_iter().flatten() {
                let first =
                    stop.origin.distance(rail.paths[0].end(0)) < stop.origin.distance(rail.paths[0].end(1));
                if if first {
                    stretch.from <= 0.0
                } else {
                    stretch.to >= rail.length(0)
                } {
                    for (surface, mesh) in world.stop_meshes(stop, level, built.origin) {
                        meshes.entry(surface).or_default().append(&mesh);
                    }
                }
            }
        }
        built.batches = meshes
            .into_iter()
            .filter(|(_, mesh)| !mesh.indices.is_empty())
            .collect();
        built.places = places
            .into_iter()
            .map(|(shape, at)| Places { shape, at })
            .collect();
        built
    }

    fn place_beams(
        &self,
        track: usize,
        stretch: Stretch,
        level: Level,
        origin: DVec3,
        places: &mut BTreeMap<Shape, Vec<Mat4>>,
    ) {
        let world = &self.world;
        let rail = &world.rails[track];
        let mut put = |shape: Shape, at: DMat4| {
            let at = DMat4::from_translation(-origin) * at;
            places.entry(shape).or_default().push(at.as_mat4());
        };
        let Some(beams) = rail.beams else { return };
        let laid = world.beams(track);
        let near: Vec<usize> = if level == Level::Near {
            let mut near = world.near(track, 6.0);
            near.push(track);
            near
        } else {
            Vec::new()
        };
        let mut parts = Vec::new();
        for beam in laid.beams.get(&track).into_iter().flatten() {
            if !rail.switch && !(stretch.from..stretch.to).contains(&beam.at) {
                continue;
            }
            let mut beam = *beam;
            if rail.settles {
                let (at, across) = world.station(track, beam.path, beam.at);
                let moved = |point: DVec3| point + world.settle(track, beam.path, beam.at, at, across, point);
                (beam.from, beam.to) = (moved(beam.from), moved(beam.to));
            }
            let Some((x, y, z)) = fastenings::axes(&beam) else {
                continue;
            };
            let length = beam.from.distance(beam.to);
            let shape = if beam.plain {
                Shape::Sleeper(beams.kind)
            } else {
                Shape::Bearer(beams.kind)
            };
            put(
                shape,
                DMat4::from_cols(
                    (x * length).extend(0.0),
                    y.extend(0.0),
                    z.extend(0.0),
                    (0.5 * (beam.from + beam.to)).extend(1.0),
                ),
            );
            if level == Level::Near {
                world.fastenings(&beam, beams.kind, &near, &mut parts);
            }
        }
        parts.into_iter().for_each(|(shape, at)| put(shape, at));
        if level == Level::Near {
            for joint in world.joints(track, stretch.from, stretch.to) {
                if joint >= stretch.to || joint > rail.length(0) - 0.6 {
                    continue;
                }
                let (point, across) = world.station(track, 0, joint);
                let (sin, cos) = f64::from(rail.paths[0].roll_at(joint)).sin_cos();
                let height = world.shape(track).size.height / 0.172;
                for side in [-1.0, 1.0] {
                    let x = (across * cos - DVec3::Y * sin) * side;
                    let y = across * sin + DVec3::Y * cos;
                    let mut at = point + x * (0.5 * rail.gauge);
                    at += world.settle(track, 0, joint, point, across, at);
                    put(
                        Shape::Fishplates,
                        DMat4::from_cols(
                            x.extend(0.0),
                            (y * height).extend(0.0),
                            x.cross(y).extend(0.0),
                            at.extend(1.0),
                        ),
                    );
                }
            }
        }
    }

    /// What moves with a switch: its blades and a movable nose, as they lie now, against an origin. To be made anew while
    /// [`Blades::moving`].
    pub fn moving(&self, switch: TrackId, blades: &Blades, level: Level, origin: DVec3) -> Mesh {
        let Some(track) = self
            .world
            .index
            .get(&switch)
            .copied()
            .filter(|track| self.world.rails[*track].visible)
        else {
            return Mesh::default();
        };
        let whole = Stretch { from: -1e9, to: 1e9 };
        let mut layer = Layer::new(&self.world, track, level, whole, origin);
        let [outer, inner] = blades.offsets();
        let throw = f64::from(crate::state::THROW);
        let opened = |by: f32| f64::from(by) / (throw + f64::from(blades.delay.max(0.0)));
        layer.moving(
            [opened(inner), opened(crate::state::THROW - outer)],
            blades.nose_throw(),
        );
        layer.mesh
    }

    /// Takes over tracks which have moved, as [`Effect::Moved`](crate::Effect::Moved) tells of a buckled one. Returns the chunks to build
    /// again.
    pub fn refresh(&mut self, network: &Network, moved: &[TrackId]) -> Vec<ChunkId> {
        let world = &mut self.world;
        let moved: Vec<usize> = moved
            .iter()
            .filter_map(|id| world.index.get(id).copied())
            .collect();
        let mut touched = moved.clone();
        for track in &moved {
            let rail = &mut world.rails[*track];
            let index = rail.id.index();
            if let Some(track) = network.track(rail.id) {
                rail.paths.clone_from(&track.paths);
                rail.settles = track.is_uneven() || network.live[index].buckle.is_some();
            }
            touched.extend(world.near(*track, 30.0));
        }
        if !moved.is_empty() {
            world.ground = world
                .rails
                .iter()
                .any(|rail| rail.settles)
                .then(|| Arc::new(network.clone()));
            world.arrange();
        }
        touched.sort_unstable();
        touched.dedup();
        let holds = |plan: &ChunkPlan| {
            plan.stretches
                .iter()
                .any(|(track, _)| touched.binary_search(track).is_ok())
        };
        (self.chunks.iter().enumerate())
            .filter(|(_, plan)| holds(plan))
            .map(|(index, _)| ChunkId(index as u32))
            .collect()
    }
}

/// The tracks in squares, long ones in stretches.
fn chunks(world: &World, side: f64) -> Vec<ChunkPlan> {
    let side = if side.is_finite() {
        side.clamp(32.0, 2000.0)
    } else {
        128.0
    };
    let mut squares: BTreeMap<(i64, i64), ChunkPlan> = BTreeMap::new();
    for (track, rail) in world.rails.iter().enumerate() {
        if !rail.visible && rail.bed.is_none() {
            continue;
        }
        let length = rail.length(0);
        let count = if rail.switch {
            1
        } else {
            (length / STRETCH).ceil().clamp(1.0, 2000.0) as usize
        };
        for i in 0..count {
            let at = |i: usize| length * i as f64 / count as f64;
            let stretch = if count == 1 {
                Stretch { from: -1e9, to: 1e9 }
            } else {
                Stretch {
                    from: if i == 0 { -1e9 } else { at(i) },
                    to: if i + 1 == count { 1e9 } else { at(i + 1) },
                }
            };
            let ends = [at(i), at(i + 1)].map(|d| rail.paths[0].point_at(d));
            let middle = rail.paths[0].point_at(0.5 * (at(i) + at(i + 1)));
            let square = (in_plan(middle) / side).floor();
            let plan = squares
                .entry((square.x as i64, square.y as i64))
                .or_insert_with(|| ChunkPlan {
                    centre: DVec3::ZERO,
                    radius: 0.0,
                    length: 0.0,
                    stretches: Vec::new(),
                });
            let added = if rail.switch {
                length + rail.length(1)
            } else {
                length / count as f64
            };
            // the middle by the lengths, the radius once that is known
            plan.centre += added * (0.5 * middle + 0.25 * (ends[0] + ends[1]));
            plan.length += added;
            plan.stretches.push((track, stretch));
        }
    }
    let mut chunks: Vec<ChunkPlan> = squares.into_values().collect();
    for plan in &mut chunks {
        plan.centre /= plan.length.max(1e-6);
        for (track, stretch) in &plan.stretches {
            for path in &world.rails[*track].paths {
                let (from, to) = (stretch.from.max(0.0), stretch.to.min(path.length()));
                for point in [from, 0.5 * (from + to), to].map(|d| path.point_at(d)) {
                    // and as much as the ballast is wide
                    plan.radius = plan.radius.max(point.distance(plan.centre) + 5.0);
                }
            }
        }
    }
    chunks
}

/// Makes sure that chunks can be built on other threads.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Look>();
};
