// SPDX-License-Identifier: MPL-2.0
//! What of a scenery is on the graphics card, and how it gets there.
//!
//! The [`Stage`] keeps the squares around the camera: it gives the work of making them to other threads, takes what they made in
//! small helpings, so that no picture waits, and lets go of what is far away. The renderer asks for the models and textures it
//! sees, and gets them the same way.

pub mod book;
pub mod jobs;
pub mod land;
pub mod lights;
pub mod objects;
pub mod people;
pub mod pick;
pub mod sky;
pub mod trains;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{Frame, TrackId};
use rsz_render::frame::{Instance, Lamp, LampShape, Shelter};
use rsz_render::{
    Gpu, MaterialId, ModelId, PreparedModel, PreparedTexture, Renderer, SectionId, TextureId, Wanted,
};
use rsz_scenery::Lines as SceneryLines;
use rsz_track::Network;
use rsz_vfs::UserDir;
use rsz_walk::VehicleWalk;

use crate::content::Content;
use crate::content::footing::{self, Footing, ModelGrid, WalkPiece};
use crate::content::ground::{Square, square_of};
use crate::content::materials::MaterialSpec;
use crate::content::models::{LoadedModel, ModelInfo, Purpose, load, prepare};
use crate::content::vehicle::VehicleKind;
use crate::world::runner::Order;
use crate::world::scene::Scene;
use book::Book;
use jobs::Jobs;
use land::{Cell, GroundPart, Lines, TrackMaterials, TrackPart, cell_distance, distance_to};
use lights::Around;
use objects::{Objects, SkinKey};
use trains::Trains;

/// The ground one walks on is kept this far around the player, metres.
const WALK_NEAR: f64 = 110.0;
/// And let go of at this distance.
const WALK_FAR: f64 = 190.0;
/// Vehicles get the form people walk in this far from the player, metres.
const FORM_NEAR: f64 = 260.0;
/// Whatever is kept is let go of a little farther away than it is loaded, so that a step back and forth costs nothing.
const SLACK: f64 = 1.15;
/// A helping of finished work for a picture, seconds.
const HELPING: f64 = 0.003;
/// Blades of switches are drawn this near, metres.
const BLADES: f64 = 300.0;

/// How far the scenery is kept, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// The ground.
    pub ground: f64,
    /// Tracks and wires.
    pub tracks: f64,
    /// Models.
    pub objects: f64,
}

impl Reach {
    /// For a level of quality, 0 to 3, and a factor of the player.
    pub fn of(quality: rsz_render::Quality, detail: f32) -> Self {
        let (ground, tracks, objects) = match quality {
            rsz_render::Quality::Low => (2500.0, 1200.0, 900.0),
            rsz_render::Quality::Medium => (4000.0, 2000.0, 1500.0),
            rsz_render::Quality::High => (6000.0, 3000.0, 2400.0),
            rsz_render::Quality::Ultra => (9000.0, 4500.0, 4000.0),
        };
        let factor = f64::from(detail).clamp(0.3, 3.0).sqrt();
        Self {
            ground: ground * factor,
            tracks: tracks * factor,
            objects: objects * factor,
        }
    }
}

/// Where a model of the renderer comes from.
#[derive(Clone)]
enum Source {
    /// A model of the scenery, by its path and the folder of its materials.
    Scenery(Arc<str>, Arc<str>),
    /// One of a vehicle.
    Vehicle(Arc<VehicleKind>, Arc<str>),
    Ground(Square),
    Tracks(Cell),
    Blades(TrackId),
}

/// What comes back from the other threads.
enum Answer {
    /// Read, but not ready yet: its materials have to be made here first.
    Read(ModelId, LoadedModel, Source),
    Ready(ModelId, PreparedModel),
    NoModel(ModelId),
    Texture(TextureId, Option<PreparedTexture>),
    Ground(Square, Vec<GroundPart>),
    Tracks(Cell, Box<TrackPart>),
    Blades(TrackId, u32, Option<(PreparedModel, DVec3)>),
    Skins(Vec<(SkinKey, [Option<Arc<MaterialSpec>>; 4])>),
    Walk(WalkPiece),
    Form(Arc<VehicleKind>, Arc<VehicleWalk>),
}

