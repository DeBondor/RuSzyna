// SPDX-License-Identifier: MPL-2.0
//! A session with real sceneries and vehicles, for the tests on an installation: the vehicles, their drivers, the events, the
//! switches and the wires, and nothing else.
#![allow(dead_code, reason = "each test uses a part of it")]

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_ai::{Around, Clock, DepartureCall, Driver, Drivers, EventSigns, PhysicsLog, Settings, Timetables};
use rsz_core::{EventId, InstanceId, MemCellId, Rng, TrackId, VehicleId};
use rsz_events::{Effect, Events, Linker, Moment, Program, World};
use rsz_physics::{Event, FrameTime, VehicleState};
use rsz_scenery::timetable::{Timetable, Unread};
use rsz_scenery::{Item, Options, Scenery};
use rsz_text::{Diagnostics, FileBytes, Files, MemoryFiles};
use rsz_track::{Names, Network, Wires};
use rsz_vehicle::world::placing::Seat;
use rsz_vehicle::world::{Stock, Surroundings, VehicleWorld};
use rsz_vehicle_def::{VehicleSource, read_vehicle};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// The time of a frame, two steps of the physics \[s\].
pub const FRAME: f64 = 0.02;

/// Does something with the vehicles stepped on this one thread: on a machine busy with something else a frame waits long for others.
pub fn on_one_thread<R: Send>(work: impl FnOnce() -> R + Send) -> R {
    let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build();
    pool.expect("the system gives a thread").install(work)
}

/// The files of a folder laid out like an installation, with some made by the test over them.
pub struct Content {
    below: Vfs,
    pub over: MemoryFiles,
}

impl Content {
    fn of(folders: &[PathBuf]) -> Self {
        let layers = folders.iter().enumerate().map(|(number, folder)| {
            let source = if number == 0 {
                LayerSource::installation(folder)
            } else {
                LayerSource::addon("testowo", folder)
            };
            Arc::new(Layer::scan(source).expect("the folder can be read"))
        });
        Self {
            below: Vfs::new(layers.collect()).expect("they have no conflicts"),
            over: MemoryFiles::default(),
        }
    }

    /// The installation, if there is one.
    pub fn installation() -> Option<Self> {
        std::env::var_os("RSZ_MASZYNA_DIR").map(|folder| Self::of(&[folder.into()]))
    }

    /// The small world of RuSzyna's own.
    pub fn testowo() -> Self {
        Self::of(&[testowo()])
    }

    /// The same with the vehicles of the installation, if there is one.
    pub fn testowo_and_installation() -> Option<Self> {
        std::env::var_os("RSZ_MASZYNA_DIR").map(|folder| Self::of(&[folder.into(), testowo()]))
    }

    /// The text of a file, whatever its letters are written in.
    pub fn text(&self, path: &str) -> Option<String> {
        let bytes = self.open(path).ok()?;
        Some(match std::str::from_utf8(bytes.as_slice()) {
            Ok(text) => text.to_owned(),
            Err(_) => bytes.as_slice().iter().map(|byte| char::from(*byte)).collect(),
        })
    }
}

fn testowo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo")
}

impl Files for Content {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        self.over.open(path).or_else(|_| Files::open(&self.below, path))
    }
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

pub struct Tables<'f>(pub &'f Content);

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

/// The weights of a piece of each load.
fn load_weights(content: &Content) -> BTreeMap<String, f32> {
    let text = content.text("data/load_weights.txt").unwrap_or_default();
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .filter_map(|(name, weight)| Some((name.trim().to_lowercase(), weight.trim().parse().ok()?)))
        .collect()
}

pub struct Session<'f> {
    pub events: Events,
    pub network: Network,
    pub wires: Wires,
    pub vehicles: VehicleWorld,
    pub drivers: Drivers,
    pub tables: Tables<'f>,
    pub settings: Settings,
    pub now: f64,
    /// The time of the day it begins at, in minutes.
    pub begins: i32,
    /// What commands taken from cells asked of the world.
    asked: Vec<Effect>,
    launched: Vec<rsz_track::Effect>,
    /// What happened to the vehicles which mustn't.
    pub accidents: Vec<String>,
    /// The time in the drivers' turns.
    pub thinking: Duration,
    /// The longest one, whose it was, and when.
    pub longest: (Duration, VehicleId, f64),
    pub commands: usize,
    /// Vehicles which couldn't be put down.
    pub lost: Vec<String>,
}

