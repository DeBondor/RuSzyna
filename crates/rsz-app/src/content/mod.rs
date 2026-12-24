// SPDX-License-Identifier: MPL-2.0
//! A scenery read: what stands where, the tracks, the ground, the vehicles, and how to find the files of all of it.
//!
//! [`Content::load`] does it in one go on a thread of its own. The files of models and textures aren't read there but when they are
//! first seen, by the [`stage`](crate::stage).

pub mod files;
pub mod footing;
pub mod ground;
pub mod heights;
pub mod materials;
pub mod models;
pub mod names;
pub mod places;
pub mod vehicle;
pub mod watch;

use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rayon::prelude::*;
use rsz_core::Rng;
use rsz_launcher_core::text::Message;
use rsz_model::Conditions;
use rsz_scenery::heightmap::Heightmap;
use rsz_scenery::{Entry, Header, Item, LineLook, Lines, Name, Options, Traction, Triangles, Visitor};
use rsz_text::{Diagnostics, Severity};
use rsz_track::Network;
use rsz_track::mesh::{RailProfile, TextureInfo};
use rsz_track::road::{RoadPlan, Roads};
use rsz_vfs::Vfs;
use rsz_weather::{Date, Season, Setup, Stations};

use crate::content::ground::{GroundBuilder, GroundStore};
use crate::content::materials::{MaterialSpec, Materials};
use crate::content::models::ModelShelf;
use crate::content::names::SceneryNames;
use crate::content::places::Places;
use crate::content::vehicle::{Kinds, VehicleKind, key_of};
use crate::text::say_with;
pub use watch::{Progress, Stage, Watch};

/// Bytes of the ground kept in memory before the rest goes to the disk.
const GROUND_IN_MEMORY: usize = 768 << 20;
/// The most faults of each kind written to the log.
const FAULTS_LOGGED: usize = 200;
/// A summer's day a scenery without a date begins on, as the weather's.
const USUAL_DAY: (u8, u8) = (6, 21);

/// What to load, and how the player wants it.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// The file in `scenery/`.
    pub scenery: String,
    /// Where files which only serve this run may go.
    pub cache: Option<PathBuf>,
    /// Hour and minute, over those of the scenery.
    pub time: Option<(u8, u8)>,
    /// The day.
    pub date: Option<Date>,
    /// The weather over that of the scenery.
    pub weather: Option<rsz_weather::Choice>,
    /// Degrees Celsius.
    pub temperature: Option<f32>,
    /// The number all chance follows from.
    pub seed: u64,
    /// Bytes of the ground kept in memory, if not the usual.
    pub ground_in_memory: Option<usize>,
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
    /// Everything but the shapes and the vehicles, in the order of the text.
    pub entries: Vec<Entry>,
    /// The tracks as the scenery has them, with events, cells and models by their numbers among the entries of their kind. A world makes
    /// a copy to change.
    pub network: Network,
    /// The roads with lanes, their junctions and level crossings. The traffic on them ([`rsz_track::road::Traffic`]) is for the world.
    pub roads: Arc<Roads>,
    /// The spans of the overhead wire which are seen.
    pub wires: Vec<Traction>,
    /// The models.
    pub places: Places,
    /// The triangles.
    pub ground: GroundStore,
    /// The triangles which are platforms, for the map.
    pub platforms: rsz_map::PlatformSurfaces,
    /// The materials of the surfaces of the ground, by their numbers.
    pub ground_materials: Vec<Option<Arc<MaterialSpec>>>,
    /// Lines written into the scenery.
    pub lines: Vec<Lines>,
    /// The materials of the tracks, by the names the scenery has.
    pub track_materials: HashMap<Name, Option<Arc<MaterialSpec>>>,
    /// What the meshes of the tracks need to know of these.
    pub track_textures: HashMap<Name, TextureInfo>,
    /// The profiles of rails, by their names.
    pub profiles: HashMap<Name, RailProfile>,
    /// The trains, and the vehicles by themselves.
    pub trains: Vec<TrainEntry>,
    /// Finds materials.
    pub materials: Materials,
    /// Models read a moment ago.
    pub shelf: ModelShelf,
    /// What the weather begins with.
    pub weather: Setup,
    /// The season the materials are for.
    pub conditions: Conditions,
    /// The number all chance follows from.
    pub seed: u64,
    /// The faults of files read later on.
    pub diagnostics: Arc<Diagnostics>,
    /// How it went.
    pub report: Report,
}

