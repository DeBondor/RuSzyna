// SPDX-License-Identifier: MPL-2.0
//! A scenery read: what stands where, the tracks, the ground, the vehicles, and how to find the files of all of it.
//!
//! [`Content::load`] does it in one go on a thread of its own. The files of models and textures aren't read there but when they are
//! first seen, by the [`stage`](crate::stage).

pub mod behaviour;
pub mod files;
pub mod footing;
pub mod ground;
pub mod heights;
pub mod knob;
pub mod loudspeakers;
pub mod materials;
pub mod models;
pub mod names;
pub mod pieces;
pub mod places;
pub mod reading;
pub mod stones;
pub mod structures;
pub mod trees;
pub mod vehicle;
pub mod watch;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::Instant;

use rayon::prelude::*;
use rsz_core::{InstanceId, Rng};
use rsz_launcher_core::text::Message;
use rsz_model::Conditions;
use rsz_scenery::config::Runtime;
use rsz_scenery::heightmap::Heightmap;
use rsz_scenery::{Entry, Header, Item, LineLook, Lines, Model, Name, Node, Traction};
use rsz_sim::load::start::{Asked, Land, Settings};
use rsz_sim::planet::{Planet, PlanetSettings};
use rsz_text::{Diagnostics, Location, Severity};
use rsz_track::Network;
use rsz_track::look::{Look, SleeperKind, Sleepers, Sources};
use rsz_track::mesh::{RailProfile, TextureInfo};
use rsz_track::road::{RoadPlan, Roads};
use rsz_track::wayside::{TrackPoints, track_points};
use rsz_trees::TreeOptions;
use rsz_vfs::{UserDir, Vfs};
use rsz_weather::{Date, Season, Setup};

use crate::content::ground::GroundStore;
use crate::content::materials::{MaterialSpec, Materials};
use crate::content::models::ModelShelf;
use crate::content::names::SceneryNames;
use crate::content::places::Places;
use crate::content::reading::{Platforms, Reading};
use crate::content::structures::Structures;
use crate::content::trees::Trees;
use crate::content::vehicle::{Kinds, VehicleKind, key_of};
use crate::stage::line::swept::{self, Found, Swept};
pub use watch::{Progress, Stage, Watch};

/// The most faults of each kind written to the log.
const FAULTS_LOGGED: usize = 200;

/// What to load, and how the player wants it.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// The file in `scenery/`.
    pub scenery: String,
    /// The vehicle the player drives, if it is known before: its train is seen while the rest is read.
    pub vehicle: Option<String>,
    /// Where files which only serve this run may go.
    pub cache: Option<PathBuf>,
    /// Where sceneries are kept, so that the next start is quicker.
    pub kept: Option<UserDir>,
    /// What a simulation needs is made of the same reading, on another thread.
    pub simulated: bool,
    /// Hour and minute, over those of the scenery.
    pub time: Option<(u8, u8)>,
    /// The day.
    pub date: Option<Date>,
    /// The weather over that of the scenery.
    pub weather: Option<rsz_weather::Choice>,
    /// Degrees Celsius.
    pub temperature: Option<f32>,
    /// The day and the seconds since midnight on the clock of the player, for a scenery which plays today or now.
    pub now: Option<(Date, f64)>,
    /// A folder of the player for what the scripts of sceneries keep.
    pub script_data: Option<PathBuf>,
    /// The number all chance follows from.
    pub seed: u64,
    /// The textures of winter are not used: the winter is the autumn with the snow on it, and the spring from February.
    pub no_winter: bool,
    /// Bytes of the ground kept in memory, if not the usual.
    pub ground_in_memory: Option<usize>,
    /// The globe the scenery lies on, if the player wants one.
    pub planet: PlanetSettings,
    /// Which tracks buckle in the heat. None: as the player has set it, and for a guest and a saved drive it is told.
    pub buckling: Option<rsz_track::Buckling>,
    /// Whether what the simulation knows of the land is kept ready only near trains.
    pub regions: rsz_sim::regions::Settings,
    /// What the player chose for how it is made.
    pub making: Making,
}