/// A square of something, on its way or there.
enum Kept<T> {
    Asked,
    There(T),
}

struct GroundSquare {
    parts: Vec<(ModelId, DVec3, f32, f32, Option<SectionId>)>,
}

struct TrackCell {
    bed: Option<SectionId>,
    steel: Option<(ModelId, DVec3)>,
    steel_section: Option<SectionId>,
}

struct Switch {
    version: u32,
    model: Option<ModelId>,
    place: DVec3,
}

/// Everything of the scenery and its trains which is drawn.
pub struct Stage {
    content: Arc<Content>,
    reach: Reach,
    jobs: Jobs<Answer>,
    book: Book,
    ground_materials: Arc<Vec<MaterialId>>,
    track_materials: TrackMaterials,
    grey: MaterialId,
    lines: Arc<Lines>,
    grid: Arc<ModelGrid>,
    sources: HashMap<ModelId, Source>,
    infos: HashMap<ModelId, Arc<ModelInfo>>,
    ground: HashMap<Square, Kept<GroundSquare>>,
    ground_squares: Vec<Square>,
    tracks: HashMap<Cell, Kept<TrackCell>>,
    objects: Objects,
    trains: Trains,
    network: Arc<Network>,
    track_state: Option<Arc<rsz_track::State>>,
    switches: HashMap<TrackId, Switch>,
    walk: HashMap<footing::Cell, Option<Arc<Footing>>>,
    forms: HashMap<usize, bool>,
    form_cache: Option<UserDir>,
    orders: Vec<Order>,
    instances: Vec<Instance>,
    lamps: Vec<Lamp>,
    shelters: Vec<Shelter>,
    /// The place the squares were looked through for last.
    looked_from: Option<DVec3>,
    /// The most work there was at a time since the count began, for a progress.
    most_waiting: usize,
}

impl Stage {
    /// Makes ready what a scenery needs: its materials are known at once, their textures come when they are seen.
    pub fn new(
        content: Arc<Content>,
        renderer: &mut Renderer,
        reach: Reach,
        form_cache: Option<UserDir>,
    ) -> Self {
        renderer.scenery.clear();
        let mut book = Book::default();
        let resources = &mut renderer.resources;
        let ground_materials = content
            .ground
            .surfaces
            .iter()
            .zip(&content.ground_materials)
            .map(|(surface, spec)| book.ground(resources, surface, spec.as_ref()))
            .collect();
        let grey = book.colour(resources, [0.42, 0.40, 0.37]);
        let track_materials = content
            .track_materials
            .iter()
            .filter_map(|(name, spec)| Some((name.clone(), book.material(resources, spec.as_ref()?))))
            .collect();
        Self {
            reach,
            jobs: Jobs::new(Jobs::<Answer>::usual_count()),
            book,
            ground_materials: Arc::new(ground_materials),
            track_materials: Arc::new(track_materials),
            grey,
            lines: Arc::new(Lines::new(&content)),
            grid: Arc::new(ModelGrid::new(&content.places.models)),
            sources: HashMap::new(),
            infos: HashMap::new(),
            ground: HashMap::new(),
            ground_squares: content.ground.squares().collect(),
            tracks: HashMap::new(),
            objects: Objects::new(&content),
            trains: Trains::default(),
            network: Arc::new(content.network.clone()),
            track_state: None,
            switches: HashMap::new(),
            walk: HashMap::new(),
            forms: HashMap::new(),
            form_cache,
            orders: Vec::new(),
            instances: Vec::new(),
            lamps: Vec::new(),
            shelters: Vec::new(),
            looked_from: None,
            most_waiting: 0,
            content,
        }
    }

    /// The scenery it shows.
    pub fn content(&self) -> &Arc<Content> {
        &self.content
    }

    /// Another reach from now on.
    pub fn set_reach(&mut self, reach: Reach) {
        self.reach = reach;
        self.looked_from = None;
    }

