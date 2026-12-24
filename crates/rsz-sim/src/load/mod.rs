// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp in the order things are made in
//! Reading a scenery for a simulation: with progress, in parallel, to be stopped at any moment, and with its faults told and left
//! out.

pub mod footing;
pub mod ground;
pub mod kind;
pub mod places;
pub mod watch;

use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Instant;

use rayon::prelude::*;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_dynamics::bufferstop::{default_rules, match_model};
use rsz_events::{Linker, Program};
use rsz_model::Model;
use rsz_scenery::config::{Config, Day, Setting};
use rsz_scenery::heightmap::Heightmap;
use rsz_scenery::{Camera, Entry, Header, Item, Lines, Name, Options, Sources, Triangles, Visitor};
use rsz_text::{Diagnostic, Diagnostics};
use rsz_track::road::{RoadPlan, Roads};
use rsz_track::wayside::{TrackPoints, track_points};
use rsz_track::{Names, Network, Wires};
use rsz_vfs::Vfs;
use rsz_weather::{Choice, Date, Setup, Stations};

use footing::Footing;
use ground::{GroundDetail, GroundStore};
use kind::{Depot, KindKey};
use places::Places;
pub use watch::{Stage, Watch};

/// A summer's day a scenery without a date begins on.
const USUAL_DAY: (u8, u8) = (6, 21);
/// The files with the names of the cells, the models and the tracks of a scenery are at most so large.
const MOST_HEADER: u64 = 256 << 20;

/// What to load, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    /// The file in `scenery/`.
    pub scenery: String,
    /// The number all chance follows from.
    pub seed: u64,
    /// Hour and minute, over those of the scenery.
    pub time: Option<(u8, u8)>,
    /// The day.
    pub date: Option<Date>,
    /// The weather over that of the scenery.
    pub weather: Option<Choice>,
    /// Degrees Celsius.
    pub temperature: Option<f32>,
    /// How much of the ground is kept.
    pub ground: GroundDetail,
    /// The models of the vehicles are looked into for what moves and what is shown. Without them every part a definition names is taken
    /// to be there, which is enough where nobody looks.
    pub vehicle_models: bool,
}

impl Default for Wish {
    fn default() -> Self {
        Self {
            scenery: String::new(),
            seed: 1,
            time: None,
            date: None,
            weather: None,
            temperature: None,
            ground: GroundDetail::default(),
            vehicle_models: true,
        }
    }
}

/// Why there is no scenery.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// Somebody stopped it.
    #[error("the loading was stopped")]
    Stopped,
    /// The scenery can't be opened.
    #[error("{0}")]
    Scenery(rsz_scenery::Error),
}

/// How the loading went.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// How long each part took \[s\].
    pub seconds: Vec<(Stage, f64)>,
    /// What was wrong with the content, as it was found.
    pub faults: Vec<Diagnostic>,
}

/// What of the tracks, the events and the like never changes while a scenery is played. Any number of simulations can run on one.
pub struct Content {
    /// The files of the game and the add-ons.
    pub files: Vfs,
    /// The file of the scenery.
    pub scenery: String,
    /// Its title, its description, its trains.
    pub header: Header,
    /// The events, the memory cells, the launchers.
    pub program: Arc<Program>,
    /// The tracks as the scenery has them.
    pub network: Network,
    /// The wires as the scenery has them.
    pub wires: Wires,
    /// The turntables, with the models which carry them.
    pub tables: Vec<(TrackId, InstanceId)>,
    /// The points of the train protection.
    pub points: TrackPoints,
    /// The roads with lanes, their junctions and level crossings.
    pub roads: Roads,
    /// The models and the sounds.
    pub places: Places,
    /// The names of the models.
    pub model_names: HashMap<Name, InstanceId>,
    /// The ground.
    pub ground: GroundStore,
    /// Makes squares to walk on.
    pub footing: Footing,
    /// Lines written into the scenery, for who draws it.
    pub lines: Vec<Lines>,
    /// The trainsets, and the vehicles by themselves, in the order of the text.
    pub trains: Vec<Item>,
    /// The kinds of vehicles.
    pub depot: Depot,
    /// Models which may be buffer stops.
    pub(crate) stops: Vec<Entry>,
    /// The scripts, in their order.
    pub scripts: Vec<Name>,
    /// The words of all `config` blocks, for the test mode.
    pub config: Vec<String>,
    /// The cameras the scenery sets, by their numbers.
    pub cameras: BTreeMap<usize, Camera>,
    /// What the weather begins with, the time of the day among it.
    pub weather: Setup,
    /// Hours to be added to all timetables.
    pub hours_later: f32,
    /// What the friction of the tracks is multiplied by.
    pub friction: f32,
    /// The scenario waits for the player.
    pub begins_paused: bool,
    /// The number all chance follows from.
    pub seed: u64,
    /// The faults of files read later on.
    pub diagnostics: Arc<Diagnostics>,
    /// How it went.
    pub report: Report,
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Content")
            .field("scenery", &self.scenery)
            .field("tracks", &self.network.tracks().len())
            .field("trains", &self.trains.len())
            .finish_non_exhaustive()
    }
}