/// What the player chose for how the things of a scenery are made. It counts from the next loading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Making {
    /// Jointed rails have their gaps and fishplates.
    pub rail_joints: bool,
    /// The number of pieces curves are divided into, against the usual.
    pub fidelity: f32,
    /// The longest side of a texture, pixels.
    pub texture_size: u32,
    /// The poles of overhead lines are seen twice as far.
    pub far_supports: bool,
    /// Models get simplified levels to be drawn with from afar (`gfx.models.simplify`).
    pub model_simplify: bool,
    /// They have their number plates.
    pub pole_numbers: bool,
    /// Overhead lines are put together of the models of their parts.
    pub line_parts: bool,
    /// Frames from one picture of a screen drawn by a script to the next: in the cab of the player, and on other vehicles. None: the usual.
    pub screen_frames: [Option<i32>; 2],
}

impl Default for Making {
    fn default() -> Self {
        Self {
            rail_joints: true,
            fidelity: 1.0,
            texture_size: rsz_texture::Options::default().max_size,
            far_supports: false,
            model_simplify: false,
            pole_numbers: true,
            line_parts: true,
            screen_frames: [None; 2],
        }
    }
}

impl Making {
    /// How a model of the scenery is read.
    pub fn of_scenery(&self) -> rsz_model::LoadOptions<'static> {
        rsz_model::LoadOptions {
            far_supports: self.far_supports,
            simplify: self.model_simplify,
            ..rsz_model::LoadOptions::scenery()
        }
    }
}

impl Wish {
    /// The same for the simulation.
    pub fn of_simulation(&self) -> rsz_sim::load::Wish {
        rsz_sim::load::Wish {
            scenery: self.scenery.clone(),
            seed: self.seed,
            time: self.time,
            date: self.date,
            weather: self.weather.clone(),
            temperature: self.temperature,
            now: self.now,
            script_data: self.script_data.clone(),
            planet: self.planet,
            rail_joints: self.making.rail_joints,
            buckling: self.buckling.unwrap_or_default(),
            regions: self.regions,
            ..Default::default()
        }
    }
}

/// A vehicle of the scenery, before it is put on its track.
#[derive(Clone, Debug)]
pub struct VehicleEntry {
    /// As the scenery has it.
    pub vehicle: rsz_scenery::Vehicle,
    /// Its files; nothing for one which can't be read.
    pub kind: Option<Arc<VehicleKind>>,
}

/// A trainset, or a vehicle by itself.
#[derive(Clone, Debug)]
pub struct TrainEntry {
    /// The whole entry of a trainset, without its vehicles. Nothing for a vehicle by itself.
    pub trainset: Option<rsz_scenery::Trainset>,
    /// From the first to the last.
    pub vehicles: Vec<VehicleEntry>,
}

/// How long the parts of the loading took, and how much there is.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Seconds for each part.
    pub seconds: Vec<(Stage, f64)>,
    /// Faults which lose something, and those which don't.
    pub faults: (usize, usize),
    /// Files which aren't there.
    pub missing: Vec<String>,
}