    /// What the walking has to be told since this was asked last.
    pub fn take_orders(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.orders)
    }

    /// The floor under feet in the world.
    pub fn floor(&self, feet: DVec3) -> Option<footing::Floor> {
        self.walk.get(&footing::cell_of(feet))?.as_ref()?.floor(feet)
    }

    /// The height of the floor under feet in the world, where it is known.
    pub fn floor_height(&self, feet: DVec3) -> Option<f64> {
        self.walk.get(&footing::cell_of(feet))?.as_ref()?.height(feet)
    }

    /// Whether the ground around a place can be walked on already.
    pub fn is_walkable(&self, place: DVec3) -> bool {
        self.walk
            .get(&footing::cell_of(place))
            .is_some_and(Option::is_some)
    }

    /// How much of the work there was is done, 0 to 1, and how much waits.
    pub fn progress(&mut self) -> (f64, usize) {
        let waiting = self.jobs.waiting();
        self.most_waiting = self.most_waiting.max(waiting);
        let share = 1.0 - waiting as f64 / self.most_waiting.max(1) as f64;
        (share, waiting)
    }

    /// The models of the frame which aren't a part of the scenery at rest.
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// The lamps of vehicles and of the world.
    pub fn lamps(&self) -> &[Lamp] {
        &self.lamps
    }

    /// The places the rain doesn't get into.
    pub fn shelters(&self) -> &[Shelter] {
        &self.shelters
    }

    /// Brings everything to a scene seen from `eye`. `dt` is the time of the world since the last picture. `patient` lets it take as
    /// long as it needs for all that is finished, behind a loading screen.
    pub fn update(
        &mut self,
        renderer: &mut Renderer,
        scene: &Scene,
        eye: DVec3,
        around: Around,
        dt: f32,
        patient: bool,
    ) {
        self.take_answers(renderer, patient);
        self.serve(renderer);
        let feet = scene
            .player
            .and_then(|player| Some(scene.pose(player.frame)?.to_parent(player.feet)))
            .unwrap_or(eye);
        self.keep_walkable(scene, feet);
        if self.looked_from.is_none_or(|last| last.distance(eye) > 20.0) {
            self.looked_from = Some(eye);
            self.keep_ground(renderer, eye);
            self.keep_tracks(renderer, eye);
            self.objects.keep(eye, self.reach.objects);
        }
        self.follow_tracks(scene, eye);
        self.instances.clear();
        self.lamps.clear();
        self.shelters.clear();
        let view = objects::View {
            content: &self.content,
            infos: &self.infos,
            sources: &mut self.sources,
            scene,
            eye,
            around,
            dt,
        };
        let skins = self.objects.update(renderer, view, &mut self.instances);
        self.ask_skins(skins);
        self.add_switches(eye);
        let view = trains::View {
            content: &self.content,
            infos: &self.infos,
            sources: &mut self.sources,
            book: &mut self.book,
            scene,
            eye,
        };
        self.trains.add(
            renderer,
            view,
            &mut self.instances,
            &mut self.lamps,
            &mut self.shelters,
        );
        for lamp in scene.lamps.iter() {
            self.lamps.extend(trains::lamp(lamp, &rsz_core::Pose::IDENTITY));
        }
    }

    /// Asks the other threads for what the renderer asked for.
    fn serve(&mut self, renderer: &mut Renderer) {
        let compressed = renderer.resources.compressed();
        for request in renderer.resources.take_requests() {
            match request.wanted {
                Wanted::Texture(id, colour) => {
                    let content = Arc::clone(&self.content);
                    // what is near is seen in full, and models come before textures
                    let rank = request.distance + 5.0;
                    self.jobs.give(rank, move || {
                        Some(Answer::Texture(
                            id,
                            read_texture(&content, &request.name, colour, compressed),
                        ))
                    });
                }
                Wanted::Model(id) => match self.sources.get(&id).cloned() {
                    Some(source) => self.ask_model(id, source, request.distance),
                    None => renderer.resources.model_missing(id),
                },
            }
        }
    }

    fn ask_model(&mut self, id: ModelId, source: Source, rank: f32) {
        let content = Arc::clone(&self.content);
        match source {
            Source::Scenery(path, folder) => self.jobs.give(rank, move || {
                let source = Source::Scenery(Arc::clone(&path), Arc::clone(&folder));
                Some(match footing::scenery_model(&content, &path, &folder) {
                    Some(loaded) => Answer::Read(id, loaded, source),
                    None => Answer::NoModel(id),
                })
            }),
            Source::Vehicle(kind, path) => self.jobs.give(rank, move || {
                let files = &content.files;
                let moves = |name: &str| kind.moves(name);
                let known = content.shelf.get(&path).map(Ok);
                let loaded = known.unwrap_or_else(|| {
                    let purpose = Purpose::Vehicle(&moves);
                    load(
                        files,
                        &content.materials,
                        &path,
                        &kind.folder,
                        purpose,
                        &content.diagnostics,
                    )
                });
                Some(match loaded {
                    Ok(loaded) => {
                        content.shelf.put(&path, &loaded);
                        let source = Source::Vehicle(Arc::clone(&kind), Arc::clone(&path));
                        Answer::Read(id, loaded, source)
                    }
                    Err(error) => {
                        tracing::warn!("{error}");
                        Answer::NoModel(id)
                    }
                })
            }),
            // thrown out of the memory of the card and seen again: the whole square is made anew
            Source::Ground(square) => self.ask_ground(square, rank),
            Source::Tracks(cell) => self.ask_tracks(cell, rank),
            Source::Blades(track) => {
                if let Some(switch) = self.switches.get_mut(&track) {
                    switch.version += 1;
                    let version = switch.version;
                    self.ask_blades(track, version, rank);
                }
            }
        }
    }

    fn ask_skins(&mut self, skins: Vec<SkinKey>) {
        for some in skins.chunks(32) {
            let (content, some) = (Arc::clone(&self.content), some.to_vec());
            self.jobs.give(-2.0, move || {
                let found = some.into_iter().map(|key| {
                    let specs = content.materials.skins(&key.0, &key.1);
                    (key, specs)
                });
                Some(Answer::Skins(found.collect()))
            });
        }
    }

    fn ask_ground(&mut self, square: Square, rank: f32) {
        let (content, materials) = (Arc::clone(&self.content), Arc::clone(&self.ground_materials));
        self.jobs.give(rank, move || {
            Some(Answer::Ground(
                square,
                land::ground_parts(&content, &materials, square),
            ))
        });
    }

    fn ask_tracks(&mut self, cell: Cell, rank: f32) {
        let (content, lines) = (Arc::clone(&self.content), Arc::clone(&self.lines));
        let (materials, grey) = (Arc::clone(&self.track_materials), self.grey);
        self.jobs.give(rank, move || {
            let part = land::track_part(&content, &lines, &materials, grey, cell);
            Some(Answer::Tracks(cell, Box::new(part)))
        });
    }

    fn ask_blades(&mut self, track: TrackId, version: u32, rank: f32) {
        let (content, network) = (Arc::clone(&self.content), Arc::clone(&self.network));
        let (materials, grey) = (Arc::clone(&self.track_materials), self.grey);
        self.jobs.give(rank, move || {
            let made = land::blades(&content, &network, &materials, grey, track);
            Some(Answer::Blades(track, version, made))
        });
    }

    fn take_answers(&mut self, renderer: &mut Renderer, patient: bool) {
        let start = Instant::now();
        let most = Duration::from_secs_f64(if patient { 0.05 } else { HELPING });
        while let Some(answer) = self.jobs.answer() {
            self.take(renderer, answer);
            if start.elapsed() > most {
                break;
            }
        }
    }

    fn take(&mut self, renderer: &mut Renderer, answer: Answer) {
        let resources = &mut renderer.resources;
        match answer {
            Answer::Read(id, loaded, source) => {
                let named = self.book.of_model(resources, &loaded);
                let info = Arc::clone(&loaded.info);
                if self.infos.insert(id, Arc::clone(&info)).is_none() && !info.is_still() {
                    self.objects.is_lively(&mut renderer.scenery, id);
                }
                let content = Arc::clone(&self.content);
                // it was seen a moment ago: before anything new
                self.jobs.give(-1.0, move || {
                    let alone = |name: &str| match &source {
                        Source::Scenery(path, _) => content.places.is_moved(path, name),
                        Source::Vehicle(kind, _) => kind.moves(name),
                        _ => false,
                    };
                    Some(Answer::Ready(id, prepare(&loaded, &named, &alone)))
                });
            }
            Answer::Ready(id, model) => resources.supply_model(id, model),
            Answer::NoModel(id) => resources.model_missing(id),
            Answer::Texture(id, Some(texture)) => resources.supply_texture(id, texture),
            Answer::Texture(id, None) => resources.texture_missing(id),
            Answer::Ground(square, parts) => self.take_ground(renderer, square, parts),
            Answer::Tracks(cell, part) => self.take_tracks(renderer, cell, *part),
            Answer::Blades(track, version, made) => {
                let Some(switch) = self.switches.get_mut(&track) else {
                    return;
                };
                if switch.version != version {
                    return;
                }
                if let Some((model, place)) = made {
                    let id = resources.model(&format!("blades/{}", track.0));
                    self.sources.insert(id, Source::Blades(track));
                    resources.supply_model(id, model);
                    (switch.model, switch.place) = (Some(id), place);
                }
            }
            Answer::Skins(skins) => {
                for (key, specs) in skins {
                    let made = self.book.skins(resources, &specs);
                    self.objects.set_skin(key, made);
                }
            }
            Answer::Walk(piece) => {
                if let Some(slot) = self.walk.get_mut(&piece.cell) {
                    *slot = Some(piece.footing);
                    self.orders
                        .push(Order::Ground(footing::chunk_id(piece.cell), piece.chunk));
                }
            }
            Answer::Form(kind, form) => {
                self.forms.insert(Arc::as_ptr(&kind) as usize, true);
                self.orders.push(Order::Form(kind, form));
            }
        }
    }

    fn keep_ground(&mut self, renderer: &mut Renderer, eye: DVec3) {
        let away = |square: Square| {
            let side = rsz_scenery::CELL;
            distance_to(
                (f64::from(square.0) * side, f64::from(square.1) * side),
                side,
                eye,
            )
        };
        let far = self.reach.ground * SLACK;
        self.ground.retain(|square, kept| {
            let stays = away(*square) < far;
            if !stays && let Kept::There(ground) = kept {
                for (.., section) in &ground.parts {
                    section
                        .iter()
                        .for_each(|section| renderer.scenery.remove(*section));
                }
            }
            stays || matches!(kept, Kept::Asked)
        });
        let wanted: Vec<(Square, f64)> = self
            .ground_squares
            .iter()
            .map(|square| (*square, away(*square)))
            .filter(|(square, away)| *away < self.reach.ground && !self.ground.contains_key(square))
            .collect();
        for (square, away) in wanted {
            self.ground.insert(square, Kept::Asked);
            self.ask_ground(square, away as f32);
        }
        // what is only seen from some distances comes and goes with the camera
        let gpu = renderer.gpu.clone();
        for (square, kept) in &mut self.ground {
            if let Kept::There(ground) = kept {
                show_ranges(&gpu, renderer, ground, away(*square));
            }
        }
    }

    fn take_ground(&mut self, renderer: &mut Renderer, square: Square, parts: Vec<GroundPart>) {
        let mut ground = GroundSquare { parts: Vec::new() };
        let old = self.ground.remove(&square);
        for (number, part) in parts.into_iter().enumerate() {
            let id = renderer
                .resources
                .model(&format!("ground/{}/{}/{number}", square.0, square.1));
            self.sources.insert(id, Source::Ground(square));
            renderer.resources.supply_model(id, part.model);
            // one which was only thrown out of the card's memory still stands in the scenery
            let section = match &old {
                Some(Kept::There(old)) => old.parts.get(number).and_then(|part| part.4),
                _ => None,
            };
            ground
                .parts
                .push((id, part.origin, part.nearest, part.farthest, section));
        }
        let side = rsz_scenery::CELL;
        let corner = (f64::from(square.0) * side, f64::from(square.1) * side);
        let eye = self.looked_from.unwrap_or_default();
        let gpu = renderer.gpu.clone();
        show_ranges(&gpu, renderer, &mut ground, distance_to(corner, side, eye));
        self.ground.insert(square, Kept::There(ground));
    }

    fn keep_tracks(&mut self, renderer: &mut Renderer, eye: DVec3) {
        let far = self.reach.tracks * SLACK;
        self.tracks.retain(|cell, kept| {
            let stays = cell_distance(*cell, eye) < far;
            if !stays && let Kept::There(tracks) = kept {
                for section in [tracks.bed, tracks.steel_section].into_iter().flatten() {
                    renderer.scenery.remove(section);
                }
            }
            stays || matches!(kept, Kept::Asked)
        });
        let cells: HashSet<Cell> = self
            .lines
            .tracks
            .keys()
            .chain(self.lines.wires.keys())
            .copied()
            .collect();
        for cell in cells {
            let away = cell_distance(cell, eye);
            if away < self.reach.tracks && !self.tracks.contains_key(&cell) {
                self.tracks.insert(cell, Kept::Asked);
                self.ask_tracks(cell, away as f32);
            }
        }
        let gpu = renderer.gpu.clone();
        for (cell, kept) in &mut self.tracks {
            if let Kept::There(tracks) = kept {
                show_steel(&gpu, renderer, tracks, cell_distance(*cell, eye));
            }
        }
    }

    fn take_tracks(&mut self, renderer: &mut Renderer, cell: Cell, part: TrackPart) {
        let (gpu, name) = (renderer.gpu.clone(), format!("tracks/{}/{}", cell.0, cell.1));
        let old = match self.tracks.remove(&cell) {
            Some(Kept::There(old)) => Some(old),
            _ => None,
        };
        let bed = renderer.resources.model(&format!("{name}/bed"));
        let steel = renderer.resources.model(&format!("{name}/steel"));
        let mut instances = Vec::new();
        if part.bed.triangles() > 0 {
            self.sources.insert(bed, Source::Tracks(cell));
            renderer.resources.supply_model(bed, part.bed);
            instances.push(land::placed(bed, part.origin, false));
        }
        for (model, skin, places) in part.sleepers {
            let Some((id, skins)) = self.sleeper(renderer, &model, skin.as_deref()) else {
                continue;
            };
            instances.extend(places.into_iter().map(|transform| Instance {
                skins,
                ..Instance::new(0, id, transform)
            }));
        }
        let has_steel = part.steel.triangles() > 0;
        if has_steel {
            self.sources.insert(steel, Source::Tracks(cell));
            renderer.resources.supply_model(steel, part.steel);
        }
        let mut tracks = TrackCell {
            bed: match old {
                Some(TrackCell {
                    bed: Some(section), ..
                }) => Some(section),
                _ => Some(renderer.scenery.add(&gpu, instances, &part.wires)),
            },
            steel: has_steel.then_some((steel, part.origin)),
            steel_section: old.and_then(|old| old.steel_section),
        };
        let eye = self.looked_from.unwrap_or_default();
        show_steel(&gpu, renderer, &mut tracks, cell_distance(cell, eye));
        self.tracks.insert(cell, Kept::There(tracks));
    }

    fn sleeper(
        &mut self,
        renderer: &mut Renderer,
        model: &str,
        skin: Option<&str>,
    ) -> Option<(ModelId, [Option<MaterialId>; 4])> {
        let path: Arc<str> = crate::content::models::model_file(&self.content.files, model)?.into();
        let folder: Arc<str> = crate::content::models::material_folder(model).into();
        let id = renderer.resources.model(&path);
        self.sources
            .entry(id)
            .or_insert_with(|| Source::Scenery(path, Arc::clone(&folder)));
        let specs = skin.map(|skin| self.content.materials.skins(&folder, skin));
        let skins = specs.map_or([None; 4], |specs| {
            self.book.skins(&mut renderer.resources, &specs)
        });
        Some((id, skins))
    }

    /// Takes over the state of the switches, and keeps the blades of those nearby.
    fn follow_tracks(&mut self, scene: &Scene, eye: DVec3) {
        let same = match (&self.track_state, &scene.tracks) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        let mut moved: HashSet<TrackId> = HashSet::new();
        if !same {
            let before = self.track_state.take();
            if let Some(state) = &scene.tracks {
                Arc::make_mut(&mut self.network).restore(state);
                moved.extend(state.tracks.keys());
            } else {
                self.network = Arc::new(self.content.network.clone());
            }
            moved.extend(before.iter().flat_map(|state| state.tracks.keys()));
            self.track_state.clone_from(&scene.tracks);
        }
        let near: Vec<TrackId> = self
            .network
            .near(eye, BLADES)
            .into_iter()
            .filter(|id| {
                let track = self.network.track(*id);
                track
                    .is_some_and(|track| track.kind == rsz_scenery::TrackKind::Switch && track.look.is_some())
            })
            .collect();
        self.switches.retain(|id, _| near.contains(id));
        for id in near {
            let version = match self.switches.get_mut(&id) {
                Some(switch) if !moved.contains(&id) => {
                    let _ = switch;
                    continue;
                }
                Some(switch) => {
                    switch.version += 1;
                    switch.version
                }
                None => {
                    let new = Switch {
                        version: 0,
                        model: None,
                        place: DVec3::ZERO,
                    };
                    self.switches.insert(id, new);
                    0
                }
            };
            self.ask_blades(id, version, 0.0);
        }
    }

    fn add_switches(&mut self, eye: DVec3) {
        for (id, switch) in &self.switches {
            let Some(model) = switch.model.filter(|_| switch.place.distance(eye) < BLADES * 2.0) else {
                continue;
            };
            self.instances.push(Instance {
                id: ids::SWITCH | u64::from(id.0),
                ..land::placed(model, switch.place, true)
            });
        }
    }

    /// Keeps the ground to walk on around the player, and the forms of the vehicles.
    fn keep_walkable(&mut self, scene: &Scene, feet: DVec3) {
        let away = |cell: footing::Cell| {
            let side = footing::SIDE;
            distance_to((f64::from(cell.0) * side, f64::from(cell.1) * side), side, feet)
        };
        let orders = &mut self.orders;
        self.walk.retain(|cell, piece| {
            let stays = away(*cell) < WALK_FAR;
            if !stays && piece.is_some() {
                orders.push(Order::DropGround(footing::chunk_id(*cell)));
            }
            stays
        });
        let (low, high) = (
            footing::cell_of(feet - WALK_NEAR),
            footing::cell_of(feet + WALK_NEAR),
        );
        for x in low.0..=high.0 {
            for z in low.1..=high.1 {
                let away = away((x, z));
                if away < WALK_NEAR && !self.walk.contains_key(&(x, z)) {
                    self.walk.insert((x, z), None);
                    let (content, grid) = (Arc::clone(&self.content), Arc::clone(&self.grid));
                    // who falls through the ground has no use for a nice picture
                    self.jobs.give(away as f32 - 1000.0, move || {
                        Some(Answer::Walk(footing::build(&content, &grid, (x, z))))
                    });
                }
            }
        }
        let riding = match scene.player.map(|player| player.frame) {
            Some(Frame::Vehicle(id)) => Some(id),
            _ => None,
        };
        for vehicle in &scene.vehicles {
            let near = vehicle.motion.pose.position.distance(feet);
            let address = Arc::as_ptr(&vehicle.kind) as usize;
            if (near < FORM_NEAR || riding == Some(vehicle.id)) && !self.forms.contains_key(&address) {
                self.forms.insert(address, false);
                let (content, kind) = (Arc::clone(&self.content), Arc::clone(&vehicle.kind));
                let cache = self.form_cache.clone();
                self.jobs.give(near as f32 - 900.0, move || {
                    let form = trains::form(&content, &kind, cache.as_ref());
                    Some(Answer::Form(kind, Arc::new(form)))
                });
            }
        }
    }

    /// Whether everything to stand on around the player is there, with the vehicles beside them.
    pub fn is_ready_to_walk(&self) -> bool {
        self.walk.values().all(Option::is_some) && self.forms.values().all(|there| *there)
    }
}

