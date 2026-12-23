// SPDX-License-Identifier: MPL-2.0
//! The drivers of real sceneries look ahead. Their trains are pushed along by what the speed table says, for the drivers don't
//! work the controls yet: none may pass a signal at stop. Run with
//! `cargo test --release -p rsz-ai --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names other sceneries, with commas between them; `RSZ_SECONDS` another time.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_ai::table::Source;
use rsz_ai::{Around, Clock, DepartureCall, Drivers, EventSigns, Orders, Settings, Timetables, Told};
use rsz_core::{End, EventId, InstanceId, MemCellId, Rng, TrackId, VehicleId};
use rsz_events::{Effect, Events, Linker, Moment, Program, World};
use rsz_physics::FrameTime;
use rsz_scenery::timetable::{Timetable, Unread};
use rsz_scenery::{Item, Options, Scenery};
use rsz_text::Diagnostics;
use rsz_track::{Names, Network, Wires};
use rsz_vehicle::world::placing::Seat;
use rsz_vehicle::world::{Stock, Surroundings, VehicleWorld};
use rsz_vehicle_def::fiz::Couplings;
use rsz_vehicle_def::{VehicleSource, read_vehicle};
use rsz_vfs::{Layer, LayerSource, Vfs};

const FRAME: f64 = 0.02;

fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

struct Known<'a>(&'a Program);

impl Names for Known<'_> {
    fn event(&self, name: &str) -> Option<EventId> {
        self.0.event(name)
    }
    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.0.cell(name)
    }
    fn model(&self, _: &str) -> Option<InstanceId> {
        None
    }
}

struct Tables<'f>(&'f Vfs);

impl Timetables for Tables<'_> {
    fn timetable(&self, name: &str) -> Result<Timetable, Box<Unread>> {
        Timetable::load(self.0, name, &Diagnostics::default())
    }
    fn departure_call(&self, _: &str) -> Option<DepartureCall> {
        None
    }
}

/// The world as the events see it. What they ask for is done after them.
struct Seen<'a> {
    network: &'a Network,
    vehicles: &'a VehicleWorld,
    drivers: &'a Drivers,
    asked: Vec<Effect>,
}

impl World for Seen<'_> {
    fn vehicles_on(&self, track: TrackId) -> Vec<VehicleId> {
        self.network.state(track).vehicles.clone()
    }
    fn has_driver(&self, vehicle: VehicleId) -> bool {
        self.vehicles.has_driver(vehicle)
    }
    fn driver_in_charge(&self, vehicle: VehicleId) -> Option<VehicleId> {
        self.vehicles.driver_in_charge(vehicle)
    }
    fn train(&self, driver: VehicleId) -> Option<rsz_events::TrainFacts> {
        self.drivers.train_facts(driver)
    }
    fn apply(&mut self, effect: Effect) {
        self.asked.push(effect);
    }
}

struct Session<'f> {
    events: Events,
    network: Network,
    wires: Wires,
    vehicles: VehicleWorld,
    drivers: Drivers,
    tables: Tables<'f>,
    now: f64,
    /// The time of the day it begins at, in minutes.
    begins: i32,
    /// What commands taken from cells asked of the world.
    asked: Vec<Effect>,
    /// The time in the drivers' turns.
    thinking: Duration,
    /// The longest one, whose it was, and when.
    longest: (Duration, VehicleId, f64),
    commands: usize,
}