/// A scenery read.
pub struct Content {
    /// The files of the game and the add-ons.
    pub files: Vfs,
    /// The file of the scenery.
    pub scenery: String,
    /// Its title, its description, its trains.
    pub header: Header,
    /// Everything but the shapes, in the order of the text.
    pub entries: Arc<Vec<Entry>>,
    /// The tracks as the scenery has them, with events, cells and models by their numbers among the entries of their kind. A world makes
    /// a copy to change.
    pub network: Network,
    /// The roads with lanes, their junctions and level crossings. The traffic on them ([`rsz_track::road::Traffic`]) is for the world.
    pub roads: Arc<Roads>,
    /// The spans of the overhead wire which are seen.
    pub wires: Vec<Traction>,
    /// Lines made by types with their poles, and power lines.
    pub structures: Structures,
    /// The models.
    pub places: Places,
    /// The generated trees among them, if there are any.
    pub trees: Option<Trees>,
    /// The models of track-side protection points (balises and magnets), by point index and model instance.
    pub point_models: Vec<(usize, InstanceId)>,
    /// The triangles.
    pub ground: GroundStore,
    /// The triangles which are platforms, for the map.
    pub platforms: Platforms,
    /// The materials of the surfaces of the ground, by their numbers.
    pub ground_materials: Vec<Option<Arc<MaterialSpec>>>,
    /// Whether each is cut out of its texture. The trees and the fences of old sceneries are triangles of the ground.
    pub ground_cut_out: Vec<bool>,
    /// Lines written into the scenery.
    pub lines: Vec<Lines>,
    /// The materials of the tracks, by the names the scenery has.
    pub track_materials: HashMap<Name, Option<Arc<MaterialSpec>>>,
    /// What the meshes of the tracks need to know of these.
    pub track_textures: HashMap<Name, TextureInfo>,
    /// How wide the pictures of materials are which were asked for.
    ratios: Mutex<HashMap<String, f32>>,
    /// How the tracks look in 3D.
    pub look: Arc<Look>,
    /// The files of models and profiles the scenery names for its tracks, for who makes the look anew.
    pub along: Found,
    /// The profiles of rails, by their names, and the usual one where the installation has it.
    pub profiles: HashMap<Name, RailProfile>,
    /// The globe the scenery lies on. Nothing for a flat one.
    pub planet: Option<Planet>,
    /// The trains, and the vehicles by themselves.
    pub trains: Vec<TrainEntry>,
    /// Finds materials.
    pub materials: Materials,
    /// Models read a moment ago.
    pub shelf: ModelShelf,
    /// What the weather begins with.
    pub weather: Setup,
    /// Where the scenery lies on the map, and the climates there.
    pub land: Land,
    /// The scenery waits for the player as it begins.
    pub begins_paused: bool,
    /// The kinds of scripts whose screens the scenery does without.
    pub without: Vec<Runtime>,
    /// The season the materials are for at first.
    pub conditions: Conditions,
    /// As in [`Wish::no_winter`].
    pub no_winter: bool,
    /// As in [`Wish::making`].
    pub making: Making,
    /// The number all chance follows from.
    pub seed: u64,
    /// The faults of files read later on.
    pub diagnostics: Arc<Diagnostics>,
    /// How it went.
    pub report: Report,
    /// What the simulation is asked for, for who makes it anew.
    pub simulated_wish: rsz_sim::load::Wish,
    /// The scenery as the simulation has it, for the first who asks.
    simulation: Mutex<Option<Simulated>>,
    /// As in [`Content::swept`].
    swept: OnceLock<Vec<Arc<Swept>>>,
}

/// Why there is nothing to play.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadFailure {
    /// The player stopped it.
    Stopped,
    /// This went wrong.
    Failed(Message),
}

/// The season things are seen in on a day.
fn season_on(date: Date, no_winter: bool) -> Season {
    if no_winter {
        Season::without_winter(date.year_day())
    } else {
        Season::of(date.year_day())
    }
}

/// The season the materials are taken for.
fn season_of(season: Season) -> rsz_model::Season {
    match season {
        Season::Winter => rsz_model::Season::Winter,
        Season::Spring => rsz_model::Season::Spring,
        Season::Summer => rsz_model::Season::Summer,
        Season::Autumn => rsz_model::Season::Autumn,
    }
}

/// What the materials are taken for in a weather: the word for it goes by the cover of the clouds.
fn conditions_of(season: Season, overcast: f32, snowing: bool, no_winter: bool) -> Conditions {
    use rsz_model::Weather;
    Conditions {
        season: season_of(season),
        weather: match overcast {
            ..=0.1 => Weather::Clear,
            ..=0.5 => Weather::Scattered,
            ..=0.9 => Weather::Broken,
            ..=1.0 => Weather::Overcast,
            _ if snowing => Weather::Snow,
            _ => Weather::Rain,
        },
        // without the textures of winter the snow lies as the weather has it
        snow_textures: !no_winter,
    }
}

impl Content {
    /// What the materials are taken for in a weather.
    pub fn conditions_in(&self, weather: &crate::world::scene::WeatherScene) -> Conditions {
        conditions_of(
            weather.season,
            weather.overcast,
            weather.snow > 0.0,
            self.no_winter,
        )
    }

    /// The season the things of the scenery are seen in on a day.
    pub fn season(&self, date: Date) -> Season {
        season_on(date, self.no_winter)
    }

    /// Reads a scenery. Faults of the content are written to the log and left out; only a scenery which can't be opened is an
    /// error.
    pub fn load(files: Vfs, wish: &Wish, watch: &Watch) -> Result<Self, LoadFailure> {
        Self::load_with(files, wish, &TreeOptions::default(), watch)
    }