/// Where the names of a scenery lead.
pub(crate) struct Linked<'a> {
    pub program: &'a Program,
    pub models: &'a HashMap<Name, InstanceId>,
}

impl Names for Linked<'_> {
    fn event(&self, name: &str) -> Option<EventId> {
        self.program.event(name)
    }

    fn for_standing(&self, event: EventId) -> bool {
        self.program.event_delay(event).is_some_and(|delay| delay <= -1.0)
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.program.cell(name)
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.models.get(name).copied()
    }
}

/// A scenery which was read already by somebody who needs its parts as well, so that it isn't read twice.
pub struct Read {
    /// Its title, its description, its trains.
    pub header: Header,
    /// All its entries, in the order of the text.
    pub entries: Arc<Vec<Entry>>,
    /// Its triangles. Ground given as heights is added here.
    pub ground: GroundStore,
    /// Its lines, for who draws them.
    pub lines: Vec<Lines>,
}

struct Collector<'w> {
    entries: Vec<Entry>,
    ground: GroundStore,
    lines: Vec<Lines>,
    watch: &'w Watch,
    is_drawn: bool,
}

impl Visitor for Collector<'_> {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.ground.add(&triangles);
    }

    fn lines(&mut self, lines: Lines) {
        if self.is_drawn {
            self.lines.push(lines);
        }
    }

    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        self.watch.at(Stage::Scenery, done);
        self.watch.flow()
    }
}

/// The settings of the `config` blocks of a scenery which matter here.
#[derive(Debug, Default)]
struct Settings {
    day: Option<u16>,
    hour: Option<f32>,
    later: f32,
    temperature: Option<f32>,
    friction: Option<f32>,
    paused: bool,
    by_track_name: Option<bool>,
}

impl Settings {
    fn read(entries: &[Entry]) -> Self {
        let mut found = Self::default();
        for entry in entries {
            let Item::Config(words) = &entry.item else {
                continue;
            };
            for setting in Config::read(words).settings {
                match setting {
                    Setting::Day(Day::OfYear(day)) => found.day = Some(day),
                    Setting::StartHour(hour) => found.hour = Some(hour),
                    Setting::HoursLater(hours) => found.later = hours,
                    Setting::Temperature(degrees) => found.temperature = Some(degrees),
                    Setting::Friction(friction) => found.friction = Some(friction),
                    Setting::Paused => found.paused = true,
                    Setting::EventsByTrackName(on) => found.by_track_name = Some(on),
                    _ => {}
                }
            }
        }
        found
    }

    fn weather(&self, wish: &Wish, header: &Header, entries: &[Entry]) -> Setup {
        let mut setup = Setup {
            seed: wish.seed,
            place: header.georeference.and_then(Setup::place_of),
            ..Setup::default()
        };
        let usual = Date {
            month: USUAL_DAY.0,
            day: USUAL_DAY.1,
            ..setup.date
        };
        let of_scenery = self.day.map(|day| Date::of_year_day(setup.date.year, day));
        setup.date = wish.date.or(of_scenery).unwrap_or(usual);
        setup.take_scenery(entries.iter().map(|entry| &entry.item));
        if let Some(hour) = self.hour {
            setup.seconds = f64::from(hour) * 3600.0;
        }
        setup.seconds = (setup.seconds + f64::from(self.later) * 3600.0).rem_euclid(86_400.0);
        if let Some((hour, minute)) = wish.time {
            setup.seconds = f64::from(hour % 24) * 3600.0 + f64::from(minute % 60) * 60.0;
        }
        if let Some(choice) = &wish.weather {
            setup.choice = choice.clone();
        }
        // the temperature of a scenery without any is the usual one of its month
        let month = usize::from(setup.date.month.clamp(1, 12)) - 1;
        let usual = Stations::builtin().at(setup.place).months[month].temperature();
        setup.temperature = wish.temperature.or(self.temperature).unwrap_or(usual);
        // heights of clouds and fog count from the ground at the place the scenery begins at
        let camera = entries.iter().find_map(|entry| match &entry.item {
            Item::Camera(camera) => Some(camera.position.y as f32 - 3.0),
            _ => None,
        });
        setup.ground = camera.unwrap_or(0.0);
        setup
    }
}

struct Timer {
    last: Instant,
    parts: Vec<(Stage, f64)>,
}