impl<'f> Session<'f> {
    /// `RSZ_SEED` makes other dice of it.
    pub fn new(content: &'f Content, name: &str) -> Self {
        let seed = std::env::var("RSZ_SEED")
            .ok()
            .and_then(|seed| seed.parse().ok())
            .unwrap_or(1);
        let told = Diagnostics::default();
        let options = Options {
            geometry: false,
            ..Options::default()
        };
        let scenery = Scenery::read(content, name, &options, &told).expect("it is there");
        let program = Arc::new(Linker::link(&scenery.entries, &Default::default(), &|_, _| true));
        let mut network = Network::new(&scenery.entries, &Known(&program), Default::default(), &told);
        let physics = rsz_physics::Settings {
            load_weights: load_weights(content),
            ..Default::default()
        };
        // nobody looks on here, and a train far from everybody goes in steps of several frames
        let settings = rsz_vehicle::world::Settings {
            kinematic_radius: 0.0,
            ..Default::default()
        };
        let mut vehicles = VehicleWorld::new(&network, physics, settings, seed);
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
                let read = read_vehicle(content, source, Some(&mut random), &Diagnostics::default());
                Stock::new(read.ok()?, None).ok()
            });
            known.clone()
        };
        let (mut orders, mut lost, mut begins) = (Vec::new(), Vec::new(), 12 * 60);
        for entry in &scenery.entries {
            match &entry.item {
                Item::Trainset(trainset) => {
                    let placed = vehicles.place_trainset(&mut network, trainset, &mut find, &mut |_| None);
                    orders.extend(placed.order);
                    lost.extend(placed.errors.iter().map(|error| format!("{error:?}")));
                }
                Item::Vehicle(vehicle) => match find(vehicle)
                    .map(|stock| vehicles.place_alone(&mut network, vehicle, stock, None))
                {
                    Some(Ok((_, order))) => orders.extend(order),
                    _ => lost.push(format!("{}/{}", vehicle.folder, vehicle.definition)),
                },
                Item::Time(time) => begins = 60 * i32::from(time.hour) + i32::from(time.minute),
                _ => {}
            }
        }
        let mut session = Self {
            events: Events::new(program, seed),
            wires: Wires::new(&scenery.entries, &told),
            network,
            vehicles,
            drivers: Drivers::new(seed),
            tables: Tables(content),
            settings: Settings::default(),
            now: 0.0,
            begins,
            asked: Vec::new(),
            launched: Vec::new(),
            accidents: Vec::new(),
            thinking: Duration::ZERO,
            longest: (Duration::ZERO, VehicleId(0), 0.0),
            commands: 0,
            lost,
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
        session
    }

    /// Writes the physics log of all who drive, road vehicles too.
    pub fn log_physics(&mut self) {
        self.settings.physics_log = PhysicsLog::All;
    }

    pub fn act<R>(&mut self, work: impl FnOnce(&mut Around<'_>, &mut Drivers) -> R) -> R {
        let clock = self.clock();
        let mut signs = EventSigns::new(&mut self.events);
        let mut around = Around {
            vehicles: &mut self.vehicles,
            network: &self.network,
            signs: &mut signs,
            timetables: &self.tables,
            settings: self.settings,
            clock,
            brightness: 1.0,
            grip: 1.0,
        };
        let result = work(&mut around, &mut self.drivers);
        self.asked.append(&mut signs.effects);
        result
    }

    pub fn clock(&self) -> Clock {
        let minutes = self.begins + (self.now / 60.0) as i32;
        Clock {
            hour: minutes / 60 % 24,
            minute: minutes % 60,
            second: self.now % 60.0,
        }
    }

    pub fn state(&self, id: VehicleId) -> &VehicleState {
        &self.vehicles.fleet().vehicle(id).expect("it is there").state
    }

    pub fn driver(&self, id: VehicleId) -> &Driver {
        self.drivers.get(id).expect("he is there")
    }

    pub fn name(&self, id: VehicleId) -> &str {
        self.vehicles.vehicle(id).map_or("", |vehicle| vehicle.name())
    }

    /// Sets an event off, as a key would.
    pub fn launch(&mut self, event: &str) {
        let event = self.events.program().event(event).expect("the scenery has it");
        let mut seen = Seen {
            network: &self.network,
            vehicles: &self.vehicles,
            drivers: &self.drivers,
            asked: Vec::new(),
        };
        self.events.launch(&mut seen, event, None);
        let asked = seen.asked;
        self.carry_out(asked);
    }

    /// Does what the events ask of the drivers, the switches and the tracks.
    fn carry_out(&mut self, asked: Vec<Effect>) {
        for effect in asked {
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
                    self.network.throw(track, state, 0.0, -1.0, &mut self.launched);
                }
                Effect::TrackVelocity { track, velocity } => self.network.set_velocity(track, velocity),
                _ => {}
            }
        }
    }

    fn run_events(&mut self) {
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
        for effect in std::mem::take(&mut self.launched) {
            match effect {
                rsz_track::Effect::Event {
                    event,
                    vehicle,
                    behind,
                } => {
                    let waiting = behind.and_then(|behind| self.events.queued_time(behind));
                    let delay = waiting.map_or(0.0, |time| rsz_events::delay_behind(time, self.now));
                    self.events.launch_later(&mut seen, event, vehicle, delay);
                }
                rsz_track::Effect::Section { section, busy } => {
                    let cell = self.network.sections().get(section.index());
                    if let Some(cell) = cell.and_then(|section| section.cell) {
                        let value = self.events.cell(cell).map_or(0.0, |cell| cell.values[1]) as i32;
                        let value = if busy { value | 1 } else { value & !0xff };
                        self.events.write_cell(cell, None, [None, Some(f64::from(value))]);
                    }
                }
                _ => {}
            }
        }
        let first = self.drivers.iter().find(|driver| driver.service.run.count() > 0);
        let place = first.and_then(|driver| self.vehicles.vehicle(driver.vehicle));
        let observer = rsz_events::Observer {
            position: place.map_or_else(Default::default, |vehicle| vehicle.state.frame.position),
            ..Default::default()
        };
        self.events.finish_step(&mut seen, &[observer]);
        let asked = seen.asked;
        self.carry_out(asked);
    }

    /// A frame of the simulation, in the order of the game.
    pub fn frame(&mut self) {
        self.now += FRAME;
        self.run_events();
        let frame = FrameTime::of_steps(2);
        self.wires.update(FRAME, &mut Vec::new());
        self.vehicles
            .begin(&mut Surroundings::of(&mut self.network, &mut self.wires), frame);
        for id in self.vehicles.ids() {
            let Some(time) = self.vehicles.prepare(id, &self.network, frame) else {
                continue;
            };
            if self.drivers.get(id).is_none() {
                continue;
            }
            let start = Instant::now();
            self.act(|around, drivers| drivers.update(around, id, time));
            let took = start.elapsed();
            self.thinking += took;
            if took > self.longest.0 {
                self.longest = (took, id, self.now);
            }
        }
        let report = self
            .vehicles
            .finish(&mut Surroundings::of(&mut self.network, &mut self.wires), frame);
        self.launched.extend(report.effects);
        for happened in report.events {
            if let Event::Derailed { .. } | Event::CouplerBroke { .. } | Event::Crushed { .. } =
                happened.event
            {
                let text = format!(
                    "{:.1} s, {}: {:?}",
                    self.now,
                    self.name(happened.vehicle),
                    happened.event
                );
                self.accidents.push(text);
            }
        }
    }
}