    /// The same with the generated trees as the player wants them.
    pub fn load_with(
        files: Vfs,
        wish: &Wish,
        tree_options: &TreeOptions,
        watch: &Watch,
    ) -> Result<Self, LoadFailure> {
        let mut clock = Clock::new();
        let diagnostics = Arc::new(Diagnostics::default());
        watch.at(Stage::Scenery, 0.0);
        watch.item(wish.scenery.clone());
        let header = read_header(&files, &wish.scenery, &diagnostics);
        let Reading {
            entries,
            trees: classic,
            mut ground,
            walked,
            platforms,
            lines,
        } = reading::read(&files, wish, tree_options.classic, &diagnostics, watch)?;
        let maps: Vec<Heightmap> = entries
            .iter()
            .filter_map(|entry| match &entry.item {
                Item::HeightMap(name) => Some(Heightmap::open(&files, &files, &files, name, &diagnostics)),
                _ => None,
            })
            .collect();
        let simulation = wish
            .simulated
            .then(|| Simulated::begin(&files, wish, header.clone(), &entries, walked));
        for map in &maps {
            let own = heights::waters(map).chain(heights::patches(map));
            own.for_each(|triangles| ground.add(triangles));
        }
        let mut ground = ground.finish();
        for map in maps {
            ground.add_heights(map);
        }
        clock.note(Stage::Scenery);

        watch.at(Stage::Tracks, 0.0);
        let settings = rsz_track::Settings {
            seed: wish.seed as u32,
            rail_joints: wish.making.rail_joints,
            fidelity: wish.making.fidelity,
            buckling: wish.buckling.unwrap_or_default(),
            ..rsz_track::Settings::default()
        };
        // the lanes of the roads are tracks behind those of the entries, so these keep their numbers
        let roads = RoadPlan::read(entries.iter(), &diagnostics);
        let (network, roads) = Network::with_roads(
            entries.iter(),
            &roads,
            &SceneryNames::new(&entries),
            settings,
            &diagnostics,
        );
        let trains = take_trains(&entries);
        let wires = take_wires(&entries);
        let land = Land::read(&files, &wish.scenery, &Diagnostics::default());
        let begins = Settings::read(&entries);
        let weather = setup(wish, &begins, &land, &header, &entries);
        let stand_ins = if tree_options.classic_models {
            trees::stand_ins(&entries)
        } else {
            HashMap::new()
        };
        let planet = Planet::new(&wish.planet, &header);
        let named = entries
            .iter()
            .chain(&classic)
            .filter_map(|entry| match &entry.item {
                Item::Model(model) => Some(&*model.model),
                _ => None,
            })
            .chain(stand_ins.values().map(|tree| &*tree.model));
        let year_day = weather.date.year_day();
        let kept = wish.kept.as_ref();
        let trees = Trees::grow(&files, named, tree_options, year_day, kept, watch);
        stop(watch)?;
        let mut places = Places::find_with(&files, &entries, &stand_ins, trees.as_ref(), &wish.making);
        let point_models = add_point_models(
            &files,
            &wish.scenery,
            &network,
            &entries,
            &mut places,
            &diagnostics,
        );
        if !classic.is_empty() {
            // behind all others, whose numbers the events and the other players know
            places.add(Places::find(&files, &classic, trees.as_ref(), &wish.making));
        }
        clock.note(Stage::Tracks);
        stop(watch)?;

        watch.at(Stage::Materials, 0.0);
        // the rest of the weather is only known when it begins
        let conditions = conditions_of(
            season_on(weather.date, wish.no_winter),
            0.0,
            false,
            wish.no_winter,
        );
        let materials =
            Materials::new(files.clone(), conditions, Arc::clone(&diagnostics)).with_seed(wish.seed);
        let ground_materials: Vec<Option<Arc<MaterialSpec>>> = ground
            .surfaces
            .par_iter()
            .map(|surface| materials.find("textures/", surface.material.as_deref()?))
            .collect();
        let ground_cut_out = ground_materials
            .par_iter()
            .map(|spec| spec.as_ref().is_some_and(|spec| materials.has_holes(spec)))
            .collect();
        let (track_materials, track_textures) = of_tracks(&files, &network, &materials);
        let along = Found::default();
        let profiles = profiles(&files, &network, &along);
        let look = look_of(
            &network,
            &entries,
            &track_textures,
            (&files, &along, &diagnostics),
        );
        let look = Arc::new(look);
        clock.note(Stage::Materials);
        let mut structures = Structures::read(&files, &entries, weather.temperature.into(), &diagnostics);
        if let Some(line) = &mut structures.line {
            line.catenary.number_plates = wish.making.pole_numbers;
            line.catenary.shows_parts = wish.making.line_parts;
        }
        stop(watch)?;

        watch.at(Stage::Vehicles, 0.0);
        let trains = read_vehicles(&files, trains, &diagnostics, watch);
        clock.note(Stage::Vehicles);
        stop(watch)?;

        let mut content = Self {
            scenery: wish.scenery.clone(),
            header,
            entries,
            network,
            roads: Arc::new(roads),
            wires,
            structures,
            places,
            trees,
            point_models,
            ground,
            platforms,
            ground_materials,
            ground_cut_out,
            lines,
            track_materials,
            track_textures,
            look,
            along,
            ratios: Mutex::default(),
            profiles,
            trains,
            materials,
            shelf: ModelShelf::new(wish.making.model_simplify),
            weather,
            land,
            begins_paused: begins.paused,
            without: begins.without,
            conditions,
            no_winter: wish.no_winter,
            making: wish.making,
            planet,
            seed: wish.seed,
            diagnostics,
            report: Report::default(),
            simulated_wish: wish.of_simulation(),
            simulation: Mutex::new(simulation),
            swept: OnceLock::new(),
            files,
        };
        content.report.seconds = clock.parts;
        content.tell();
        Ok(content)
    }

