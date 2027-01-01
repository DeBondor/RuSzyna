// SPDX-License-Identifier: MPL-2.0
//! What of a scenery is on the graphics card, and how it gets there.
//!
//! The [`Stage`] keeps the squares around the camera: it gives the work of making them to other threads, takes what they made in
//! small helpings, so that no picture waits, and lets go of what is far away. The renderer asks for the models and textures it
//! sees, and gets them the same way.

pub mod book;
pub mod controls;
pub mod effects;
pub mod far;
pub mod figures;
pub mod globe;
pub mod jobs;
pub mod land;
pub mod lights;
pub mod line;
pub mod objects;
pub mod people;
pub mod pick;
mod rooms;
pub mod sky;
mod squares;
pub mod trains;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{Frame, InstanceId, TrackId};
use rsz_render::avatar::{Avatar, Figure};
use rsz_render::dust::LineDust;
use rsz_render::frame::{Instance, Lamp, LampShape, Shelter};
use rsz_render::nature::{Ground, NatureInput, TrackPassing};
use rsz_render::{
    Gpu, Laps, MaterialId, ModelId, PreparedModel, PreparedTexture, Renderer, SectionId, TextureId, Wanted,
};
use rsz_scenery::Lines as SceneryLines;
use rsz_texture::Image;
use rsz_track::Blades;
use rsz_track::catenary::Detail;
use rsz_track::look::{ChunkId, Level};
use rsz_vehicle::own_wipers::has_own;
use rsz_vfs::UserDir;
use rsz_walk::VehicleWalk;
use rsz_walk::ground::GroundChunk;

use crate::content::Content;
use crate::content::footing::{self, Footing, ModelGrid, WalkPiece};
use crate::content::materials::{MaterialSpec, texture_file};
use crate::content::models::{LoadedModel, ModelInfo, Purpose, load, prepare};
use crate::content::stones;
use crate::content::vehicle::VehicleKind;
use crate::displays::Asked;
use crate::world::runner::Order;
use crate::world::scene::{ModelChange, Scene, VehicleModel};
use book::Book;
use controls::Controls;
use effects::Effects;
use effects::glass::{GlassOfCab, MarkMaterials, marks_of};
use effects::known::{Known, dress_glass, is_wet, mark_whole};
use effects::wipers::WiperShelf;
use figures::{Figures, Look as PersonLook};
use jobs::Jobs;
use land::{Cell, GroundPart, Lines, Plot, TrackMaterials, TrackPart, cell_distance, distance_to};
use lights::Around;
use line::ahead::Ahead;
use line::built::{self, Built};
use line::dust;
use line::growth::{self, Growth, Piece};
use line::laid::{self, Laid};
use line::lamps;
use line::levers::Levers;
use line::rails::{self, Rails};
use line::warmth;
use line::wires::Wires;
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
    /// The level it is of.
    pub quality: rsz_render::Quality,
    /// Rails, sleepers and fastenings in 3D. Nothing: as the original draws them.
    pub rails: Option<rails::Reach>,
    /// What lies along curves: platforms, walls, fences. Nothing: it isn't drawn.
    pub laid: Option<laid::Reach>,
    /// Blades of grass on sceneries which know nothing of them. Nothing: none.
    pub grass: Option<f64>,
    /// The ground goes on up to the horizon, coarser.
    pub far: bool,
    /// How many small animals there are.
    pub animals: rsz_wildlife::Budget,
    /// The air the sky is seen through.
    pub air: sky::Air,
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
            quality,
            rails: rails::Reach::of(quality, factor),
            laid: Some(laid::Reach::of(quality, factor, tracks * factor)),
            grass: None,
            far: false,
            animals: crate::settings::fine::animals("", quality),
            air: sky::Air::default(),
        }
    }
}