impl<'f> Session<'f> {
    fn new(files: &'f Vfs, name: &str) -> (Self, usize) {
        let told = Diagnostics::default();
        let options = Options {
            geometry: false,
            ..Options::default()
        };
        let scenery = Scenery::read(files, name, &options, &told).expect("it is there");
        let program = Arc::new(Linker::link(&scenery.entries, &Default::default(), &|_, _| true));
        let mut network = Network::new(&scenery.entries, &Known(&program), Default::default(), &told);
        let mut vehicles = VehicleWorld::new(&network, Default::default(), Default::default(), 1);
        let mut types: BTreeMap<(String, String), Option<Arc<Stock>>> = BTreeMap::new();
        let mut find = |vehicle: &rsz_scenery::Vehicle| {
            let folder = format!("dynamic/{}/", vehicle.folder.trim_end_matches('/'));
            let key = (folder, vehicle.definition.to_string());
            let known = types.entry(key.clone()).or_insert_with(|| {
                let source = VehicleSource {
                    folder: &key.0,
                    type_name: &key.1,
                    name: "test",
                    skin: "none",
                };
                let mut random = Rng::named(1, &key.1);
                let read = read_vehicle(files, source, Some(&mut random), &Diagnostics::default());
                Stock::new(read.ok()?, None).ok()
            });
            known.clone()
        };
        let (mut orders, mut lost, mut begins) = (Vec::new(), 0, 12 * 60);
        for entry in &scenery.entries {
            match &entry.item {
                Item::Trainset(trainset) => {
                    let placed = vehicles.place_trainset(&mut network, trainset, &mut find, &mut |_| None);
                    orders.extend(placed.order);
                    lost += placed.errors.len();
                }
                Item::Vehicle(vehicle) => match find(vehicle)
                    .map(|stock| vehicles.place_alone(&mut network, vehicle, stock, None))
                {
                    Some(Ok((_, order))) => orders.extend(order),
                    _ => lost += 1,
                },
                Item::Time(time) => begins = 60 * i32::from(time.hour) + i32::from(time.minute),
                _ => {}
            }
        }
        let mut session = Self {
            events: Events::new(program, 1),
            wires: Wires::new(&scenery.entries, &told),
            network,
            vehicles,
            drivers: Drivers::new(1),
            tables: Tables(files),
            now: 0.0,
            begins,
            asked: Vec::new(),
            thinking: Duration::ZERO,
            longest: (Duration::ZERO, VehicleId(0), 0.0),
            commands: 0,
        };
        for id in session.vehicles.ids() {
            let crew = session
                .vehicles
                .vehicle(id)
                .and_then(|vehicle| vehicle.state.crew.as_ref());
            let seat = match crew.map(|crew| crew.primary) {
                Some(true) => Seat::HeadCab,
                Some(false) => Seat::Rider,
                None => continue,
            };
            session.act(|around, drivers| drivers.seat(around, id, seat, false));
        }
        for order in &orders {
            session.act(|around, drivers| drivers.begin(around, order));
        }
        (session, lost)
    }