    /// Writes what was wrong to the log.
    fn tell(&mut self) {
        let mut logged = [0; 2];
        for fault in self.diagnostics.take() {
            let place = usize::from(fault.severity != Severity::Error);
            let at = format!("{}:{}", fault.at.file, fault.at.line);
            if fault.severity == Severity::Info {
                continue;
            }
            logged[place] += 1;
            if logged[place] > FAULTS_LOGGED {
                continue;
            }
            if place == 0 {
                tracing::warn!(%at, "{}", fault.message);
            } else {
                tracing::debug!(%at, "{}", fault.message);
            }
        }
        self.report.faults = (logged[0], logged[1]);
        self.report.missing = self.places.missing.clone();
        self.report.missing.extend(self.materials.take_missing());
        for name in self.report.missing.iter().take(FAULTS_LOGGED) {
            tracing::warn!("there is no file for {name}");
        }
        let kinds = |pick: fn(&Item) -> bool| self.entries.iter().filter(|entry| pick(&entry.item)).count();
        let unknown = [("terrain", kinds(|item| matches!(item, Item::BinaryTerrain(_))))];
        for (kind, count) in unknown.iter().filter(|(_, count)| *count > 0) {
            tracing::warn!("{count} entries `{kind}` of the scenery aren't drawn yet");
        }
        let (memory, disk) = self.ground.bytes();
        tracing::info!(
            entries = self.entries.len(),
            models = self.places.models.len(),
            tracks = self.network.tracks().len(),
            triangles = self.ground.triangles(),
            memory,
            disk,
            errors = logged[0],
            warnings = logged[1],
            "the scenery is read"
        );
    }

    /// The scenery as a simulation has it, made of the same reading; for the first who asks. Nothing when it wasn't wished for.
    pub fn take_simulated(&self) -> Option<Simulated> {
        self.simulation
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// Lines of the scenery grouped by their looks, for whoever draws them.
    pub fn line_looks(&self) -> impl Iterator<Item = (&LineLook, &Lines)> {
        self.lines.iter().map(|lines| (&lines.look, lines))
    }

    /// The cameras a scenery sets, by their numbers.
    pub fn cameras(&self) -> BTreeMap<usize, rsz_scenery::Camera> {
        let cameras = self.entries.iter().filter_map(|entry| match &entry.item {
            Item::Camera(camera) => Some((camera.index, *camera)),
            _ => None,
        });
        cameras.collect()
    }

    /// How wide the picture of a material is by its height.
    pub fn texture_ratio(&self, name: &str) -> f32 {
        let lock = || self.ratios.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = lock().get(name) {
            return *known;
        }
        let ratio = info_of(&self.files, self.materials.find("textures/", name).as_deref()).ratio;
        lock().insert(name.to_owned(), ratio);
        ratio
    }

    /// How a track texture looks to the maker of the meshes.
    pub fn texture_info(&self, name: &str) -> TextureInfo {
        self.track_textures.get(name).copied().unwrap_or_default()
    }
}

/// The scenery as the simulation has it, which is being made on a thread of its own.
pub struct Simulated {
    /// How far it is, and the way to stop it.
    pub watch: Arc<rsz_sim::load::Watch>,
    /// The thread.
    pub thread: JoinHandle<Result<Arc<rsz_sim::load::Content>, rsz_sim::load::LoadError>>,
}

impl Simulated {
    fn begin(
        files: &Vfs,
        wish: &Wish,
        header: Header,
        entries: &Arc<Vec<Entry>>,
        ground: rsz_sim::load::ground::GroundStore,
    ) -> Self {
        let watch = Arc::new(rsz_sim::load::Watch::new());
        let (files, own) = (files.clone(), Arc::clone(&watch));
        let wish = wish.of_simulation();
        let read = rsz_sim::load::Read {
            header,
            entries: Arc::clone(entries),
            ground,
            lines: Vec::new(),
        };
        Self {
            watch,
            thread: std::thread::spawn(move || rsz_sim::load::Content::of(files, &wish, &own, read)),
        }
    }
}

struct Clock {
    last: Instant,
    parts: Vec<(Stage, f64)>,
}

impl Clock {
    fn new() -> Self {
        Self {
            last: Instant::now(),
            parts: Vec::new(),
        }
    }

