// SPDX-License-Identifier: MPL-2.0
//! The trains of real sceneries, put on their tracks and stepped for a minute without any drivers. Run with
//! `cargo test --release -p rsz-vehicle --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names other sceneries, with commas between them; `RSZ_SECONDS` another time, `RSZ_THREADS` how many
//! threads the vehicles are stepped on.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::DVec3;
use rsz_core::{End, EventId, InstanceId, MemCellId, Rng, VehicleId};
use rsz_dynamics::bufferstop::{default_rules, match_model};
use rsz_model::{LoadOptions, Model, Motion};
use rsz_physics::FrameTime;
use rsz_physics::settings::BufferStops;
use rsz_physics::types::Damage;
use rsz_scenery::{Entry, Item, Options, Scenery};
use rsz_text::Diagnostics;
use rsz_track::{Effect, Names, Network, Wires};
use rsz_vehicle::world::placing::PlacedTrain;
use rsz_vehicle::world::{Notice, Report, Settings, Stock, StockModels, Surroundings, VehicleWorld};
use rsz_vehicle_def::fiz::Couplings;
use rsz_vehicle_def::{VehicleDef, VehicleSource, read_vehicle};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// A frame of 50 in a second, two steps of the physics.
const FRAME: f64 = 0.02;

fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

/// The names of the things tracks speak of, numbered by their places among the entries.
#[derive(Default)]
struct Known {
    events: HashMap<String, u32>,
    standing: Vec<u32>,
    cells: HashMap<String, u32>,
    models: HashMap<String, u32>,
}

impl Known {
    fn new(entries: &[Entry]) -> Self {
        let mut known = Self::default();
        for (index, entry) in (0_u32..).zip(entries) {
            let (names, name) = match &entry.item {
                Item::Event(event) => {
                    if event.delay <= -1.0 {
                        known.standing.push(index);
                    }
                    (&mut known.events, Some(&event.name))
                }
                Item::MemoryCell(cell) => (&mut known.cells, cell.node.name.as_ref()),
                Item::Model(model) => (&mut known.models, model.node.name.as_ref()),
                _ => continue,
            };
            names.extend(name.map(|name| (name.to_string(), index)));
        }
        known
    }
}

impl Names for Known {
    fn event(&self, name: &str) -> Option<EventId> {
        self.events.get(name).copied().map(EventId)
    }

    fn for_standing(&self, event: EventId) -> bool {
        self.standing.binary_search(&event.0).is_ok()
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.cells.get(name).copied().map(MemCellId)
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.models.get(name).copied().map(InstanceId)
    }
}

/// The types of the vehicles, each read once.
struct Depot<'f> {
    files: &'f Vfs,
    known: BTreeMap<(String, String), Option<Arc<Stock>>>,
    /// The parts their definitions name and their models don't have.
    missing: usize,
    without_model: Vec<String>,
}

impl Depot<'_> {
    fn find(&mut self, vehicle: &rsz_scenery::Vehicle) -> Option<Arc<Stock>> {
        let folder = format!("dynamic/{}/", vehicle.folder.trim_end_matches('/'));
        let key = (folder, vehicle.definition.to_string());
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        let stock = self.read(&key.0, &key.1);
        self.known.insert(key, stock.clone());
        stock
    }

    fn read(&mut self, folder: &str, type_name: &str) -> Option<Arc<Stock>> {
        let source = VehicleSource {
            folder,
            type_name,
            name: "test",
            skin: "none",
        };
        let mut random = Rng::named(1, type_name);
        let definition = read_vehicle(self.files, source, Some(&mut random), &Diagnostics::default()).ok()?;
        let main = self.model(&definition, &definition.mmd.models.main);
        let interior = definition.mmd.models.interior.as_ref();
        let interior = interior.and_then(|name| self.model(&definition, name));
        if main.is_none() {
            self.without_model.push(format!("{folder}{type_name}"));
        }
        let interior = interior.as_ref();
        let stock = Stock::new(
            definition,
            main.as_ref().map(|main| StockModels {
                main,
                interior,
                rig: None,
            }),
        )
        .ok()?;
        self.missing += stock.parts.missing.len();
        Some(stock)
    }

    fn model(&self, definition: &VehicleDef, name: &str) -> Option<Model> {
        let name = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let path = format!("{}{name}", definition.folder).to_ascii_lowercase();
        // every submodel may move: which do is found out afterwards
        let options = LoadOptions::vehicle(&|_| true);
        Model::load(self.files, &path, &options, &Diagnostics::default()).ok()
    }
}

/// A scenery with its trains on its tracks.
struct Session {
    world: VehicleWorld,
    network: Network,
    wires: Wires,
    trains: Vec<PlacedTrain>,
}