impl Timer {
    fn note(&mut self, stage: Stage) {
        self.parts.push((stage, self.last.elapsed().as_secs_f64()));
        self.last = Instant::now();
    }
}

fn go_on(watch: &Watch) -> Result<(), LoadError> {
    if watch.is_stopped() {
        Err(LoadError::Stopped)
    } else {
        Ok(())
    }
}

fn read_header(files: &Vfs, scenery: &str, diagnostics: &Diagnostics) -> Header {
    let path = format!("scenery/{scenery}");
    let bytes = files
        .find(&path)
        .and_then(|file| file.read_limited(MOST_HEADER).ok());
    // one which isn't there is told of by the reader
    rsz_scenery::read_header(&bytes.unwrap_or_default(), &path, diagnostics)
}

/// Whether the models of a scenery have the submodels its events move.
fn submodels(files: &Vfs, places: &Places, entries: &[Entry]) -> HashMap<Arc<str>, Vec<String>> {
    let names: HashMap<&Name, &Arc<str>> = places
        .models
        .iter()
        .filter_map(|model| Some((model.name.as_ref()?, model.path.as_ref()?)))
        .collect();
    let mut wanted: Vec<&Arc<str>> = Vec::new();
    for entry in entries {
        if let Item::Event(event) = &entry.item
            && matches!(event.action, rsz_scenery::Action::Animation(_))
        {
            wanted.extend(event.targets.iter().filter_map(|name| names.get(name)));
        }
    }
    wanted.sort();
    wanted.dedup();
    wanted
        .into_par_iter()
        .map(|path| {
            let options = rsz_model::LoadOptions::scenery();
            let model = Model::load(files, path, &options, &Diagnostics::default());
            let names = model.map(|model| {
                let names = model
                    .iter()
                    .map(|(_, submodel)| submodel.name.to_ascii_lowercase());
                names.collect()
            });
            (Arc::clone(path), names.unwrap_or_default())
        })
        .collect()
}

impl Content {
    /// Reads a scenery. Faults of the content are in the [`Report`] and left out; only a scenery which can't be opened is an error.
    pub fn load(files: Vfs, wish: &Wish, watch: &Watch) -> Result<Arc<Self>, LoadError> {
        let timer = Timer {
            last: Instant::now(),
            parts: Vec::new(),
        };
        let diagnostics = Arc::new(Diagnostics::default());
        watch.at(Stage::Scenery, 0.0);
        let header = read_header(&files, &wish.scenery, &diagnostics);
        let mut collector = Collector {
            entries: Vec::new(),
            ground: GroundStore::new(wish.ground),
            lines: Vec::new(),
            watch,
            is_drawn: wish.ground == GroundDetail::Draw,
        };
        let options = Options {
            geometry: wish.ground != GroundDetail::None,
            ..Options::default()
        };
        rsz_scenery::read_from(
            &Sources::of_vfs(&files),
            &wish.scenery,
            &options,
            &diagnostics,
            &mut collector,
        )
        .map_err(|error| match error {
            rsz_scenery::Error::Stopped => LoadError::Stopped,
            error => LoadError::Scenery(error),
        })?;
        let read = Read {
            header,
            entries: Arc::new(collector.entries),
            ground: collector.ground,
            lines: collector.lines,
        };
        Self::join(files, wish, watch, read, diagnostics, timer)
    }

    /// The same of a scenery which is read already.
    pub fn of(files: Vfs, wish: &Wish, watch: &Watch, read: Read) -> Result<Arc<Self>, LoadError> {
        let timer = Timer {
            last: Instant::now(),
            parts: Vec::new(),
        };
        Self::join(files, wish, watch, read, Arc::new(Diagnostics::default()), timer)
    }