struct Collector<'w> {
    entries: Vec<Entry>,
    ground: GroundBuilder,
    platforms: rsz_map::PlatformSurfaces,
    lines: Vec<Lines>,
    watch: &'w Watch,
}

impl Visitor for Collector<'_> {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.platforms.add(&triangles);
        self.ground.add(triangles);
    }

    fn lines(&mut self, lines: Lines) {
        self.lines.push(lines);
    }

    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        self.watch.at(Stage::Scenery, done);
        self.watch.check()
    }
}

/// Why there is nothing to play.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadFailure {
    /// The player stopped it.
    Stopped,
    /// This went wrong.
    Failed(Message),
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

impl Content {
    /// Reads a scenery. Faults of the content are written to the log and left out; only a scenery which can't be opened is an
    /// error.
    pub fn load(files: Vfs, wish: &Wish, watch: &Watch) -> Result<Self, LoadFailure> {
        let mut clock = Clock::new();
        let diagnostics = Arc::new(Diagnostics::default());
        watch.at(Stage::Scenery, 0.0);
        watch.item(wish.scenery.clone());
        let header = read_header(&files, &wish.scenery, &diagnostics);
        let mut collector = Collector {
            entries: Vec::new(),
            ground: GroundBuilder::new(
                wish.ground_in_memory.unwrap_or(GROUND_IN_MEMORY),
                wish.cache.as_deref(),
            ),
            platforms: rsz_map::PlatformSurfaces::default(),
            lines: Vec::new(),
            watch,
        };
        rsz_scenery::read(
            &files,
            &wish.scenery,
            &Options::default(),
            &diagnostics,
            &mut collector,
        )
        .map_err(|error| match error {
            rsz_scenery::Error::Stopped => LoadFailure::Stopped,
            error => LoadFailure::Failed(say_with("fault.scenery", &[("reason", &error.to_string())])),
        })?;
        let Collector {
            mut entries,
            mut ground,
            platforms,
            lines,
            ..
        } = collector;
        let maps: Vec<Heightmap> = entries
            .iter()
            .filter_map(|entry| match &entry.item {
                Item::HeightMap(name) => Some(Heightmap::open(&files, &files, &files, name, &diagnostics)),
                _ => None,
            })
            .collect();
        for water in maps.iter().flat_map(heights::waters) {
            ground.add(water);
        }
        let mut ground = ground.finish();
        for map in maps {
            ground.add_heights(map);
        }
        clock.note(Stage::Scenery);

        watch.at(Stage::Tracks, 0.0);
        let settings = rsz_track::Settings {
            seed: wish.seed as u32,
            ..rsz_track::Settings::default()
        };
        // the lanes of the roads are tracks behind those of the entries, so these keep their numbers
        let roads = RoadPlan::read(&entries, &diagnostics);
        let (network, roads) = Network::with_roads(
            &entries,
            &roads,
            &SceneryNames::new(&entries),
            settings,
            &diagnostics,
        );
        let trains = take_trains(&mut entries);
        let wires = take_wires(&mut entries);
        let places = Places::find(&files, &entries);
        clock.note(Stage::Tracks);
        stop(watch)?;

        watch.at(Stage::Materials, 0.0);
        let weather = setup(wish, &header, &entries);
        let conditions = Conditions {
            season: season_of(Season::of(weather.date.year_day())),
            weather: rsz_model::Weather::Clear,
            snow_textures: false,
        };
        let materials = Materials::new(files.clone(), conditions, Arc::clone(&diagnostics));
        let ground_materials = ground
            .surfaces
            .par_iter()
            .map(|surface| materials.find("textures/", surface.material.as_deref()?))
            .collect();
        let (track_materials, track_textures) = of_tracks(&files, &network, &materials);
        let profiles = profiles(&files, &network);
        clock.note(Stage::Materials);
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
            places,
            ground,
            platforms,
            ground_materials,
            lines,
            track_materials,
            track_textures,
            profiles,
            trains,
            materials,
            shelf: ModelShelf::default(),
            weather,
            conditions,
            seed: wish.seed,
            diagnostics,
            report: Report::default(),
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
        let unknown = [
            ("terrain", kinds(|item| matches!(item, Item::BinaryTerrain(_)))),
            ("catenary", kinds(|item| matches!(item, Item::Catenary { .. }))),
        ];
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

    /// How a track texture looks to the maker of the meshes.
    pub fn texture_info(&self, name: &str) -> TextureInfo {
        self.track_textures.get(name).copied().unwrap_or_default()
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

fn take_trains(entries: &mut Vec<Entry>) -> Vec<LooseTrain> {
    let mut trains = Vec::new();
    entries.retain_mut(|entry| match &mut entry.item {
        Item::Trainset(train) => {
            let vehicles = std::mem::take(&mut train.vehicles);
            trains.push((Some((**train).clone()), vehicles));
            false
        }
        Item::Vehicle(vehicle) => {
            trains.push((None, vec![(**vehicle).clone()]));
            false
        }
        _ => true,
    });
    trains
}

fn take_wires(entries: &mut [Entry]) -> Vec<Traction> {
    // they stay among the entries too, for whoever joins them: a span has few bytes
    let spans = entries.iter().filter_map(|entry| match &entry.item {
        Item::Traction(span) if span.visible => Some((**span).clone()),
        _ => None,
    });
    spans.collect()
}

fn setup(wish: &Wish, header: &Header, entries: &[Entry]) -> Setup {
    let mut setup = Setup {
        seed: wish.seed,
        place: header.georeference.and_then(Setup::place_of),
        ..Setup::default()
    };
    setup.date = wish.date.unwrap_or(Date {
        month: USUAL_DAY.0,
        day: USUAL_DAY.1,
        ..setup.date
    });
    setup.take_scenery(entries.iter().map(|entry| &entry.item));
    if let Some((hour, minute)) = wish.time {
        setup.seconds = f64::from(hour) * 3600.0 + f64::from(minute) * 60.0;
    }
    if let Some(choice) = &wish.weather {
        setup.choice = choice.clone();
    }
    // the temperature of a scenery without any is the usual one of its month, not that of the summer it was made for
    let month = usize::from(setup.date.month.clamp(1, 12)) - 1;
    let usual = Stations::builtin().at(setup.place).months[month].temperature();
    setup.temperature = wish.temperature.unwrap_or(usual);
    // heights of clouds and fog count from the ground at the place the scenery begins at
    let cameras = entries.iter().find_map(|entry| match &entry.item {
        Item::Camera(camera) => Some(camera.position.y),
        _ => None,
    });
    setup.ground = cameras.map_or(0.0, |height| height as f32 - 3.0);
    setup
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
    let found: Vec<_> = names
        .par_iter()
        .map(|name| {
            let spec = materials.find("textures/", name);
            let size = spec.as_ref().and_then(|spec| spec.material.size);
            let texture = spec.as_ref().and_then(|spec| files.find(spec.colour_texture()?));
            let shape = texture.and_then(|file| {
                rsz_texture::describe_file(&file.disk_path(), &rsz_texture::Options::default()).ok()
            });
            let info = TextureInfo {
                length: size.map(|size| size.y).filter(|length| *length > 0.0),
                ratio: shape.map_or(1.0, |shape| {
                    shape.stored_width as f32 / shape.stored_height.max(1) as f32
                }),
            };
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

fn profiles(files: &Vfs, network: &Network) -> HashMap<Name, RailProfile> {
    let mut profiles = HashMap::new();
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