impl Session {
    fn new(depot: &mut Depot<'_>, entries: &[Entry], parallel: bool) -> Self {
        let told = Diagnostics::default();
        let settings = rsz_track::Settings::default();
        let mut network = Network::new(entries, &Known::new(entries), settings, &told);
        // no scenery marks its buffer stops
        let physics = rsz_physics::Settings {
            buffer_stops: BufferStops::Automatic,
            ..Default::default()
        };
        let mut world = VehicleWorld::new(&network, physics, Settings::default(), 1);
        world.fleet_mut().set_parallel(parallel);
        let threads = std::env::var("RSZ_THREADS").ok();
        assert!(world.set_threads(threads.and_then(|threads| threads.parse().ok())));
        world.install_buffer_stops(&network, entries, &told);
        let mut trains = Vec::new();
        for entry in entries {
            trains.push(match &entry.item {
                Item::Trainset(trainset) => {
                    let mut find = |vehicle: &rsz_scenery::Vehicle| depot.find(vehicle);
                    world.place_trainset(&mut network, trainset, &mut find, &mut |_| None)
                }
                Item::Vehicle(vehicle) => {
                    let Some(stock) = depot.find(vehicle) else {
                        continue;
                    };
                    let mut placed = PlacedTrain::default();
                    match world.place_alone(&mut network, vehicle, stock, None) {
                        Ok((id, order)) => (placed.vehicles, placed.order) = (vec![id], order),
                        Err(error) => placed.errors.push(error),
                    }
                    placed
                }
                _ => continue,
            });
        }
        Self {
            world,
            wires: Wires::new(entries, &told),
            network,
            trains,
        }
    }

    fn frame(&mut self) -> Report {
        self.wires.update(FRAME, &mut Vec::new());
        let mut around = Surroundings::of(&mut self.network, &mut self.wires);
        let time = FrameTime {
            dt: 0.5 * FRAME,
            steps: 2,
        };
        self.world.step(&mut around, time)
    }

    fn name(&self, id: VehicleId) -> &str {
        self.world.vehicle(id).map_or("", |vehicle| vehicle.name())
    }

    /// Where a vehicle is, and how fast it goes.
    fn motion(&self, id: VehicleId) -> (DVec3, f64) {
        let place = self.world.vehicle(id).map(|vehicle| vehicle.state.frame.position);
        let speed = self
            .world
            .fleet()
            .vehicle(id)
            .map(|body| body.state.body.velocity.abs());
        (place.unwrap_or_default(), speed.unwrap_or_default())
    }
}

impl Session {
    /// The tracks a vehicle has its axles on.
    fn tracks_under(&self, id: VehicleId) -> Vec<&str> {
        let axles = self.world.vehicle(id).map(|vehicle| vehicle.axles());
        let tracks = axles.into_iter().flatten().filter_map(|axle| axle.track());
        tracks
            .filter_map(|track| self.network.track(track)?.name.as_deref())
            .collect()
    }

    /// How all the moving parts stand.
    fn motions(&self) -> Vec<Motion> {
        let ids = self.world.ids();
        ids.iter()
            .flat_map(|id| self.world.parts(*id).map(|(_, motion)| motion))
            .collect()
    }

    /// The ends of vehicles which are joined, and the widest gap between two of them \[m\].
    fn joints(&self) -> (usize, f64) {
        let mut all = (0, 0.0_f64);
        for vehicle in self.world.vehicles() {
            for end in End::BOTH {
                let joined = self.world.joined(vehicle.id(), end, Couplings::COUPLER);
                let Some((joint, other)) =
                    joined.and_then(|joint| Some((joint, self.world.vehicle(joint.vehicle)?)))
                else {
                    continue;
                };
                let gap = vehicle.end(end).distance(other.end(joint.end));
                all = (all.0 + 1, all.1.max(gap));
            }
        }
        all
    }
}

/// What came of the minute.
#[derive(Default)]
struct Tally {
    launched: usize,
    sections: usize,
    events: usize,
    signs: usize,
    notices: Vec<Notice>,
    /// The farthest a vehicle on rails went in a frame beyond what its speed says \[m\].
    jump: f64,
    /// Which one it was, and where.
    jumped: String,
    /// The same of the cars: the way along a sharp curve of a road is reckoned roughly.
    jump_on_road: f64,
    longest: Duration,
}

fn run(session: &mut Session, frames: usize) -> Tally {
    let mut tally = Tally::default();
    let mut before: HashMap<VehicleId, (DVec3, f64)> = HashMap::new();
    for _ in 0..frames {
        let start = Instant::now();
        let report = session.frame();
        tally.longest = tally.longest.max(start.elapsed());
        for id in session.world.ids() {
            let (place, speed) = session.motion(id);
            assert!(place.is_finite() && speed.is_finite(), "{}", session.name(id));
            if let Some((last, last_speed)) = before.insert(id, (place, speed)) {
                let beyond = place.distance(last) - speed.max(last_speed) * FRAME;
                if !session.world.vehicle(id).is_some_and(|vehicle| vehicle.is_rail()) {
                    tally.jump_on_road = tally.jump_on_road.max(beyond);
                } else if beyond > tally.jump {
                    tally.jump = beyond;
                    tally.jumped = format!(
                        "{} at {speed:.1} m/s from {last:.3} to {place:.3}, {:?}",
                        session.name(id),
                        session.tracks_under(id),
                    );
                }
            }
        }
        for effect in &report.effects {
            match effect {
                Effect::Event { .. } => tally.launched += 1,
                Effect::Section { .. } => tally.sections += 1,
                _ => {}
            }
        }
        tally.events += report.events.len();
        tally.signs += report.signs.len();
        tally.notices.extend(report.notices);
    }
    tally
}