    fn join(
        files: Vfs,
        wish: &Wish,
        watch: &Watch,
        read: Read,
        diagnostics: Arc<Diagnostics>,
        mut timer: Timer,
    ) -> Result<Arc<Self>, LoadError> {
        let Read {
            header,
            entries,
            mut ground,
            lines,
        } = read;
        for entry in entries.iter() {
            if let Item::HeightMap(name) = &entry.item {
                ground.add_heights(Heightmap::open(&files, &files, &files, name, &diagnostics));
            }
        }
        timer.note(Stage::Scenery);
        go_on(watch)?;

        watch.at(Stage::Joining, 0.0);
        let settings = Settings::read(&entries);
        let places = Places::find(&files, &entries);
        let mut model_names = HashMap::new();
        for (number, model) in places.models.iter().enumerate() {
            if let Some(name) = &model.name {
                model_names.insert(name.clone(), InstanceId::from(number));
            }
        }
        let moved = submodels(&files, &places, &entries);
        watch.at(Stage::Joining, 0.4);
        let options = rsz_events::Options {
            minutes_later: (settings.later * 60.0).round() as i32,
            ..rsz_events::Options::default()
        };
        let program = Arc::new(Linker::link(&entries[..], &options, &|model, submodel| {
            let place = places.models.get(model.index());
            // of a model which can't be read nobody knows: the event does its part all the same
            let known = place.and_then(|place| moved.get(place.path.as_ref()?));
            known.is_none_or(|names| {
                names.is_empty() || names.iter().any(|name| name.eq_ignore_ascii_case(submodel))
            })
        }));
        program.report(&diagnostics);
        let names = Linked {
            program: &program,
            models: &model_names,
        };
        let usual = rsz_track::Settings::default();
        let track_settings = rsz_track::Settings {
            hidden_events: settings.by_track_name.unwrap_or(usual.hidden_events),
            seed: wish.seed as u32,
            ..usual
        };
        let plan = RoadPlan::read(entries.iter(), &diagnostics);
        let (network, roads) =
            Network::with_roads(entries.iter(), &plan, &names, track_settings, &diagnostics);
        let points = TrackPoints::new(
            &network,
            track_points(entries.iter(), &diagnostics),
            &names,
            &diagnostics,
        );
        let wires = Wires::new(entries.iter(), &diagnostics);
        let weather = settings.weather(wish, &header, &entries);
        let footing = Footing::new(files.clone(), &places);
        let tables = (0_usize..)
            .zip(network.tracks())
            .filter_map(|(number, track)| Some((TrackId::from(number), track.table.as_ref()?.model?)));
        let tables = tables.collect();
        timer.note(Stage::Joining);
        go_on(watch)?;

        let rules = default_rules();
        let mut content = Self {
            depot: Depot::new(files.clone(), wish.vehicle_models),
            files,
            scenery: wish.scenery.clone(),
            header,
            program,
            network,
            wires,
            tables,
            points,
            roads,
            places,
            model_names,
            ground,
            footing,
            lines,
            trains: Vec::new(),
            stops: Vec::new(),
            scripts: Vec::new(),
            config: Vec::new(),
            cameras: BTreeMap::new(),
            weather,
            hours_later: settings.later,
            friction: settings.friction.unwrap_or(1.0),
            begins_paused: settings.paused,
            seed: wish.seed,
            diagnostics,
            report: Report::default(),
        };
        // the rest of the entries isn't needed any more, and takes hundreds of megabytes
        for entry in entries.iter() {
            match &entry.item {
                Item::Trainset(_) | Item::Vehicle(_) => content.trains.push(entry.item.clone()),
                Item::Model(model) if match_model(&model.model, &rules).is_some() => {
                    content.stops.push(entry.clone());
                }
                Item::Lua(name) => content.scripts.push(name.clone()),
                Item::Config(words) => content.config.extend(words.iter().cloned()),
                Item::Camera(camera) => {
                    content.cameras.insert(camera.index, *camera);
                }
                _ => {}
            }
        }
        drop(entries);
        content.read_vehicles(watch);
        timer.note(Stage::Vehicles);
        go_on(watch)?;
        content.report = Report {
            seconds: timer.parts,
            faults: content.diagnostics.take(),
        };
        let faults = &content.report.faults;
        tracing::info!(
            tracks = content.network.tracks().len(),
            events = content.program.event_count(),
            kinds = content.depot.len(),
            triangles = content.ground.triangle_count(),
            faults = faults.len(),
            "the scenery is read"
        );
        Ok(Arc::new(content))
    }

    /// Reads the definitions of all vehicles, side by side.
    fn read_vehicles(&self, watch: &Watch) {
        watch.at(Stage::Vehicles, 0.0);
        let mut keys: Vec<KindKey> = self
            .trains
            .iter()
            .flat_map(|item| match item {
                Item::Trainset(trainset) => trainset.vehicles.iter().map(KindKey::of).collect(),
                Item::Vehicle(vehicle) => vec![KindKey::of(vehicle)],
                _ => Vec::new(),
            })
            .collect();
        for road in self.roads.points() {
            if let rsz_track::road::RoadPoint::Spawn { spawn, .. } = &road.what {
                keys.extend(spawn.vehicles.iter().map(crate::sim::roads::kind_of));
            }
        }
        keys.sort();
        keys.dedup();
        let total = keys.len().max(1) as f64;
        let done = std::sync::atomic::AtomicUsize::new(0);
        keys.into_par_iter().for_each(|key| {
            if watch.is_stopped() {
                return;
            }
            let faults = Diagnostics::default();
            self.depot.kind(&key, &faults);
            self.diagnostics.merge(&faults);
            let count = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            watch.at(Stage::Vehicles, count as f64 / total);
        });
    }
}