    fn note(&mut self, stage: Stage) {
        self.parts.push((stage, self.last.elapsed().as_secs_f64()));
        self.last = Instant::now();
    }
}

fn stop(watch: &Watch) -> Result<(), LoadFailure> {
    if watch.is_stopped() {
        Err(LoadFailure::Stopped)
    } else {
        Ok(())
    }
}

fn read_header(files: &Vfs, scenery: &str, diagnostics: &Diagnostics) -> Header {
    let path = format!("scenery/{scenery}");
    let bytes = files
        .find(&path)
        .and_then(|file| file.read_limited(256 << 20).ok());
    // one which isn't there is told of by the reader
    rsz_scenery::read_header(&bytes.unwrap_or_default(), &path, diagnostics)
}

type LooseTrain = (Option<rsz_scenery::Trainset>, Vec<rsz_scenery::Vehicle>);

fn take_trains(entries: &[Entry]) -> Vec<LooseTrain> {
    let train = |entry: &Entry| match &entry.item {
        Item::Trainset(train) => {
            let mut train = (**train).clone();
            let vehicles = std::mem::take(&mut train.vehicles);
            Some((Some(train), vehicles))
        }
        Item::Vehicle(vehicle) => Some((None, vec![(**vehicle).clone()])),
        _ => None,
    };
    entries.iter().filter_map(train).collect()
}

fn take_wires(entries: &[Entry]) -> Vec<Traction> {
    // they stay among the entries too, for whoever joins them: a span has few bytes
    let spans = entries.iter().filter_map(|entry| match &entry.item {
        // the unseen too: events know them by their place among all, and may show them
        Item::Traction(span) => Some((**span).clone()),
        _ => None,
    });
    spans.collect()
}

impl Content {
    /// The number of a pole of a power line among the things events change, by its place among all poles. To the events it follows the
    /// models of the entries; here it follows those of our own too, which have taken these numbers.
    pub fn pole_number(&self, pole: usize) -> InstanceId {
        InstanceId::from(self.places.models.len() + pole)
    }