fn minute(files: &Vfs, name: &str, seconds: f64) {
    let options = Options {
        geometry: false,
        ..Options::default()
    };
    let scenery = Scenery::read(files, name, &options, &Diagnostics::default()).expect("it is there");
    let mut depot = Depot {
        files,
        known: BTreeMap::new(),
        missing: 0,
        without_model: Vec::new(),
    };
    let mut session = Session::new(&mut depot, &scenery.entries, true);
    let ids = session.world.ids();
    let rules = default_rules();
    let models_of_stops = scenery.entries.iter().filter(|entry| match &entry.item {
        Item::Model(model) => match_model(&model.model, &rules).is_some(),
        _ => false,
    });
    println!(
        "{name}: {} tracks, {} trains, {} vehicles, {} buffer stops by {} models of them",
        session.network.tracks().len(),
        session.trains.len(),
        ids.len(),
        session.world.fleet().buffer_stops().len(),
        models_of_stops.count(),
    );
    println!(
        "    {} types, {} not found, without a model: {:?}, {} moving parts in all, {} more named which no model has",
        depot.known.len(),
        depot.known.values().filter(|stock| stock.is_none()).count(),
        depot.without_model,
        ids.iter()
            .map(|id| session.world.parts(*id).count())
            .sum::<usize>(),
        depot.missing,
    );
    let resting = session.motions();
    for error in session.trains.iter().flat_map(|train| &train.errors) {
        println!("    {error}");
    }
    let start: HashMap<VehicleId, (DVec3, f64)> = ids.iter().map(|id| (*id, session.motion(*id))).collect();
    let (joined, _) = session.joints();
    let clock = Instant::now();
    let frames = (seconds / FRAME) as usize;
    let tally = run(&mut session, frames);
    let time = clock.elapsed();
    let left = session.world.ids();
    let standing: Vec<VehicleId> = left.iter().copied().filter(|id| start[id].1 == 0.0).collect();
    let drift = standing
        .iter()
        .map(|id| session.motion(*id).0.distance(start[id].0));
    println!(
        "    {seconds} s in {time:.2?}, {:.1?} a frame, {:.1?} the longest; {} vehicles set off with a speed, {} went away",
        time / frames as u32,
        tally.longest,
        left.len() - standing.len(),
        ids.len() - left.len(),
    );
    println!(
        "    {} events launched by tracks, {} sections taken or left, {} events and {} signs of vehicles, {} notices",
        tally.launched,
        tally.sections,
        tally.events,
        tally.signs,
        tally.notices.len(),
    );
    println!(
        "    at most {:.4} m a frame beyond their speed, cars {:.4} m; those which stood are {:.3} m from there",
        tally.jump,
        tally.jump_on_road,
        drift.fold(0.0, f64::max),
    );
    let (still_joined, gap) = session.joints();
    println!("    {still_joined} of {joined} ends still joined, at most {gap:.3} m between two of them");
    let moved = resting
        .iter()
        .zip(session.motions())
        .filter(|(before, now)| **before != *now);
    println!("    {} parts moved", moved.count());
    for notice in tally.notices.iter().take(10) {
        println!("    {}: {notice:?}", session.name(notice.vehicle()));
    }
    assert!(tally.jump < 0.05, "{} m too far: {}", tally.jump, tally.jumped);
    assert!(still_joined == joined && gap < 0.5, "a train came apart");
    for id in standing {
        let body = session.world.fleet().vehicle(id).expect("it is there");
        let derailed = body.state.body.damage.has(Damage::DERAILED);
        assert!(!derailed, "{} derailed", session.name(id));
    }

    // a state put back in another world goes on the same way, on one thread too
    let saved = session.world.snapshot();
    let size = postcard::to_allocvec(&saved).expect("it can be written").len();
    println!(
        "    a state of {size} bytes, {} a vehicle",
        size / ids.len().max(1)
    );
    let mut other = Session::new(&mut depot, &scenery.entries, false);
    other.network.restore(&session.network.save());
    other.wires.restore(&session.wires.save());
    let restored = other.world.restore(&saved, &other.network, &mut |_| None);
    restored.expect("it is the same scenery");
    for _ in 0..200 {
        session.frame();
        other.frame();
    }
    let same = session.world.snapshot() == other.world.snapshot();
    assert!(same, "{name}: it went on another way");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn trains_of_small_sceneries_go_for_a_minute() {
    let Some(files) = files() else { return };
    let small = "mini.scn,mini_road.scn,td.scn,zwierzyniec_sm42.scn".to_owned();
    let seconds = std::env::var("RSZ_SECONDS")
        .ok()
        .and_then(|time| time.parse().ok());
    for name in std::env::var("RSZ_SCENERY").unwrap_or(small).split(',') {
        minute(&files, name, seconds.unwrap_or(60.0));
    }
}
