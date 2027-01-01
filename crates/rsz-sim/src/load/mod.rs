// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp in the order things are made in
//! Reading a scenery for a simulation: with progress, in parallel, to be stopped at any moment, and with its faults told and left
//! out.

pub(crate) mod difficulty;
pub mod footing;
pub mod ground;
pub mod kind;
pub mod line;
pub mod places;
pub mod start;
mod stops;
pub mod watch;

use std::collections::{BTreeMap, HashMap};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use rayon::prelude::*;
use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_dynamics::bufferstop::{default_rules, match_model};
use rsz_events::{Linker, Program};
use rsz_model::eu07m::Rigged;
use rsz_scenery::config::{self, Runtime};
use rsz_scenery::heightmap::Heightmap;
use rsz_scenery::{
    Camera, Entry, Header, Item, Lines, Name, Options, Sources, Triangles, Vehicle, Visitor, Way,
};
use rsz_text::{Diagnostic, Diagnostics};
use rsz_track::catenary::{Catenary, Supply};
use rsz_track::road::{RoadPlan, RoadPointKind, Roads};
use rsz_track::wayside::{TrackPoints, track_points};
use rsz_track::{Names, Network, Wires};
use rsz_vfs::Vfs;
use rsz_weather::{Choice, Date, Setup};

use difficulty::{Set, set_rule};
use footing::Footing;
use ground::{GroundDetail, GroundStore};
use kind::{Depot, KindKey};
use places::Places;
pub use places::{ModelPlace, Models};
use start::{Asked, Land, Settings, Start};

use crate::regions::{Layout, Reader};
use crate::rules::Rules;
use crate::signals::Signals;
use stops::Stops;
pub use watch::{Stage, Watch};

use crate::planet::{Planet, PlanetSettings};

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
    /// The day and the seconds since midnight on the clock of the player, for a scenery which plays today or now.
    pub now: Option<(Date, f64)>,
    /// A folder of the player: the scripts of each scenery may keep files in one of their own in it. None: they keep nothing.
    pub script_data: Option<PathBuf>,
    /// The scenery lies on a globe. No, unless the player says so.
    pub planet: PlanetSettings,
    /// Jointed track has its joints, and the wheels knock at them (`gfx.railjoints`).
    pub rail_joints: bool,
    /// Which tracks buckle in the heat (`physics.trackbuckling`), unless the scenery says so itself.
    pub buckling: rsz_track::Buckling,
    /// The road vehicles are left out, but for those of these names (`test.roadtraffic` of a test run without the assets): a road doesn't
    /// join the rails, so the trains neither meet nor see them. None: all vehicles are there.
    pub without_road_traffic: Option<Vec<String>>,
    /// Whether only the tracks, the wires and the models near trains are kept ready, for very long lines.
    pub regions: crate::regions::Settings,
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
            now: None,
            script_data: None,
            planet: PlanetSettings::default(),
            rail_joints: true,
            buckling: rsz_track::Buckling::default(),
            without_road_traffic: None,
            regions: Default::default(),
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
    /// The lines made by types, if there are any: their contact wires are among the wires.
    pub line: Option<Arc<Catenary>>,
    /// Their current, as the scenery has it.
    pub supply: Option<Supply>,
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
    /// The tracks, which may name buffer stops at their ends, and the models which may be some.
    pub(crate) stops: Stops,
    /// The logic by regions, if the player wants it.
    pub(crate) regions: Option<(Layout, Reader)>,
    /// The scripts, in their order.
    pub scripts: Vec<Name>,
    /// The words of all `config` blocks, for the test mode.
    pub config: Vec<String>,
    /// The cameras the scenery sets, by their numbers.
    pub cameras: BTreeMap<usize, Camera>,
    /// What the weather begins with, the time of the day among it.
    pub weather: Setup,
    /// Where it lies on the map, and the climates around it.
    pub land: Land,
    /// The rules it sets over those of the player, by their keys.
    pub(crate) rules: Vec<(String, String)>,
    /// The road vehicles [`Wish::without_road_traffic`] left out.
    pub road_vehicles_left_out: usize,
    /// Hours to be added to all timetables.
    pub hours_later: f32,
    /// Where it lies on a globe, if the player wants one. The simulation goes by the plane all the same.
    pub planet: Option<Planet>,
    /// What the friction of the tracks is multiplied by.
    pub friction: f32,
    /// The scenario waits for the player.
    pub begins_paused: bool,
    /// The scripts of screens the scenery does without.
    pub without: Vec<Runtime>,
    /// Where the scripts of the scenery may write.
    pub script_data: Option<PathBuf>,
    /// The signals, looked for as somebody asks for them first.
    pub(crate) signals: OnceLock<Signals>,
    /// Where the platforms stand, looked for as the animals ask for them first.
    pub(crate) platforms: OnceLock<Vec<DVec3>>,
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
        // one a script makes has a number to be called by too
        self.program.event_to_call(name)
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