/// Numbers of things for the renderer, so that no two have the same.
pub(crate) mod ids {
    pub const OBJECT: u64 = 1 << 40;
    pub const LETTER: u64 = 1 << 41;
    pub const VEHICLE: u64 = 1 << 42;
    pub const PERSON: u64 = 1 << 43;
    pub const SWITCH: u64 = 1 << 44;
}

fn show_ranges(gpu: &Gpu, renderer: &mut Renderer, ground: &mut GroundSquare, away: f64) {
    for (id, origin, nearest, farthest, section) in &mut ground.parts {
        // the farthest corner of the square decides whether it is all too near
        let across = rsz_scenery::CELL * std::f64::consts::SQRT_2;
        let seen =
            away <= f64::from(*farthest) && (*nearest <= 0.0 || away + across * 0.5 > f64::from(*nearest));
        match (seen, *section) {
            (true, None) => {
                *section = Some(
                    renderer
                        .scenery
                        .add(gpu, vec![land::placed(*id, *origin, false)], &[]),
                );
            }
            (false, Some(old)) => {
                renderer.scenery.remove(old);
                *section = None;
            }
            _ => {}
        }
    }
}

fn show_steel(gpu: &Gpu, renderer: &mut Renderer, tracks: &mut TrackCell, away: f64) {
    let seen = away
        < if tracks.steel_section.is_some() {
            land::STEEL * SLACK
        } else {
            land::STEEL
        };
    match (seen, tracks.steel, tracks.steel_section) {
        (true, Some((id, origin)), None) => {
            tracks.steel_section = Some(
                renderer
                    .scenery
                    .add(gpu, vec![land::placed(id, origin, true)], &[]),
            );
        }
        (false, _, Some(old)) => {
            renderer.scenery.remove(old);
            tracks.steel_section = None;
        }
        _ => {}
    }
}