/// Seconds between the lines which tell what a driver does, if somebody asked for them with `RSZ_TRACE`.
pub fn trace() -> Option<f64> {
    std::env::var("RSZ_TRACE").ok()?.parse().ok()
}

/// A line of what a driver does.
pub fn tell(session: &Session<'_>, id: VehicleId) {
    let Some(driver) = session.drivers.get(id) else {
        return;
    };
    let (own, motors) = (session.state(id), session.state(driver.controlling));
    let brakes = &own.air.brakes;
    let hints: Vec<String> = driver
        .hints
        .iter()
        .map(|waiting| format!("{:?}", waiting.hint))
        .collect();
    println!(
        "{:6.1} v={:5.1} want={:5.1} next={:5.1}@{:6.1} acc={:5.2}/{:5.2} g={:5.3} | {:?} eng={} act={:4.1} rdy={} stop={:?} | \
         main={}/{} dir={} I={:6.0} F={:7.0} U={:4.0} lb={} | h={:5.2} bcp={:4.2} pipe={:4.2} main={:4.1} loc={:3.1} fb={:7.0} | {}",
        session.now,
        own.body.speed,
        driver.speeds.desired,
        driver.speeds.next,
        driver.speeds.distance,
        driver.speeds.acceleration,
        driver.train.acceleration,
        driver.train.gravity,
        driver.assignment.list.current(),
        u8::from(driver.power.engine_active),
        driver.timers.action,
        u8::from(driver.train.ready),
        driver.stop_reason,
        motors.controllers.main,
        motors.controllers.second,
        own.controllers.direction,
        motors.traction.motor_current,
        motors.traction.force,
        driver.power.voltage,
        u8::from(motors.traction.main.line_breaker.closed),
        driver.braking.handle,
        brakes.cylinder_pressure,
        own.air.brake_pipe.pressure,
        own.air.supply.main_reservoir_pressure,
        brakes.levers.independent,
        own.body.forces.braking,
        hints.join(" "),
    );
    if std::env::var_os("RSZ_TRACE_LEVERS").is_some() {
        println!(
            "LEVERS {:.3} {} {} {} {} {} {} {} {}",
            session.now,
            brakes.levers.handle_smooth,
            brakes.levers.independent,
            motors.controllers.main,
            motors.controllers.second,
            u8::from(brakes.distributor.base().releaser()),
            own.body.velocity * 3.6,
            brakes.cylinder_pressure,
            own.air.brake_pipe.pressure,
        );
    }
    if std::env::var_os("RSZ_TRACE_BRAKES").is_some() {
        // cylinder, auxiliary reservoir, chamber, pipe and status of each brake
        for (vehicle, _) in
            session
                .vehicles
                .train(id, rsz_core::End::Front, rsz_vehicle_def::fiz::Couplings::COUPLER)
        {
            let air = &session.state(vehicle).air;
            let base = air.brakes.distributor.base();
            println!(
                "         {}: bcp={:4.2} aux={:4.2} chamber={:4.2} control={:4.2} pipe={:4.2} loc={:4.2} {:?}",
                session.name(vehicle),
                air.brakes.cylinder_pressure,
                base.auxiliary.pressure(),
                base.chamber.pressure(),
                air.brakes.distributor.control_pressure(),
                air.brake_pipe.pressure,
                air.brakes.independent_cylinder_pressure,
                base.status,
            );
        }
    }
}