    fn act<R>(&mut self, work: impl FnOnce(&mut Around<'_>, &mut Drivers) -> R) -> R {
        let clock = self.clock();
        let mut signs = EventSigns::new(&mut self.events);
        let mut around = Around {
            vehicles: &mut self.vehicles,
            network: &self.network,
            signs: &mut signs,
            timetables: &self.tables,
            settings: Settings::default(),
            clock,
            brightness: 1.0,
            grip: 1.0,
        };
        let result = work(&mut around, &mut self.drivers);
        self.asked.append(&mut signs.effects);
        result
    }

    fn clock(&self) -> Clock {
        let minutes = self.begins + (self.now / 60.0) as i32;
        Clock {
            hour: minutes / 60 % 24,
            minute: minutes % 60,
            second: self.now % 60.0,
        }
    }

    /// Runs the events, and does what they ask of the drivers and the switches.
    fn run_events(&mut self, launched: &[rsz_track::Effect]) {
        let mut seen = Seen {
            network: &self.network,
            vehicles: &self.vehicles,
            drivers: &self.drivers,
            asked: std::mem::take(&mut self.asked),
        };
        let Clock { hour, minute, second } = self.clock();
        let moment = Moment {
            now: self.now,
            dt: FRAME,
            hour,
            minute,
            second,
        };
        self.events.begin_step(&mut seen, moment);
        if self.now <= 1.5 * FRAME {
            // under vehicles which stand there at the start
            for (vehicle, track) in self.vehicles.on_tracks() {
                for driven in [true, false] {
                    let standing = rsz_events::Passage::Standing;
                    (self.events).launch_of_track(&mut seen, track, standing, driven, vehicle, Some(-1.0));
                }
            }
        }
        for effect in launched {
            if let rsz_track::Effect::Event { event, vehicle, .. } = effect {
                self.events.launch(&mut seen, *event, *vehicle);
            }
        }
        let first = self.drivers.iter().find(|driver| driver.service.run.count() > 0);
        let place = first.and_then(|driver| self.vehicles.vehicle(driver.vehicle));
        let observer = rsz_events::Observer {
            position: place.map_or_else(Default::default, |vehicle| vehicle.state.frame.position),
            ..Default::default()
        };
        self.events.finish_step(&mut seen, &[observer]);
        for effect in seen.asked {
            match effect {
                Effect::DriverCommand {
                    vehicle,
                    command,
                    position,
                } => {
                    self.commands += 1;
                    self.act(|around, drivers| drivers.command(around, vehicle, &command, Some(position)));
                }
                Effect::Switch { track, state, .. } => {
                    // at the speed it has
                    self.network.throw(track, state, 0.0, -1.0, &mut Vec::new());
                }
                _ => {}
            }
        }
    }

    /// Every driver believes his engine runs, and drives as he would once it does.
    fn wake(&mut self) -> Vec<VehicleId> {
        let ids: Vec<_> = self.drivers.iter().map(|driver| driver.vehicle).collect();
        for id in &ids {
            let Some(driver) = self.drivers.get_mut(*id) else {
                continue;
            };
            driver.power.engine_active = true;
            driver.flags.active = true;
            driver.train.ready = true;
            driver.timers.stop = 1.0;
            let (sleeps, neutral) = (
                driver.assignment.list.current() == Orders::PREPARE_ENGINE,
                driver.assignment.direction == 0,
            );
            if neutral && let Some(body) = self.vehicles.fleet_mut().vehicle_mut(*id) {
                // the reverser, by the cab he sits in
                let state = &mut body.state;
                let way = if state.cab.occupied < 0 { -1 } else { 1 };
                (state.controllers.direction, state.controllers.direction_absolute) = (1, way);
                self.act(|around, drivers| drivers.direction_changed(around, *id));
            }
            if sleeps {
                let next = rsz_events::Contents::new("Jump_to_order", [-1.0, 0.0]);
                self.act(|around, drivers| drivers.command(around, *id, &next, None));
            }
        }
        ids
    }

    /// Pushes a train the way its driver goes at the speed his table allows, with 0.5 m/s2 to brake.
    fn push(&mut self, id: VehicleId) {
        let Some(driver) = self.drivers.get(id).filter(|driver| driver.flags.primary) else {
            return;
        };
        let (speeds, margins) = (&driver.speeds, driver.stopping_margin());
        let held = driver.flags.stop_here || driver.timers.stop < 0.0;
        let mut wanted = if speeds.desired < 0.0 {
            60.0
        } else {
            speeds.desired.min(60.0)
        };
        if speeds.signal >= 0.0 {
            wanted = wanted.min(speeds.signal);
        }
        for (next, distance) in [
            (speeds.next, speeds.distance - margins),
            (0.0, driver.obstacle.distance - 20.0),
        ] {
            if next >= 0.0 {
                let room = 25.92 * 0.5 * distance.max(0.0);
                wanted = wanted.min((next * next + room).sqrt());
            }
        }
        let direction = f64::from(driver.assignment.direction);
        let train = self.vehicles.train(id, End::Front, Couplings::COUPLER);
        let speed = if held { 0.0 } else { wanted / 3.6 * direction };
        let now = self
            .vehicles
            .fleet()
            .vehicle(id)
            .map_or(0.0, |body| body.state.body.velocity);
        let speed = speed.clamp(now - 1.5 * FRAME, now + 0.5 * FRAME);
        for (other, same_way) in train {
            if let Some(body) = self.vehicles.fleet_mut().vehicle_mut(other) {
                body.state.body.velocity = if same_way { speed } else { -speed };
                body.state.body.speed = 3.6 * speed.abs();
            }
        }
    }

    fn frame(&mut self, launched: &mut Vec<rsz_track::Effect>) {
        self.now += FRAME;
        self.run_events(&std::mem::take(launched));
        let ids = self.wake();
        for id in ids {
            let start = Instant::now();
            self.act(|around, drivers| drivers.update(around, id, FRAME));
            let time = start.elapsed();
            self.thinking += time;
            if time > self.longest.0 {
                self.longest = (time, id, self.now);
            }
            self.push(id);
        }
        let mut around = Surroundings::of(&mut self.network, &mut self.wires);
        launched.extend(self.vehicles.step(&mut around, FrameTime::of_steps(2)).effects);
    }
}

fn run(files: &Vfs, name: &str, seconds: f64) {
    let (mut session, lost) = Session::new(files, name);
    let mut launched = Vec::new();
    let mut told: BTreeMap<&str, usize> = BTreeMap::new();
    let mut dangers = Vec::new();
    let (mut signals, mut most) = (BTreeSet::new(), 0);
    let start = Instant::now();
    let before: BTreeMap<VehicleId, f64> = (session.vehicles.vehicles())
        .map(|vehicle| (vehicle.id(), vehicle.state.travelled))
        .collect();
    let frames = (seconds / FRAME) as usize;
    for frame in 0..frames {
        session.frame(&mut launched);
        for telling in session.drivers.take_told() {
            let kind = match &telling.what {
                Told::PassedAtDanger { .. } => {
                    dangers.push(format!(
                        "{}: {:?}",
                        session
                            .vehicles
                            .vehicle(telling.by)
                            .map_or("", |vehicle| vehicle.name()),
                        telling.what
                    ));
                    "passed at danger"
                }
                Told::SignalPassed(_) => "passed",
                Told::Station(_) => "station",
                Told::TimetableUnreadable { .. } => "timetable not read",
                Told::HornRequested { .. } => "horn",
                Told::Destination { .. } => "destination",
                Told::DestinationOver { .. } => "destination over",
                Told::Announcement { .. } => "announcement",
                Told::OrderDropped(_) => "order dropped",
                Told::OrdersChanged { .. } => continue,
                _ => "other",
            };
            *told.entry(kind).or_default() += 1;
        }
        if frame % 50 == 0 {
            for driver in session.drivers.iter() {
                let points = &driver.table.points;
                most = most.max(points.len());
                for point in points
                    .iter()
                    .filter(|point| matches!(point.source, Some(Source::Event(_))))
                {
                    signals.insert(format!("{:?}", point.source));
                }
            }
        }
    }
    let count = session.drivers.iter().count();
    let ran: Vec<f64> = session
        .drivers
        .iter()
        .filter_map(|driver| {
            let vehicle = session.vehicles.vehicle(driver.vehicle)?;
            Some((vehicle.state.travelled - before.get(&driver.vehicle)?).abs())
        })
        .collect();
    let trains = session
        .drivers
        .iter()
        .filter(|driver| driver.assignment.list.current().any(Orders::OBEY_TRAIN))
        .count();
    println!(
        "{name}: {} vehicles, {lost} not placed, {count} drivers, {trains} with a train on the line, {} commands of events",
        session.vehicles.ids().len(),
        session.commands,
    );
    println!(
        "    {seconds} s in {:.2?}; {:.2?} of it for the drivers, their longest turn {:.1?} (vehicle {}, {:.1} s); up to {most} places ahead, {} signs seen",
        start.elapsed(),
        session.thinking,
        session.longest.0,
        session.longest.1.0,
        session.longest.2,
        signals.len(),
    );
    println!(
        "    {} trains ran, {:.1} km together, {:.0} m the farthest; told: {told:?}",
        ran.iter().filter(|metres| **metres > 1.0).count(),
        ran.iter().sum::<f64>() / 1000.0,
        ran.iter().copied().fold(0.0, f64::max),
    );
    for danger in &dangers {
        println!("    {danger}");
    }
    // DEBUG
    for driver in session.drivers.iter().filter(|driver| driver.service.run.count() > 0) {
        let vehicle = session.vehicles.vehicle(driver.vehicle);
        println!("DEBUG {} went {:?} {:?} flags {:?} timers {:?} obstacle {:?}", vehicle.map_or("", |v| v.name()), vehicle.map(|v| v.state.travelled), driver.speeds, driver.flags, driver.timers, driver.obstacle);
        println!("  orders {:?} run {} {}", driver.assignment, driver.service.run.index, driver.service.next_stop);
        for point in driver.table.points.iter().take(12) { println!("   {point:?}"); }
    }
    for driver in session.drivers.iter() {
        let speeds = &driver.speeds;
        assert!(speeds.desired.is_finite() && speeds.next.is_finite() && speeds.distance.is_finite());
    }
    let bytes = postcard::to_allocvec(&session.drivers).expect("they can be written");
    let read: Drivers = postcard::from_bytes(&bytes).expect("and read");
    session.drivers.take_unported();
    assert!(
        read == session.drivers,
        "{name}: the drivers saved and read are others"
    );
    println!(
        "    a state of {} bytes, {} a driver",
        bytes.len(),
        bytes.len() / count.max(1)
    );
    assert!(dangers.is_empty(), "{name}: passed at danger");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn drivers_of_sceneries_see_what_lies_ahead() {
    let Some(files) = files() else { return };
    let usual = "td.scn,zwierzyniec_sm42.scn,calkowo_osobowy.scn,l053_poranek.scn".to_owned();
    let seconds = std::env::var("RSZ_SECONDS")
        .ok()
        .and_then(|time| time.parse().ok());
    for name in std::env::var("RSZ_SCENERY").unwrap_or(usual).split(',') {
        run(&files, name, seconds.unwrap_or(120.0));
    }
}