/// The names of the vehicles under test in the words of a `config` block.
fn tested(words: &[String]) -> impl Iterator<Item = String> + '_ {
    let pairs = words.iter().zip(words.iter().skip(1));
    pairs
        .filter(|(key, _)| key.eq_ignore_ascii_case("test.vehicle"))
        .map(|(_, name)| name.clone())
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
    let mut rigged: Vec<(&Arc<str>, &rsz_scenery::Event, &rsz_scenery::Animation)> = Vec::new();
    for entry in entries {
        if let Item::Event(event) = &entry.item
            && let rsz_scenery::Action::Animation(animation) = &event.action
        {
            let models = event.targets.iter().filter_map(|name| names.get(name));
            for model in models {
                wanted.push(model);
                rigged.push((model, event, animation));
            }
        }
    }
    wanted.sort();
    wanted.dedup();
    wanted
        .into_par_iter()
        .map(|path| {
            let options = rsz_model::LoadOptions::scenery();
            let model = Rigged::load(files, path, &options, &Diagnostics::default());
            if let Ok(model) = &model {
                for (_, event, animation) in rigged.iter().filter(|(own, ..)| *own == path) {
                    if let Some(missing) = crate::movement::missing(&model.rig, animation) {
                        tracing::warn!("the event {} moves {path}, which has no {missing}", event.name);
                    }
                }
            }
            let names = model.map(|rigged| {
                let names = rigged
                    .model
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
        let land = Land::read(&files, &wish.scenery, &diagnostics);
        let asked = Asked {
            seed: wish.seed,
            time: wish.time,
            date: wish.date,
            weather: wish.weather.as_ref(),
            temperature: wish.temperature,
            now: wish.now,
        };
        let Start {
            mut weather,
            hours_later,
        } = settings.start_on(&land, &asked, &header, &entries);
        let planet = Planet::new(&wish.planet, &header);
        if let Some(planet) = &planet {
            planet.set_sky(&mut weather, &entries);
        }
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
            minutes_later: (hours_later * 60.0).round() as i32,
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
            rail_joints: wish.rail_joints,
            seed: wish.seed as u32,
            buckling: settings
                .buckling
                .map_or(wish.buckling, |buckling| match buckling {
                    config::Buckling::Off => rsz_track::Buckling::Off,
                    config::Buckling::Scenery => rsz_track::Buckling::Scenery,
                    config::Buckling::Automatic => rsz_track::Buckling::Automatic,
                }),
            ..usual
        };
        let mut plan = RoadPlan::read(entries.iter(), &diagnostics);
        if wish.without_road_traffic.is_some() {
            for point in &mut plan.points {
                if let RoadPointKind::Spawn(spawn) = &mut point.what.kind {
                    spawn.vehicles.clear();
                }
            }
        }
        let (network, roads) =
            Network::with_roads(entries.iter(), &plan, &names, track_settings, &diagnostics);
        let points = TrackPoints::new(
            &network,
            track_points(entries.iter(), &diagnostics),
            &names,
            &diagnostics,
        );
        let line = line::read_line(&files, &entries, weather.temperature.into(), &diagnostics).map(Arc::new);
        let supply = line
            .as_deref()
            .map(|line| line::supply(&files, line, &entries, &diagnostics));
        let by_type = line.iter().flat_map(|line| line.entries());
        let wires = Wires::new(entries.iter().chain(by_type), &diagnostics);
        let footing = Footing::new(files.clone(), &places, &program);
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
            line,
            supply,
            tables,
            points,
            roads,
            places,
            model_names,
            ground,
            footing,
            lines,
            trains: Vec::new(),
            stops: Stops::default(),
            regions: None,
            scripts: Vec::new(),
            config: Vec::new(),
            cameras: BTreeMap::new(),
            weather,
            land,
            rules: settings.rules,
            road_vehicles_left_out: 0,
            hours_later,
            planet,
            friction: settings.friction.unwrap_or(1.0),
            begins_paused: settings.paused,
            without: settings.without,
            script_data: wish
                .script_data
                .as_deref()
                .and_then(|root| rsz_script::files::data_folder(root, &wish.scenery)),
            signals: OnceLock::new(),
            platforms: OnceLock::new(),
            seed: wish.seed,
            diagnostics,
            report: Report::default(),
        };
        // the rest of the entries isn't needed any more, and takes hundreds of megabytes
        let mut kept = wish.without_road_traffic.clone();
        for entry in entries.iter() {
            match &entry.item {
                Item::Trainset(_) | Item::Vehicle(_) => {
                    let train = match &kept {
                        Some(kept) => content.without_road_vehicles(&entry.item, kept),
                        None => Some(entry.item.clone()),
                    };
                    content.trains.extend(train);
                }
                // all tracks: their places among these are their ids
                Item::Track(_) => content.stops.track(entry),
                Item::Model(model) if match_model(&model.model, &rules).is_some() => {
                    content.stops.model(entry);
                }
                Item::Lua(name) => content.scripts.push(name.clone()),
                Item::Config(words) => {
                    if let Some(kept) = &mut kept {
                        // the vehicles under test named so far, as the original reads one after the other
                        kept.extend(tested(words));
                    }
                    content.config.extend(words.iter().cloned());
                }
                Item::Camera(camera) => {
                    content.cameras.insert(camera.index, *camera);
                }
                _ => {}
            }
        }
        drop(entries);
        content.read_vehicles(watch);
        if wish.regions.on {
            content.go_by_regions(wish.regions);
        }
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

    /// Does something with the tracks as the scenery has them, on any thread and beside the simulation.
    pub(crate) fn with_network<R>(&self, act: impl FnOnce(&Network) -> R) -> R {
        match &self.regions {
            Some((_, reader)) => act(&reader.network()),
            None => act(&self.network),
        }
    }

    /// The same with the wires.
    pub(crate) fn with_wires<R>(&self, act: impl FnOnce(&Wires) -> R) -> R {
        match &self.regions {
            Some((_, reader)) => act(&reader.wires()),
            None => act(&self.wires),
        }
    }

    /// The same with the models.
    pub(crate) fn with_models<R>(&self, act: impl FnOnce(&Models) -> R) -> R {
        match &self.regions {
            Some((_, reader)) => act(&reader.models()),
            None => act(&self.places.models),
        }
    }

    /// A model as the scenery has it.
    pub fn model(&self, id: InstanceId) -> Option<ModelPlace> {
        self.with_models(|models| models.get(id.index()).cloned())
    }

    /// The rules with those the scenery sets over them.
    pub(crate) fn rules_over(&self, mut rules: Rules) -> Rules {
        for (key, value) in &self.rules {
            if set_rule(&mut rules, key, value) != Set::Done {
                tracing::warn!("the scenery sets {key} to {value}, which it can't be");
            }
        }
        rules
    }

    /// Whether the clock is that of the player's computer, since the weather is: it can't be set then.
    pub fn is_clock_locked(&self) -> bool {
        self.weather.choice == Choice::Live && self.weather.place.is_some()
    }

    /// Whether a change of the weather would set a clock which can't be set.
    pub(crate) fn locks(&self, command: &rsz_weather::Command) -> bool {
        matches!(command, rsz_weather::Command::Clock { .. }) && self.is_clock_locked()
    }

    /// A train without its road vehicles but for the `kept` ones; none when nothing is left of it.
    fn without_road_vehicles(&mut self, item: &Item, kept: &[String]) -> Option<Item> {
        let network = &self.network;
        let is_road = |track: &str| {
            let track = network.find(track).and_then(|track| network.track(track));
            track.is_some_and(|track| track.way == Way::Road)
        };
        let is_kept = |vehicle: &Vehicle| {
            let name = vehicle.node.name.as_deref().unwrap_or_default();
            kept.iter().any(|kept| kept.eq_ignore_ascii_case(name))
        };
        match item {
            Item::Vehicle(vehicle) => {
                let is_out =
                    vehicle.own_track.as_ref().is_some_and(|own| is_road(&own.track)) && !is_kept(vehicle);
                self.road_vehicles_left_out += usize::from(is_out);
                (!is_out).then(|| item.clone())
            }
            Item::Trainset(trainset) if is_road(&trainset.track) => {
                let mut rest = trainset.clone();
                rest.vehicles.retain(is_kept);
                let gone = trainset.vehicles.len() - rest.vehicles.len();
                self.road_vehicles_left_out += gone;
                (gone == 0 || !rest.vehicles.is_empty()).then_some(Item::Trainset(rest))
            }
            _ => Some(item.clone()),
        }
    }

    /// The signals of the scenery. They are looked for once, as somebody asks for them first.
    pub fn signals(&self) -> &Signals {
        self.signals.get_or_init(|| Signals::of(self))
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