fn read_texture(
    content: &Content,
    name: &str,
    colour: rsz_texture::ColorSpace,
    compressed: bool,
) -> Option<PreparedTexture> {
    let path = rsz_texture::TextureName::parse(name).map_or(name.to_owned(), |name| name.path.to_owned());
    let file = content.files.find(&path)?;
    let options = rsz_texture::Options {
        color: colour,
        ..rsz_texture::Options::default()
    };
    let loaded = rsz_texture::load_file(&file.disk_path(), &options)
        .map_err(|error| tracing::warn!("{path}: {error}"))
        .ok()?;
    PreparedTexture::new(loaded.texture, compressed, colour)
        .map_err(|error| tracing::warn!("{path}: {error}"))
        .ok()
}

/// The lines written into a scenery, as wires for the card.
pub(crate) fn scenery_wires(lines: &SceneryLines, wires: &mut Vec<rsz_render::frame::Wire>) {
    let colour = Vec3::from(lines.look.colour)
        .clamp(Vec3::ZERO, Vec3::ONE)
        .powf(2.2);
    for ends in lines.points.as_chunks::<2>().0 {
        let [from, to] = ends.map(|point| lines.origin + Vec3::from(point).as_dvec3());
        wires.push(rsz_render::frame::Wire {
            from,
            to,
            // so many pixels wide in the original; that is about this from where one looks at them
            thickness: 0.015 * lines.look.width.clamp(1.0, 10.0),
            colour,
            nearest: lines.look.range_min,
        });
    }
}

/// A cone for the renderer.
pub(crate) fn cone(direction: Vec3, angle: f32) -> LampShape {
    LampShape::Cone {
        direction,
        inner: angle * 0.6,
        outer: angle,
    }
}