impl Reach {
    /// How far each detail goes of what was built along the line.
    fn built(&self) -> built::Reach {
        let factor = self.tracks / 3000.0;
        built::Reach {
            near: 60.0 * factor,
            middle: 250.0 * factor,
            far: self.tracks,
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
    /// The body of a vehicle whose cab the player is in: its glass gets wet, too.
    Body(Arc<VehicleKind>, Arc<str>),
    Ground(Plot),
    Tracks(Cell),
    Rails(ChunkId),
    Blades(TrackId),
    Table(TrackId),
    /// A square of what was built along the line.
    Built(usize),
    /// A square of what lies along curves.
    Laid(usize),
    /// A lamp of poles of power lines, lit or dark.
    PoleLamp(usize, bool),
    /// Somebody of the installation, as a player looks.
    Person(PersonLook),
}

/// The materials of a skin, and whether each is cut out of its texture, as leaves are.
type FoundSkin = (SkinKey, [Option<Arc<MaterialSpec>>; 4], [bool; 4]);

/// What comes back from the other threads.
enum Answer {
    /// Read, but not ready yet: its materials have to be made here first.
    Read(ModelId, LoadedModel, Source, Known),
    Ready(ModelId, PreparedModel),
    /// The glass of a cab, with the picture of the field of its wipers.
    Glass(ModelId, GlassOfCab, Option<Image>),
    Ways(Vec<effects::ways::Stretch>),
    /// The marks of insects on the glass of a cab.
    Marks(PreparedModel),
    NoModel(ModelId),
    Texture(TextureId, Option<PreparedTexture>),
    Ground(Plot, Vec<GroundPart>),
    Tracks(Cell, Box<TrackPart>),
    Rails(ChunkId, Level, u32, Box<rails::Part>),
    Blades(TrackId, Option<PreparedModel>),
    Table(TrackId, Option<PreparedModel>),
    Built(usize, Detail, u32, Box<built::Part>),
    /// What lies along curves was made, and a square of it for the card.
    LaidAll(Box<laid::Made>),
    Laid(usize, Detail, u32, Box<PreparedModel>),
    /// With the season its grass is for.
    Growth(Piece, rsz_model::Season, Option<Arc<Ground>>),
    /// The season or the weather changed: the materials which are others now, before and after.
    Materials(Vec<(Arc<MaterialSpec>, Arc<MaterialSpec>)>),
    /// A tile of the far ground.
    Far(Box<far::Made>),
    /// The tracks were bent: how they look now, and which chunks are others.
    Bent(u32, Box<warmth::Laid>),
    Skins(Vec<FoundSkin>),
    /// The materials of the livery of a kind of vehicles.
    Livery(Arc<VehicleKind>, [Option<Arc<MaterialSpec>>; 4]),
    /// With the number of the asking.
    Walk(WalkPiece, u32),
    Form(u64, Arc<VehicleWalk>),
    /// Somebody was read, or can't be.
    Person(ModelId, PersonLook, Option<Box<(Figure, LoadedModel)>>),
    /// They are ready.
    Dressed(ModelId, PersonLook, Box<Figure>, PreparedModel),
}

/// The form people walk in of vehicles made of the same files, whatever their skins and loads.
enum Form {
    /// On its way, for these kinds.
    Asked(Vec<Arc<VehicleKind>>),
    There(Arc<VehicleWalk>),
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
    /// The model of roads and water, in the same section.
    bed_model: Option<ModelId>,
    steel: Option<(ModelId, DVec3)>,
    steel_section: Option<SectionId>,
    ballast: Option<(ModelId, DVec3)>,
    ballast_section: Option<SectionId>,
    /// What was hidden when it was made.
    shown: Arc<rsz_sim::objects::Shown>,
}

struct Switch {
    model: Option<ModelId>,
    place: DVec3,
    /// How the blades lie which were made or are being made, and how finely.
    made: Option<(Blades, Option<Level>)>,
    /// They are being made.
    waits: bool,
}

/// The track of a turntable.
struct Table {
    track: TrackId,
    model: Option<ModelId>,
    asked: bool,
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
    known: HashMap<ModelId, Arc<Known>>,
    glass: HashMap<ModelId, Arc<GlassOfCab>>,
    /// The wipers which are in the models.
    wipers: Arc<WiperShelf>,
    fields: HashMap<ModelId, Arc<Image>>,
    effects: Effects,
    marks: u64,
    ground: HashMap<Plot, Kept<GroundSquare>>,
    ground_squares: Vec<Plot>,
    tracks: HashMap<Cell, Kept<TrackCell>>,
    objects: Objects,
    trains: Trains,
    figures: Figures,
    rails: Rails,
    wires: Wires,
    built: Built,
    laid: Laid,
    levers: Levers,
    /// The dust and the snow on the lines, if the player wants them.
    line_dust: Option<LineDust>,
    growth: Growth,
    /// The season and the weather the materials were asked for last.
    conditions: rsz_model::Conditions,
    /// Made when the first insect meets a glass.
    mark_materials: Option<MarkMaterials>,
    /// They are on their way.
    changing_materials: bool,
    /// The materials of the planes of the clumps of grass painted with each surface. Empty if no blades stand in their place.
    clump_materials: Arc<Vec<Option<MaterialId>>>,
    far: far::Far,
    /// Where the player's train goes.
    ahead: Ahead,
    passings: Vec<TrackPassing>,
    tables: Vec<Table>,
    /// How often the tracks were bent, or laid again for the heat of the rails.
    bent: u32,
    /// The tracks of what was asked for and isn't there yet.
    bending: Vec<TrackId>,
    warmth: warmth::Warmth,
    track_state: Option<Arc<rsz_track::State>>,
    /// The tracks and wires events have hidden or shown.
    shown: Arc<rsz_sim::objects::Shown>,
    switches: HashMap<TrackId, Switch>,
    walk: HashMap<footing::Cell, Option<Arc<Footing>>>,
    /// The last asking for each square to walk on, and how many there were.
    walk_asked: HashMap<footing::Cell, u32>,
    walk_count: u32,
    /// The models events have hidden, and the changes they were taken from.
    hidden: Arc<HashSet<InstanceId>>,
    hidden_of: Arc<BTreeMap<InstanceId, ModelChange>>,
    /// The models which events hide or move, and those of them the player walks against now.
    changing: Arc<HashSet<InstanceId>>,
    things: HashMap<u64, Arc<GroundChunk>>,
    forms: HashMap<u64, Form>,
    /// The kinds which have their form, or wait for it.
    formed: HashSet<usize>,
    form_cache: Option<UserDir>,
    orders: Vec<Order>,
    instances: Vec<Instance>,
    lamps: Vec<Lamp>,
    /// The controls in the models of cabs.
    cabs: HashMap<ModelId, Controls>,
    shelters: Vec<Shelter>,
    /// The place the squares were looked through for last.
    looked_from: Option<DVec3>,
    /// The most work there was at a time since the count began, for a progress.
    most_waiting: usize,
    /// Textures scripts are to draw, for the displays.
    made: Vec<Asked>,
    /// How long each part of the last update took.
    pub laps: Laps,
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
        sky::give_pictures(&content.files, renderer);
        let mut objects = Objects::new(&content);
        objects.leave_out_parts(reach.rails.is_some());
        let mut book = Book::default();
        let resources = &mut renderer.resources;
        let ground_materials = content
            .ground
            .surfaces
            .iter()
            .zip(&content.ground_materials)
            .zip(&content.ground_cut_out)
            .map(|((surface, spec), cut_out)| book.ground(resources, surface, spec.as_ref(), *cut_out))
            .collect();
        let ground_materials: Vec<MaterialId> = ground_materials;
        let growth = Growth::new(&content, &ground_materials);
        let grey = book.colour(resources, [0.42, 0.40, 0.37]);
        let track_materials = content
            .track_materials
            .iter()
            .filter_map(|(name, spec)| Some((name.clone(), book.opaque(resources, spec.as_ref()?))))
            .collect();
        let materials = rails::Materials::new(&content, &mut book, resources, grey);
        let rails = Rails::new(Arc::clone(&content.look), materials);
        let warmth = warmth::Warmth::of(&content.look);
        let mut stage = Self {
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
            known: HashMap::new(),
            glass: HashMap::new(),
            wipers: Arc::default(),
            fields: HashMap::new(),
            effects: Effects::new(&content, &reach.animals),
            marks: 0,
            ground: HashMap::new(),
            ground_squares: content.ground.squares().collect(),
            tracks: HashMap::new(),
            objects,
            trains: Trains::default(),
            figures: Figures::default(),
            rails,
            wires: Wires::default(),
            built: Built::new(&content),
            laid: Laid::default(),
            line_dust: None,
            levers: Levers::new(content.structures.line.as_ref().map(|line| &line.catenary)),
            growth,
            conditions: content.conditions,
            mark_materials: None,
            changing_materials: false,
            clump_materials: Arc::default(),
            far: far::Far::default(),
            ahead: Ahead::default(),
            passings: Vec::new(),
            tables: (content.network.tracks().iter().enumerate())
                .filter(|(_, track)| track.kind == rsz_scenery::TrackKind::Table && track.look.is_some())
                .map(|(number, _)| Table {
                    track: TrackId::from(number),
                    model: None,
                    asked: false,
                })
                .collect(),
            bent: 0,
            bending: Vec::new(),
            warmth,
            track_state: None,
            shown: Arc::default(),
            switches: HashMap::new(),
            walk: HashMap::new(),
            walk_asked: HashMap::new(),
            walk_count: 0,
            hidden: Arc::default(),
            hidden_of: Arc::default(),
            changing: Arc::default(),
            things: HashMap::new(),
            forms: HashMap::new(),
            formed: HashSet::new(),
            form_cache,
            orders: Vec::new(),
            instances: Vec::new(),
            lamps: Vec::new(),
            cabs: HashMap::new(),
            shelters: Vec::new(),
            looked_from: None,
            most_waiting: 0,
            made: Vec::new(),
            laps: Laps::default(),
            content,
        };
        stage.want_far();
        stage.want_clumps(&mut renderer.resources);
        stage
    }

    /// The scenery it shows.
    pub fn content(&self) -> &Arc<Content> {
        &self.content
    }

    /// Another reach from now on.
    pub fn set_reach(&mut self, renderer: &mut Renderer, reach: Reach) {
        if self.reach.animals != reach.animals {
            self.effects.set_animals(&reach.animals);
        }
        if reach.rails.is_some() != self.reach.rails.is_some() {
            // the squares of tracks are made otherwise now
            for (_, kept) in self.tracks.drain() {
                if let Kept::There(tracks) = kept {
                    let sections = [tracks.bed, tracks.steel_section, tracks.ballast_section];
                    for section in sections.into_iter().flatten() {
                        renderer.scenery.remove(section);
                    }
                }
            }
            self.objects.leave_out_parts(reach.rails.is_some());
        }
        self.reach = reach;
        self.want_clumps(&mut renderer.resources);
        self.want_far();
        self.looked_from = None;
    }

    /// The air the player wants the sky to be seen through.
    pub fn air(&self) -> sky::Air {
        self.reach.air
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

    /// How far a ray inside of a vehicle goes before it comes to a wall or whatever else stands there, metres, all in the frame of the
    /// vehicle. Nothing if there isn't anything that near.
    pub fn wall_inside(&self, kind: &VehicleKind, from: DVec3, way: DVec3, most: f64) -> Option<f64> {
        // the seat one sits on is no wall
        const SEAT: f64 = 0.3;
        match self.forms.get(&trains::form_key(kind))? {
            Form::There(form) => form.mesh.ray(from, way, SEAT, most),
            Form::Asked(_) => None,
        }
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

    /// The same, for the displays to lay their pictures on.
    pub fn instances_mut(&mut self) -> &mut Vec<Instance> {
        &mut self.instances
    }

    /// The textures scripts are to draw, asked for since this was asked last.
    pub fn take_made(&mut self) -> Vec<Asked> {
        std::mem::take(&mut self.made)
    }

    /// The dust and the snow on the lines, if the player wants them.
    pub fn line_dust(&self) -> Option<&rsz_render::dust::LineDust> {
        self.line_dust.as_ref()
    }

    /// The lamps of vehicles and of the world.
    pub fn lamps(&self) -> &[Lamp] {
        &self.lamps
    }

    /// The wires near the camera, which sway.
    pub fn wires(&self) -> &[rsz_render::frame::Wire] {
        self.wires.lines()
    }

    /// What the effects of the renderer are told.
    pub fn effects(&self) -> &Effects {
        &self.effects
    }

    /// The glass of the cabs which are there.
    pub fn glass(&self) -> &HashMap<ModelId, Arc<GlassOfCab>> {
        &self.glass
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
        self.follow_season(scene);
        let warmer = self
            .built
            .follow_temperature(scene.weather.temperature.into(), eye);
        if let Some((number, detail, version)) = warmer {
            self.ask_built(number, detail, version, 0.0);
        }
        if self.looked_from.is_none_or(|last| last.distance(eye) > 20.0) {
            self.looked_from = Some(eye);
            self.ahead = Ahead::of(&self.content.network, self.track_state.as_deref(), scene);
            self.keep_ground(renderer, eye);
            self.keep_tracks(renderer, eye);
            self.objects.keep(eye, self.reach.objects, &self.ahead);
        }
        if self.far.is_awake() {
            self.keep_far(renderer, eye, patient);
        }
        self.laps.lap("stage: work of the threads");
        self.growth.push(scene, eye);
        self.passings.clear();
        self.passings.extend(self.rails.passings());
        self.follow_tracks(scene, eye);
        self.laps.lap("stage: tracks");
        self.instances.clear();
        self.figures.drawn = 0;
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
        self.laps.lap("stage: objects");
        self.add_switches(eye);
        self.wires.update(
            &self.content,
            &self.lines,
            &mut renderer.resources,
            &scene.weather,
            eye,
            &mut self.instances,
        );
        self.levers.update(
            scene.disconnectors.as_ref(),
            dt.into(),
            &mut renderer.resources,
            &mut self.instances,
        );
        let line = self.content.structures.line.as_ref();
        self.line_dust = line
            .filter(|_| renderer.settings().line_dust.on)
            .map(|line| dust::of_frame(&line.dust, scene.weather.season));
        self.laps.lap("stage: switches and wires");
        let wets_glass = renderer.settings().windscreen.water;
        let view = trains::View {
            content: &self.content,
            infos: &self.infos,
            sources: &mut self.sources,
            book: &mut self.book,
            scene,
            eye,
            wet: self.effects.glass.vehicle().filter(|_| wets_glass),
            known: &self.known,
        };
        self.trains.add(
            renderer,
            view,
            &mut self.instances,
            &mut self.lamps,
            &mut self.shelters,
        );
        self.light_poles(renderer, around, dt);
        for kind in self.trains.take_unread() {
            let content = Arc::clone(&self.content);
            // the vehicle isn't drawn before it is there
            self.jobs.give(-2.0, move || {
                let skin = kind.skin.as_deref().unwrap_or_default();
                let specs = content.materials.skins(&kind.folder, skin);
                Some(Answer::Livery(kind, specs))
            });
        }
        for id in self.trains.take_wanted() {
            if let Some(source) = self.sources.get(&id).cloned() {
                self.ask_model(id, source, 1.0);
            }
        }
        for lamp in scene.lamps.iter() {
            self.lamps.extend(trains::lamp(lamp, &rsz_core::Pose::IDENTITY));
        }
        self.laps.lap("stage: trains");
        self.step_effects(renderer, scene, eye, around, dt);
        self.laps.lap("stage: effects");
    }

    fn step_effects(&mut self, renderer: &mut Renderer, scene: &Scene, eye: DVec3, around: Around, dt: f32) {
        let walk = &self.walk;
        let floor = |place: DVec3| walk.get(&footing::cell_of(place))?.as_ref()?.floor(place);
        let height = |place: DVec3| walk.get(&footing::cell_of(place))?.as_ref()?.height(place);
        let round = effects::Round {
            content: &self.content,
            scene,
            eye,
            dt,
            time: around.time,
            luminance: around.luminance,
            tracks: self.track_state.as_deref(),
            objects: &self.objects,
            trains: &self.trains,
            infos: &self.infos,
            known: &self.known,
            finds_dark_places: effects::finds_dark_places(renderer),
            draws_snow_haze: effects::draws_snow_haze(renderer),
            floor: &floor,
            height: &height,
        };
        let wanted = self.effects.update(
            renderer,
            &mut self.sources,
            &round,
            &mut self.instances,
            &mut self.lamps,
            &mut self.shelters,
        );
        if wanted.ways {
            let content = Arc::clone(&self.content);
            self.jobs.give(-3.0, move || {
                Some(Answer::Ways(effects::ways::around(&content, eye)))
            });
        }
        if let Some(model) = self.effects.glass.model(&self.glass).filter(|_| wanted.marks)
            && let Some(glass) = self.glass.get(&model)
        {
            let (glass, field) = (Arc::clone(glass), self.fields.get(&model).cloned());
            let (insects, end) = self.effects.glass.insects();
            let resources = &mut renderer.resources;
            let drops = self.book.colour(resources, [0.30, 0.27, 0.16]);
            let files = &self.content.files;
            let materials = *self.mark_materials.get_or_insert_with(|| {
                MarkMaterials::make(resources, drops, |name| texture_file(files, "textures/", name))
            });
            self.jobs.give(-3.0, move || {
                let marks = marks_of(&glass, &insects, end, field.as_deref(), materials);
                Some(Answer::Marks(marks))
            });
        }
    }

    /// Puts the people into the picture: each as one of the installation, as soon as that one is there. Whom it has nobody for go to `simple`.
    /// `soon` will be needed when the player looks at themselves.
    pub fn show_people(
        &mut self,
        renderer: &mut Renderer,
        people: &[(Avatar, PersonLook)],
        soon: PersonLook,
        simple: &mut Vec<Avatar>,
    ) {
        let looks = people.iter().map(|(_, look)| (*look, 5.0));
        for (look, rank) in looks.chain([(soon, 60.0)]) {
            if self.figures.want(look) {
                let id = renderer.resources.model(&look.name());
                self.sources.insert(id, Source::Person(look));
                self.ask_model(id, Source::Person(look), rank);
            }
        }
        // the same scene may be drawn again
        let others = self.instances.len() - self.figures.drawn;
        self.instances.truncate(others);
        self.figures.draw(people, &mut self.instances, simple);
        self.figures.drawn = self.instances.len() - others;
    }

    /// Asks the other threads for what the renderer asked for.
    fn serve(&mut self, renderer: &mut Renderer) {
        let compressed = renderer.resources.compressed();
        for request in renderer.resources.take_requests() {
            if let Wanted::Texture(id, _) = request.wanted
                && let Some(asked) = Asked::of(id, &request.name, request.distance)
            {
                self.made.push(asked);
                continue;
            }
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
                    Some(loaded) => {
                        let loaded = mark_whole(with_lamps(loaded), &content.materials);
                        let known = Known::of_scenery(&loaded.model);
                        Answer::Read(id, loaded, source, known)
                    }
                    None => Answer::NoModel(id),
                })
            }),
            Source::Vehicle(ref kind, ref path) | Source::Body(ref kind, ref path) => {
                let (kind, path) = (Arc::clone(kind), Arc::clone(path));
                let is_body = matches!(source, Source::Body(..));
                let wipers = Arc::clone(&self.wipers);
                self.jobs.give(rank, move || {
                    let files = &content.files;
                    let moves = |name: &str| kind.moves(name);
                    let known = content.shelf.get(&kind.name_of(&path)).map(Ok);
                    let loaded = known.unwrap_or_else(|| {
                        let purpose = Purpose::VehicleMade(&moves, content.making.model_simplify);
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
                            content.shelf.put(&kind.name_of(&path), &loaded);
                            let mut known = Known::of_vehicle(&loaded.model, &kind);
                            let is_cab = is_cab(&kind, &path);
                            let source = if is_body {
                                Source::Body(Arc::clone(&kind), Arc::clone(&path))
                            } else {
                                Source::Vehicle(Arc::clone(&kind), Arc::clone(&path))
                            };
                            let plain = loaded.model.clone();
                            let mut loaded = if is_body {
                                let skin = kind
                                    .skin
                                    .as_deref()
                                    .map(|skin| content.materials.skins(&kind.folder, skin));
                                dress_glass(loaded, skin.as_ref())
                            } else if is_cab {
                                dress_glass(loaded, None)
                            } else {
                                loaded
                            };
                            if (is_body || is_cab) && has_own(&kind.def) {
                                let own = wipers.of(
                                    &kind,
                                    files,
                                    &content.materials,
                                    &content.shelf,
                                    &content.diagnostics,
                                );
                                known.moving = own.free(&mut loaded, &plain, &path);
                                known.wipers = Some(own);
                            }
                            Answer::Read(id, loaded, source, known)
                        }
                        Err(error) => {
                            tracing::warn!("{error}");
                            Answer::NoModel(id)
                        }
                    })
                });
            }
            // thrown out of the memory of the card and seen again: the whole square is made anew
            Source::Ground(plot) => self.ask_ground(plot, rank),
            Source::Tracks(cell) => self.ask_tracks(cell, rank),
            Source::Rails(chunk) => {
                if let Some((level, version)) = self.rails.again(chunk) {
                    self.ask_rails(chunk, level, version, rank);
                }
            }
            Source::Blades(track) => {
                if let Some(switch) = self.switches.get_mut(&track) {
                    // it is made again with the next look around
                    (switch.made, switch.model) = (None, None);
                }
            }
            Source::Table(track) => self.ask_table(track),
            Source::Person(look) => self.jobs.give(rank, move || {
                let made = look.read(&content.files, &content.materials, &content.diagnostics);
                let made = made.map_err(|error| tracing::warn!("a person: {error}"));
                Some(Answer::Person(id, look, made.ok().map(Box::new)))
            }),
            Source::Built(number) => {
                if let Some((detail, version)) = self.built.again(number) {
                    self.ask_built(number, detail, version, rank);
                }
            }
            Source::Laid(number) => {
                if let Some((detail, version)) = self.laid.again(number) {
                    self.ask_laid(number, detail, version, rank);
                }
            }
            Source::PoleLamp(number, is_lit) => self.jobs.give(rank, move || {
                let Some(lamp) = content.structures.lamps.models.get(number) else {
                    return Some(Answer::NoModel(id));
                };
                let loaded = lamps::load(lamp, is_lit, &content.materials);
                Some(Answer::Read(id, loaded, source, Known::default()))
            }),
        }
    }

    fn ask_skins(&mut self, skins: Vec<SkinKey>) {
        for some in skins.chunks(32) {
            let (content, some) = (Arc::clone(&self.content), some.to_vec());
            self.jobs.give(-2.0, move || {
                let found = some.into_iter().map(|key| {
                    let specs = content.materials.skins(&key.0, &key.1);
                    let is_cut_out = |spec: &Arc<MaterialSpec>| content.materials.has_holes(spec);
                    let cut_out = specs.each_ref().map(|spec| spec.as_ref().is_some_and(is_cut_out));
                    (key, specs, cut_out)
                });
                Some(Answer::Skins(found.collect()))
            });
        }
    }

    fn ask_ground(&mut self, plot: Plot, rank: f32) {
        let (content, materials) = (Arc::clone(&self.content), Arc::clone(&self.ground_materials));
        let clumps = Arc::clone(&self.clump_materials);
        self.jobs.give(rank, move || {
            let parts = land::ground_parts(&content, &materials, &clumps, plot);
            Some(Answer::Ground(plot, parts))
        });
    }

    fn ask_tracks(&mut self, cell: Cell, rank: f32) {
        let (content, lines) = (Arc::clone(&self.content), Arc::clone(&self.lines));
        let (materials, grey) = (Arc::clone(&self.track_materials), self.grey);
        let rails = self.reach.rails.is_some().then(|| {
            let look = Arc::clone(&self.rails.look);
            (
                look,
                Arc::clone(&self.rails.materials),
                Arc::clone(&self.rails.chunks),
            )
        });
        let shown = Arc::clone(&self.shown);
        self.jobs.give(rank, move || {
            let rails = rails.as_ref().map(|(look, materials, chunks)| {
                let chunks = chunks.get(&cell).map(Vec::as_slice).unwrap_or_default();
                (&**look, &**materials, chunks)
            });
            let part = land::track_part(&content, &lines, &materials, grey, cell, rails, &shown);
            Some(Answer::Tracks(cell, Box::new(part)))
        });
    }

    fn ask_rails(&mut self, chunk: ChunkId, level: Level, version: u32, rank: f32) {
        let (look, materials) = (Arc::clone(&self.rails.look), Arc::clone(&self.rails.materials));
        let content = Arc::clone(&self.content);
        self.jobs.give(rank, move || {
            let part = rails::part(&content, &look, chunk, level, &materials);
            Some(Answer::Rails(chunk, level, version, Box::new(part)))
        });
    }

    fn ask_blades(&mut self, track: TrackId, blades: Blades, level: Option<Level>) {
        let content = Arc::clone(&self.content);
        let (look, fine) = (Arc::clone(&self.rails.look), Arc::clone(&self.rails.materials));
        let (materials, grey) = (Arc::clone(&self.track_materials), self.grey);
        self.jobs.give(0.0, move || {
            let made = match level {
                Some(level) => {
                    let origin = content.network.track(track)?.middle;
                    rails::blades(&look, &fine, track, &blades, level, origin)
                }
                None => land::blades(&content, &blades, &materials, grey, track),
            };
            Some(Answer::Blades(track, made))
        });
    }

    fn ask_built(&mut self, number: usize, detail: Detail, version: u32, rank: f32) {
        let content = Arc::clone(&self.content);
        if let Some(order) = self.built.order(number) {
            self.jobs.give(rank, move || {
                let part = built::make(&content, &order, detail);
                Some(Answer::Built(number, detail, version, Box::new(part)))
            });
        }
    }

    fn ask_laid(&mut self, number: usize, detail: Detail, version: u32, rank: f32) {
        if let Some(order) = self.laid.order(number) {
            self.jobs.give(rank, move || {
                Some(Answer::Laid(
                    number,
                    detail,
                    version,
                    Box::new(order.make(detail)),
                ))
            });
        }
    }

    fn ask_growth(&mut self, piece: Piece, rank: f32) {
        let (content, soil) = (Arc::clone(&self.content), Arc::clone(self.growth.soil()));
        let grid = Arc::clone(&self.grid);
        self.jobs.give(rank, move || {
            let ground = growth::make(&content, &soil, &grid, piece);
            Some(Answer::Growth(piece, soil.season(), ground.map(Arc::new)))
        });
    }

    /// The ground of heights, grass and passing tracks, for the renderer.
    pub fn nature(&self) -> NatureInput<'_> {
        NatureInput {
            tiles: self.growth.tiles(),
            far: self.far.tiles(),
            kinds: self.growth.kinds(),
            pushers: self.growth.pushers(),
            passings: &self.passings,
            season: None,
        }
    }

    fn ask_table(&mut self, track: TrackId) {
        let content = Arc::clone(&self.content);
        let (materials, grey) = (Arc::clone(&self.track_materials), self.grey);
        self.jobs.give(50.0, move || {
            let made = land::table(&content, &materials, grey, track);
            Some(Answer::Table(track, made))
        });
    }

    /// The heat bent tracks or they were laid straight again, or an event hid or showed them: these.
    fn ask_bent(&mut self, tracks: Vec<TrackId>) {
        self.bent += 1;
        self.bending.extend(tracks);
        let (content, version) = (Arc::clone(&self.content), self.bent);
        let (state, shown) = (self.track_state.clone(), Arc::clone(&self.shown));
        let (before, tracks) = (Arc::clone(&self.rails.look), self.bending.clone());
        let heat = self.warmth.asked_for(&before);
        self.jobs.give(1.0, move || {
            let laid = warmth::lay(&content, &before, state.as_deref(), &shown, &tracks, heat);
            Some(Answer::Bent(version, Box::new(laid)))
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
            Answer::Read(id, loaded, source, known) => {
                let named = self.book.of_model(resources, &loaded);
                if !known.is_empty() {
                    self.known.insert(id, Arc::new(known));
                }
                let info = Arc::clone(&loaded.info);
                if self.infos.insert(id, Arc::clone(&info)).is_none() && !info.is_still() {
                    self.objects.is_lively(id, info.only_sways());
                }
                if matches!(source, Source::Body(..)) {
                    self.find_glass(id, &loaded, &named);
                }
                if let Source::Vehicle(kind, path) = &source
                    && is_cab(kind, path)
                {
                    self.find_glass(id, &loaded, &named);
                    let controls = Controls::of(&loaded.model, &controls::names_of(kind));
                    self.cabs.insert(id, controls);
                }
                let content = Arc::clone(&self.content);
                // it was seen a moment ago: before anything new
                self.jobs.give(-1.0, move || {
                    let apart = match &source {
                        Source::Vehicle(kind, path) | Source::Body(kind, path) => {
                            controls::apart(kind, &loaded.model, kind.is_load(path))
                        }
                        _ => HashSet::new(),
                    };
                    let alone = |id: u32, name: &str| match &source {
                        Source::Scenery(path, _) => content.places.is_moved(path, name),
                        _ => apart.contains(&id),
                    };
                    Some(Answer::Ready(id, prepare(&loaded, &named, &alone)))
                });
            }
            Answer::Ready(id, model) => {
                if let Some(info) = self.infos.get_mut(&id)
                    && let Some(whole) = info.with_lamps_of(&model)
                {
                    *info = Arc::new(whole);
                }
                resources.supply_model(id, model);
                self.effects.still_changed();
            }
            Answer::Glass(id, glass, field) => {
                self.glass.insert(id, Arc::new(glass));
                if let Some(field) = field {
                    self.fields.insert(id, Arc::new(field));
                }
            }
            Answer::Ways(ways) => self.effects.ground.set_ways(ways),
            Answer::Marks(model) => {
                // two in turn, so that the old ones are seen until the new ones are on the card
                self.marks += 1;
                let id = resources.model(&format!("marks on glass/{}", self.marks % 2));
                resources.supply_model(id, model);
                resources.keep_model(id);
                self.effects.glass.set_marks(id);
            }
            Answer::NoModel(id) => resources.model_missing(id),
            Answer::Texture(id, Some(texture)) => resources.supply_texture(id, texture),
            Answer::Texture(id, None) => resources.texture_missing(id),
            Answer::Ground(plot, parts) => self.take_ground(renderer, plot, parts),
            Answer::Tracks(cell, part) => self.take_tracks(renderer, cell, *part),
            Answer::Rails(chunk, level, version, part) => {
                self.take_rails(renderer, chunk, level, version, *part);
            }
            Answer::Blades(track, made) => {
                let Some(switch) = self.switches.get_mut(&track) else {
                    return;
                };
                switch.waits = false;
                switch.model = made.map(|model| {
                    let id = resources.model(&format!("blades/{}", track.0));
                    self.sources.insert(id, Source::Blades(track));
                    resources.supply_model(id, model);
                    id
                });
            }
            Answer::Table(track, made) => {
                if let Some(model) = made
                    && let Some(table) = self.tables.iter_mut().find(|table| table.track == track)
                {
                    let id = resources.model(&format!("table/{}", track.0));
                    self.sources.insert(id, Source::Table(track));
                    resources.supply_model(id, model);
                    table.model = Some(id);
                }
            }
            Answer::Growth(piece, season, ground) => self.growth.put(piece, season, ground),
            Answer::Materials(changed) => {
                self.changing_materials = false;
                self.book.change(resources, changed);
            }
            Answer::Far(made) => self.far.put(*made),
            Answer::Person(id, look, Some(made)) => {
                let (figure, loaded) = *made;
                let named = self.book.of_model(resources, &loaded);
                self.jobs.give(-1.0, move || {
                    let ready = prepare(&loaded, &named, &|_, _| false);
                    Some(Answer::Dressed(id, look, Box::new(figure), ready))
                });
            }
            Answer::Person(id, look, None) => {
                resources.model_missing(id);
                self.figures.put(look, None);
            }
            Answer::Dressed(id, look, figure, model) => {
                resources.supply_model(id, model);
                self.figures.put(look, Some((id, *figure)));
            }
            Answer::Built(number, detail, version, part) => {
                self.take_built(renderer, number, detail, version, *part);
            }
            Answer::LaidAll(made) => {
                self.laid.take(*made, &mut self.book, resources, self.grey);
                // the squares of it are asked for with the next look around
                self.looked_from = None;
            }
            Answer::Laid(number, detail, version, model) => {
                self.take_laid(renderer, number, detail, version, *model);
            }
            Answer::Bent(version, laid) => {
                if version != self.bent {
                    return;
                }
                self.bending.clear();
                self.warmth.is_laid();
                let warmth::Laid {
                    look,
                    moved: chunks,
                    opened,
                } = *laid;
                let opened = self.rails.with_joints(opened);
                let cells: HashSet<Cell> = (chunks.iter())
                    .filter_map(|chunk| look.chunks().get(chunk.0 as usize))
                    .map(|plan| land::cell_of(plan.centre))
                    .collect();
                for (chunk, level, version) in self.rails.outdated(look, &[chunks, opened].concat()) {
                    self.ask_rails(chunk, level, version, 0.0);
                }
                for cell in cells {
                    if matches!(self.tracks.get(&cell), Some(Kept::There(_))) {
                        self.ask_tracks(cell, 1.0);
                    }
                }
            }
            Answer::Skins(skins) => {
                for (key, specs, cut_out) in skins {
                    let made = if key.2 {
                        self.book.on_tree(resources, &specs, cut_out)
                    } else {
                        self.book.skins(resources, &specs, cut_out)
                    };
                    self.objects.set_skin(key, made);
                }
            }
            Answer::Livery(kind, specs) => self.trains.set_livery(kind, specs),
            Answer::Walk(piece, number) => {
                // one asked for anew has another number
                if self.walk_asked.get(&piece.cell) == Some(&number)
                    && let Some(slot) = self.walk.get_mut(&piece.cell)
                {
                    *slot = Some(piece.footing);
                    self.orders
                        .push(Order::Ground(footing::chunk_id(piece.cell), piece.chunk));
                }
            }
            Answer::Form(key, form) => {
                if let Some(Form::Asked(kinds)) = self.forms.insert(key, Form::There(Arc::clone(&form))) {
                    let orders = kinds.into_iter().map(|kind| Order::Form(kind, Arc::clone(&form)));
                    self.orders.extend(orders);
                }
            }
        }
    }

    /// Looks for the panes of the glass of a cab, on another thread.
    fn find_glass(
        &mut self,
        id: ModelId,
        loaded: &LoadedModel,
        named: &rsz_render::material::ModelMaterials,
    ) {
        let fields: HashMap<String, TextureId> = named
            .named
            .iter()
            .filter_map(|(name, material)| Some((name.clone(), self.book.field(*material)?)))
            .collect();
        let field = loaded.materials.iter().find_map(|(name, spec)| {
            let spec = spec.as_ref().filter(|_| is_wet(name))?;
            let binding = spec.material.texture(2, "wipermask")?;
            spec.textures.get(spec.material.texture_name(binding, 0))?.clone()
        });
        let (model, content) = (loaded.model.clone(), Arc::clone(&self.content));
        self.jobs.give(-2.0, move || {
            let glass = GlassOfCab::find(&model, |name| fields.get(name).copied());
            let field = field.and_then(|path| {
                let file = content.files.find(&path)?;
                rsz_texture::thumbnail_file(&file.disk_path(), 256, &rsz_texture::Options::default()).ok()
            });
            Some(Answer::Glass(id, glass, field))
        });
    }

    fn ask_walk(&mut self, cell: footing::Cell, away: f32) {
        self.walk_count = self.walk_count.wrapping_add(1);
        let number = self.walk_count;
        self.walk_asked.insert(cell, number);
        let (content, grid) = (Arc::clone(&self.content), Arc::clone(&self.grid));
        let (hidden, changing) = (Arc::clone(&self.hidden), Arc::clone(&self.changing));
        // who falls through the ground has no use for a nice picture
        self.jobs.give(away - 1000.0, move || {
            let piece = footing::build_without(&content, &grid, cell, &hidden, &changing);
            Some(Answer::Walk(piece, number))
        });
    }

    /// Takes over which models events have hidden or shown again, and makes the squares with them anew.
    fn follow_hidden(&mut self, scene: &Scene) {
        if Arc::ptr_eq(&self.hidden_of, &scene.models) {
            return;
        }
        self.hidden_of = Arc::clone(&scene.models);
        for number in self.built.follow(&scene.models) {
            if let Some((detail, version)) = self.built.again(number) {
                self.ask_built(number, detail, version, 0.0);
            }
        }
        let hidden = scene.models.iter().filter(|(_, change)| change.hidden);
        let hidden: HashSet<InstanceId> = hidden.map(|(id, _)| *id).collect();
        if *self.hidden == hidden {
            return;
        }
        let models = &self.content.places.models;
        let changed: Vec<DVec3> = hidden
            .symmetric_difference(&self.hidden)
            .filter_map(|id| Some(models.get(id.index())?.transform.w_axis.truncate()))
            .collect();
        self.hidden = Arc::new(hidden);
        let has_any = |cell: &footing::Cell| changed.iter().any(|place| footing::may_have(*cell, *place));
        let cells: Vec<_> = self.walk.keys().copied().filter(has_any).collect();
        for cell in cells {
            self.ask_walk(cell, WALK_NEAR as f32);
        }
    }

    /// The models which events hide or move, as the simulation has them: the player runs into what the host has there too.
    fn follow_things(&mut self, scene: &Scene, feet: DVec3) {
        // known before the first square is asked for, and the same from then on
        if !Arc::ptr_eq(&self.changing, &scene.changing) {
            self.changing = Arc::clone(&scene.changing);
        }
        let orders = &mut self.orders;
        self.things.retain(|id, _| {
            let stays = scene.things.iter().any(|(own, _)| own == id);
            if !stays {
                orders.push(Order::DropGround(*id));
            }
            stays
        });
        // a model by itself is no ground: whoever waits for the square under them would fall past it
        if !matches!(self.walk.get(&footing::cell_of(feet)), Some(Some(_))) {
            return;
        }
        for (id, chunk) in &scene.things {
            let is_known = self.things.get(id).is_some_and(|known| Arc::ptr_eq(known, chunk));
            if !is_known {
                orders.push(Order::Ground(*id, Arc::clone(chunk)));
                self.things.insert(*id, Arc::clone(chunk));
            }
        }
    }

    /// Keeps the ground to walk on around the player, and the forms of the vehicles.
    fn keep_walkable(&mut self, scene: &Scene, feet: DVec3) {
        self.follow_things(scene, feet);
        self.follow_hidden(scene);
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
        let walk = &self.walk;
        self.walk_asked.retain(|cell, _| walk.contains_key(cell));
        let (low, high) = (
            footing::cell_of(feet - WALK_NEAR),
            footing::cell_of(feet + WALK_NEAR),
        );
        for x in low.0..=high.0 {
            for z in low.1..=high.1 {
                let away = away((x, z));
                if away < WALK_NEAR && !self.walk.contains_key(&(x, z)) {
                    self.walk.insert((x, z), None);
                    self.ask_walk((x, z), away as f32);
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
            if (near < FORM_NEAR || riding == Some(vehicle.id)) && self.formed.insert(address) {
                self.ask_form(&vehicle.kind, near as f32);
            }
        }
    }

    fn ask_form(&mut self, kind: &Arc<VehicleKind>, near: f32) {
        let key = trains::form_key(kind);
        match self.forms.get_mut(&key) {
            Some(Form::There(form)) => self.orders.push(Order::Form(Arc::clone(kind), Arc::clone(form))),
            Some(Form::Asked(kinds)) => kinds.push(Arc::clone(kind)),
            None => {
                self.forms.insert(key, Form::Asked(vec![Arc::clone(kind)]));
                let (content, kind) = (Arc::clone(&self.content), Arc::clone(kind));
                let cache = self.form_cache.clone();
                self.jobs.give(near - 900.0, move || {
                    let form = trains::form(&content, &kind, cache.as_ref());
                    Some(Answer::Form(key, Arc::new(form)))
                });
            }
        }
    }

    /// Whether everything to stand on around the player is there, with the vehicles beside them.
    pub fn is_ready_to_walk(&self) -> bool {
        self.walk.values().all(Option::is_some)
            && self.forms.values().all(|form| matches!(form, Form::There(_)))
    }
}

/// Numbers of things for the renderer, so that no two have the same.
pub(crate) mod ids {
    pub const OBJECT: u64 = 1 << 40;
    pub const LETTER: u64 = 1 << 41;
    pub const VEHICLE: u64 = 1 << 42;
    pub const PERSON: u64 = 1 << 43;
    pub const SWITCH: u64 = 1 << 44;
    pub const TABLE: u64 = 1 << 45;
    pub const WIRE: u64 = 1 << 46;
    pub const LAMP: u64 = 1 << 47;
    pub const LEVER: u64 = 1 << 48;
}

/// Whether a model is that of a cab.
fn is_cab(kind: &VehicleKind, path: &str) -> bool {
    kind.models
        .iter()
        .any(|(which, own)| matches!(which, VehicleModel::Cab(_)) && **own == *path)
}

/// The lamps of old models light the ground under them.
fn with_lamps(mut loaded: LoadedModel) -> LoadedModel {
    let lit = |submodel: &rsz_model::Submodel| {
        matches!(
            submodel.kind,
            rsz_model::Kind::Light(_) | rsz_model::Kind::Stars(_)
        )
    };
    if !loaded.model.iter().any(|(_, submodel)| lit(submodel)) {
        return loaded;
    }
    let before = loaded.model.len();
    rsz_render::lamps::LampRules::default().apply(loaded.model.to_change());
    if loaded.model.len() != before {
        // the poses of the model have a place for each submodel, the new ones too
        loaded.info = Arc::new(ModelInfo::rigged(loaded.model.rigged()));
    }
    loaded
}

fn read_texture(
    content: &Content,
    name: &str,
    colour: rsz_texture::ColorSpace,
    compressed: bool,
) -> Option<PreparedTexture> {
    if let Some(made) = rails::picture(name) {
        return Some(made);
    }
    let grown = content.trees.as_ref();
    if let Some(made) = grown.and_then(|trees| trees.picture(name, colour)) {
        return Some(made);
    }
    if let Some((normals, of_colour, name)) = book::read_stones_name(name) {
        return read_stones(content, name, of_colour, normals, colour);
    }
    // the letters after a colon only say how it repeats
    let path = name.rsplit_once(':').map_or(name, |(path, _)| path);
    let file = content.files.find(path)?;
    let options = rsz_texture::Options {
        color: colour,
        max_size: content.making.texture_size,
        ..rsz_texture::Options::default()
    };
    let loaded = rsz_texture::load_file(&file.disk_path(), &options)
        .map_err(|error| tracing::warn!("{path}: {error}"))
        .ok()?;
    PreparedTexture::new(loaded.texture, compressed, colour)
        .map_err(|error| tracing::warn!("{path}: {error}"))
        .ok()
}

/// Reads a texture of ballast and leaves out the sleepers painted on it. Which part of it shows stones alone is seen on that of the colour.
fn read_stones(
    content: &Content,
    name: &str,
    of_colour: &str,
    normals: bool,
    colour: rsz_texture::ColorSpace,
) -> Option<PreparedTexture> {
    let read = |name: &str| {
        let path = name.rsplit_once(':').map_or(name, |(path, _)| path);
        let file = content.files.find(path)?;
        let options = rsz_texture::Options {
            max_size: content.making.texture_size,
            ..rsz_texture::Options::default()
        };
        let loaded = rsz_texture::load_file(&file.disk_path(), &options);
        loaded.ok()?.texture.decode(0, 0)?.ok()
    };
    let mut picture = read(name)?;
    let (width, height) = (picture.width as usize, picture.height as usize);
    let found = if name.starts_with(of_colour) {
        stones::find(&picture.rgba, width, height)
    } else {
        let shown = read(of_colour)?;
        stones::find(&shown.rgba, shown.width as usize, shown.height as usize)
    };
    if let Some(sleepers) = found {
        sleepers.cover(&mut picture.rgba, width, height, normals);
    }
    let made = rsz_texture::Texture::from_rgba8(picture.width, picture.height, picture.rgba, colour).ok()?;
    PreparedTexture::new(made, false, colour).ok()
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
            ..Default::default()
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