    /// What the scenery lays along curves, by squares, to be seen and to be stood on. The first who asks waits until it is made, a second or
    /// so for a large station; a scenery without any costs a look at each of its entries.
    pub fn swept(&self) -> &[Arc<Swept>] {
        self.swept.get_or_init(|| {
            let raise_cant = rsz_track::Settings::default().raise_cant;
            let faults = Diagnostics::default();
            let squares = swept::swept(&self.files, &self.entries, raise_cant, &faults);
            for fault in faults.take() {
                tracing::warn!(at = %format!("{}:{}", fault.at.file, fault.at.line), "{}", fault.message);
            }
            squares.into_values().map(Arc::new).collect()
        })
    }
}

/// Appends the 3D models of track-side protection points (ETCS balises and SHP magnets) after the scenery's own models.
fn add_point_models(
    files: &Vfs,
    scenery: &str,
    network: &Network,
    entries: &[Entry],
    places: &mut Places,
    diagnostics: &Diagnostics,
) -> Vec<(usize, InstanceId)> {
    /// Drawn from so far, metres, matching [`rsz_sim::trackside`].
    const RANGE: f64 = 400.0;
    let points = TrackPoints::new(
        network,
        track_points(entries.iter(), diagnostics),
        &SceneryNames::new(entries),
        diagnostics,
    );
    let mut numbers = Vec::new();
    let mut generated = Vec::new();
    for (number, placed) in points.points().iter().enumerate() {
        let Some(model) = &placed.point.model else {
            continue;
        };
        for stand in placed.models(network) {
            numbers.push(number);
            generated.push(Entry {
                at: Location::new(scenery, 0),
                from: Default::default(),
                template: None,
                group: None,
                item: Item::Model(Box::new(Model {
                    node: Node {
                        range_max: RANGE,
                        range_min: 0.0,
                        name: None,
                    },
                    position: stand.position,
                    angles: stand.rotation.as_vec3(),
                    scale: stand.scale.as_vec3(),
                    model: model.file.to_lowercase().into(),
                    skin: (model.skin != "none").then(|| model.skin.as_str().into()),
                    lights: Box::default(),
                    light_colours: Box::default(),
                    light_transition: true,
                    terrain: false,
                })),
            });
        }
    }
    if generated.is_empty() {
        return Vec::new();
    }
    let found = Places::find(files, &generated, None, &Making::default());
    let start = places.models.len();
    places.add(found);
    numbers
        .into_iter()
        .enumerate()
        .map(|(offset, point)| (point, InstanceId((start + offset) as u32)))
        .collect()
}

/// The day, the hour and the weather, worked out as the simulation does.
fn setup(wish: &Wish, settings: &Settings, land: &Land, header: &Header, entries: &[Entry]) -> Setup {
    let asked = Asked {
        seed: wish.seed,
        time: wish.time,
        date: wish.date,
        weather: wish.weather.as_ref(),
        temperature: wish.temperature,
        now: wish.now,
    };
    settings.start_on(land, &asked, header, entries).weather
}

/// What the makers of meshes need to know of the picture of a material.
fn info_of(files: &Vfs, spec: Option<&MaterialSpec>) -> TextureInfo {
    let size = spec.and_then(|spec| spec.material.size);
    let texture = spec.and_then(|spec| files.find(spec.colour_texture()?));
    let shape = texture.and_then(|file| {
        rsz_texture::describe_file(&file.disk_path(), &rsz_texture::Options::default()).ok()
    });
    TextureInfo {
        length: size.map(|size| size.y).filter(|length| *length > 0.0),
        ratio: shape.map_or(1.0, |shape| {
            shape.stored_width as f32 / shape.stored_height.max(1) as f32
        }),
        sleepers: None,
    }
}

fn painted_sleepers(files: &Vfs, spec: &MaterialSpec) -> Option<SleeperKind> {
    let file = files.find(spec.colour_texture()?)?;
    let picture =
        rsz_texture::thumbnail_file(&file.disk_path(), 256, &rsz_texture::Options::default()).ok()?;
    let found = stones::find(&picture.rgba, picture.width as usize, picture.height as usize)?;
    Some(found.kind())
}

type TrackLooks = (
    HashMap<Name, Option<Arc<MaterialSpec>>>,
    HashMap<Name, TextureInfo>,
);

fn of_tracks(files: &Vfs, network: &Network, materials: &Materials) -> TrackLooks {
    let mut names: Vec<&Name> = network
        .tracks()
        .iter()
        .flat_map(|track| {
            let look = track.look.as_ref();
            let both = look.map(|look| [look.texture.as_ref(), look.side_texture.as_ref()]);
            both.into_iter()
                .flatten()
                .flatten()
                .chain(track.switch.trackbed.as_ref())
        })
        .collect();
    names.sort();
    names.dedup();
    let beds: HashSet<&Name> = (network.tracks().iter())
        .filter(|track| track.way == rsz_scenery::Way::Rail)
        .filter_map(|track| track.look.as_ref()?.side_texture.as_ref())
        .collect();
    let found: Vec<_> = names
        .par_iter()
        .map(|name| {
            let spec = materials.find("textures/", name);
            let mut info = info_of(files, spec.as_deref());
            // where the name of the ballast doesn't tell of its sleepers its picture does
            if beds.contains(name) && SleeperKind::guess(name).is_none() {
                info.sleepers = spec.as_deref().and_then(|spec| painted_sleepers(files, spec));
            }
            ((*name).clone(), spec, info)
        })
        .collect();
    let infos = found
        .iter()
        .map(|(name, _, info)| (name.clone(), *info))
        .collect();
    (
        found.into_iter().map(|(name, spec, _)| (name, spec)).collect(),
        infos,
    )
}

/// How the tracks look, with sleepers where the ballast or the scenery says that there are any.
pub fn look_of(
    network: &Network,
    entries: &[Entry],
    textures: &HashMap<Name, TextureInfo>,
    (files, along, diagnostics): (&Vfs, &Found, &Diagnostics),
) -> Look {
    let info = |name: &str| textures.get(name).copied().unwrap_or_default();
    let options = rsz_track::look::Options {
        sleepers: Sleepers::ByBallast(None),
        ..rsz_track::look::Options::default()
    };
    let sources = Sources {
        models: &|name| along.model(files, name, diagnostics),
        profiles: &|name| along.profile(files, name),
    };
    Look::with_sources(network, entries, &info, sources, options)
}

fn profiles(files: &Vfs, network: &Network, along: &Found) -> HashMap<Name, RailProfile> {
    let named = network
        .tracks()
        .iter()
        .filter_map(|track| track.rail_profile.as_ref());
    let mut profiles = swept::profiles(files, along, named);
    for name in network
        .tracks()
        .iter()
        .filter_map(|track| track.rail_profile.as_ref())
    {
        if profiles.contains_key(name) {
            continue;
        }
        let bytes = ["", "models/", "scenery/"]
            .iter()
            .flat_map(|folder| [format!("{folder}{name}"), format!("{folder}{name}.txt")])
            .find_map(|path| files.find(&path))
            .and_then(|file| file.read_limited(1 << 20).ok());
        let profile = bytes.and_then(|bytes| RailProfile::parse(&rsz_text::decode(&bytes)));
        if profile.is_none() {
            tracing::warn!("the profile of rails {name} can't be read, the usual one is taken");
        }
        profiles.insert(name.clone(), profile.unwrap_or_default());
    }
    profiles
}

fn read_vehicles(
    files: &Vfs,
    trains: Vec<LooseTrain>,
    diagnostics: &Diagnostics,
    watch: &Watch,
) -> Vec<TrainEntry> {
    let mut kinds: Kinds = Kinds::new();
    for vehicle in trains.iter().flat_map(|(_, vehicles)| vehicles) {
        kinds.entry(key_of(vehicle)).or_default();
    }
    let mut firsts: HashMap<_, &rsz_scenery::Vehicle> = HashMap::new();
    for vehicle in trains.iter().flat_map(|(_, vehicles)| vehicles) {
        firsts.entry(key_of(vehicle)).or_insert(vehicle);
    }
    let total = firsts.len().max(1);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let read: Vec<_> = firsts
        .into_par_iter()
        .map(|(key, vehicle)| {
            let kind = if watch.is_stopped() {
                None
            } else {
                let faults = Diagnostics::default();
                let kind = VehicleKind::read(files, vehicle, &faults);
                diagnostics.merge(&faults);
                kind.inspect_err(|error| {
                    tracing::warn!("the vehicle {}/{}: {error}", vehicle.folder, vehicle.definition);
                })
                .ok()
                .map(Arc::new)
            };
            let count = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            watch.at(Stage::Vehicles, count as f64 / total as f64);
            (key, kind)
        })
        .collect();
    kinds.extend(read);
    trains
        .into_iter()
        .map(|(trainset, vehicles)| TrainEntry {
            trainset,
            vehicles: vehicles
                .into_iter()
                .map(|vehicle| VehicleEntry {
                    kind: kinds.get(&key_of(&vehicle)).cloned().flatten(),
                    vehicle,
                })
                .collect(),
        })
        .collect()
}

/// A generator of its own for a part of the game.
pub fn dice(seed: u64, name: &str) -> Rng {
    Rng::named(seed, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_textures_of_winter_it_is_autumn_then_spring() {
        let on = |day, month, no_winter| {
            let date = Date {
                day,
                month,
                year: 2023,
            };
            season_on(date, no_winter)
        };
        assert_eq!(
            (on(10, 1, false), on(10, 1, true)),
            (Season::Winter, Season::Autumn)
        );
        assert_eq!(
            (on(10, 2, false), on(10, 2, true)),
            (Season::Winter, Season::Spring)
        );
        assert_eq!(
            (on(10, 7, false), on(10, 7, true)),
            (Season::Summer, Season::Summer)
        );
    }
}
