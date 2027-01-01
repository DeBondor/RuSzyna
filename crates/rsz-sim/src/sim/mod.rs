// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (state_manager::update, update_scripting_interface), application/drivermode.cpp (update_simulation)
//! A running simulation, and the order of its frame.

mod acts;
#[cfg(feature = "net")]
mod along;
pub mod cabs_heard;
pub(crate) mod conducting;
pub mod desks;
pub(crate) mod ladders;
pub(crate) mod placing;
pub(crate) mod railway;
pub(crate) mod roads;
mod ruling;
pub(crate) mod scripts;
pub mod sky;
pub(crate) mod tapes;
mod tending;
pub(crate) mod timetables;
pub(crate) mod wildlife;

use std::path::Path;
use std::sync::Arc;

use rsz_ai::{Clock, Driver, Drivers, PhysicsLog, Told};
use rsz_cab::guide::{Advice, Goal};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, MemCellId, PHYSICS_DT, PlayerId, Pose, TrackId, VehicleId, WalkerId};
use rsz_events::{Events, Observer, Passage, TrainPlace};
use rsz_physics::FrameTime;
use rsz_script::ladder::vehicle::Ladders;
use rsz_text::Diagnostics;
use rsz_track::buckle::rail_temperature;
use rsz_track::catenary::{Supply, Weather as LineWeather, WireShape};
use rsz_track::{Buckling, Network, Turn, Wires};
use rsz_vehicle::world::{Surroundings, VehicleWorld};
use rsz_vehicle_def::load::{LOAD_WEIGHTS_FILE, read_load_weights};
use rsz_walk::{WalkInput, WalkState};
use rsz_weather::World as Weather;

pub use acts::MOST_ORDER_TEXT;
#[cfg(feature = "net")]
pub(crate) use acts::moves_the_clock;
use desks::Desks;
use railway::{Outlook, Railway, Trackside};
pub(crate) use scripts::Scripts;
use sky::{Sky, Sway, command_of};
pub use tapes::EndedLog;
use wildlife::Wildlife;

use crate::action::Rights;
use crate::happening::Happening;
use crate::load::Content;
use crate::objects::Objects;
use crate::people::{Folk, Player, walker_of};
use crate::record::Records;
use crate::regions::Regions;
use crate::rules::Rules;
use crate::signals::{ASKING_CELL, Dispatch};

/// Steps of the physics in a frame.
pub const STEPS: u32 = 2;
/// How long a frame is \[s\]: the drivers, the events, the cabs and the people act once in it.
pub const FRAME: f64 = STEPS as f64 * PHYSICS_DT;
/// The memory cells of the weather and the time are written once in so many frames: the weather has steps of a tenth of a second.
const CELLS_EVERY: u64 = 5;

/// The temperature of the rails is found once in so many frames.
const HEAT_EVERY: u64 = 50;

/// The wires are hung anew for a temperature which is another by so much \[degrees C\], ice thicker by so much \[m\], and heavier by so
/// much \[kg/m3\].
const WARMER: f64 = 1.0;
const THICKER: f64 = 0.0005;
const DENSER: f64 = 100.0;

/// A running simulation.
pub struct Simulation {
    pub(crate) content: Arc<Content>,
    pub(crate) rules: Rules,
    /// The frames done.
    pub(crate) frame: u64,
    pub(crate) rail: Railway,
    pub(crate) events: Events,
    pub(crate) sky: Sky,
    pub(crate) scripts: Option<Scripts>,
    pub(crate) ladders: Ladders,
    /// Trainsets to be put on the tracks at the beginning of the next frame.
    pub(crate) spawns: Vec<String>,
    pub(crate) folk: Folk,
    pub(crate) desks: Desks,
    /// The cabs which are only heard here. No part of the state.
    pub(crate) cabs_heard: cabs_heard::CabsHeard,
    pub(crate) wildlife: Wildlife,
    pub(crate) records: Records,
    /// Where the vehicles were before the last frame, by their ids.
    pub(crate) before: Vec<Option<Pose>>,
    /// How the wires of the lines made by types hang in the weather there is, with that weather in whole parts.
    hung: Option<([i32; 3], WireShape)>,
    /// Things the players look at, or trains they watch: what is near them isn't simplified either.
    pub(crate) watched: Vec<DVec3>,
    /// The logs of single vehicles.
    pub(crate) logs: tapes::VehicleLogs,
    /// The vehicle whose panel somebody looks at here.
    pub(crate) looks: crate::inspect::Looks,
    /// Doors a conductor shuts, which give their signal first.
    pub(crate) closing: Vec<conducting::Closing>,
    /// The routes which are set, and the obstacles.
    pub(crate) dispatch: Dispatch,
    /// The memory cell the scenery asks for routes by, if it has one.
    pub(crate) asking_cell: Option<MemCellId>,
    /// The regions of the logic, if the scenery was read by them.
    pub(crate) regions: Option<Regions>,
    /// The player lets the clock go its own way, also with the weather of now. No part of the state.
    clock_free: bool,
}

impl std::fmt::Debug for Simulation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Simulation")
            .field("scenery", &self.content.scenery)
            .field("frame", &self.frame)
            .finish_non_exhaustive()
    }
}

impl Simulation {
    /// Begins a scenery: the trains are on their tracks, their drivers have their orders, and no time has passed.
    pub fn new(content: &Arc<Content>, rules: Rules) -> Self {
        let mut simulation = Self::bare(content, content.rules_over(rules));
        if simulation.rules.animals {
            // their models are read now and not in the middle of the drive
            content.platforms();
        }
        simulation.begin();
        simulation.begin_regions();
        simulation
    }

    /// The tracks, the wires and the events, without any vehicle.
    pub(crate) fn bare(content: &Arc<Content>, rules: Rules) -> Self {
        let network = content.network.clone();
        let mut physics = rules.physics.clone();
        if physics.load_weights.is_empty() {
            let weights = read_load_weights(&content.files, LOAD_WEIGHTS_FILE, &Diagnostics::default());
            physics.load_weights = weights
                .unwrap_or_default()
                .into_iter()
                .map(|(name, weight)| (name.to_lowercase(), weight))
                .collect();
        }
        let vehicle_settings = rsz_vehicle::world::Settings {
            friction: rules.vehicles.friction * content.friction,
            ..rules.vehicles
        };
        let mut vehicles = VehicleWorld::new(&network, physics, vehicle_settings, content.seed);
        vehicles.set_threads(rules.threads);
        vehicles.install_buffer_stops(&network, &content.stops.entries(), &Diagnostics::default());
        let (weather, faults) = Weather::new(&content.weather, content.land.stations.clone());
        for fault in faults {
            tracing::warn!("the weather of the scenery: {fault:?}");
        }
        let (traffic, _) = rsz_track::road::Traffic::new(&content.roads, content.seed);
        Self {
            events: Events::new(Arc::clone(&content.program), content.seed),
            rail: Railway {
                content: Arc::clone(content),
                network,
                wires: content.wires.clone(),
                supply: content.supply.clone(),
                vehicles,
                drivers: Drivers::new(content.seed),
                driver_settings: rules.drivers,
                traffic,
                objects: Objects::default(),
                outlook: Outlook::default(),
                manned: Default::default(),
                leads: true,
                later: Vec::new(),
                launched: Vec::new(),
                out: Vec::new(),
                told: None,
                took: Vec::new(),
                strikes: Vec::new(),
                log: None,
            },
            frame: 0,
            sky: Sky::new(weather, 0),
            scripts: None,
            ladders: Ladders::default(),
            spawns: Vec::new(),
            folk: Folk::default(),
            desks: Desks::of(&rules),
            cabs_heard: Default::default(),
            wildlife: Wildlife::new(content.seed, &rules),
            records: Records::default(),
            before: Vec::new(),
            hung: None,
            watched: Vec::new(),
            logs: Default::default(),
            looks: Default::default(),
            closing: Vec::new(),
            dispatch: Dispatch::default(),
            asking_cell: content.program.cell(ASKING_CELL),
            regions: (content.regions.as_ref()).map(|(layout, _)| Regions::new(layout)),
            clock_free: false,
            content: Arc::clone(content),
            rules,
        }
    }

    /// Everything before the first step.
    fn begin(&mut self) {
        let content = Arc::clone(&self.content);
        for effect in content.program.setup() {
            self.rail.carry_out(effect.clone());
        }
        self.look_out();
        let environment = self.sky.environment();
        self.events.write_environment(&environment);
        let faults = Diagnostics::default();
        placing::put_all(
            &content,
            &mut self.rail,
            &mut self.events,
            &content.trains,
            &faults,
        );
        ladders::put(
            &mut self.ladders,
            &self.rail.vehicles,
            &content.files,
            self.rail.vehicles.ids(),
        );
        roads::begin(&content, &mut self.rail, &mut self.events);
        // the events of the tracks under vehicles which stand there at the start
        let standing: Vec<_> = self.rail.vehicles.on_tracks().collect();
        for (vehicle, track) in standing {
            for driven in [true, false] {
                self.events.launch_of_track(
                    &mut self.rail,
                    track,
                    Passage::Standing,
                    driven,
                    vehicle,
                    Some(-1.0),
                );
            }
        }
        self.scripts = Scripts::begin(
            &content,
            &mut self.rail,
            &mut self.events,
            &self.sky,
            &mut self.spawns,
        );
        self.weather_of_scripts();
        self.settle_events();
    }

    /// Goes on by a frame of [`FRAME`] seconds, in the order of the original.
    pub fn step(&mut self) {
        self.frame += 1;
        let now = self.time();
        self.rail.objects.at(now);
        self.remember_places();

        // the clock and the weather, with what the events asked of it in the frame before
        self.follow_weather();
        let moment = self.sky.moment(now, FRAME);
        self.look_out();

        // trains given while the simulation runs
        for text in std::mem::take(&mut self.spawns) {
            let content = Arc::clone(&self.content);
            match placing::put_text(&content, &mut self.rail, &mut self.events, &text) {
                Ok(placed) => ladders::put(&mut self.ladders, &self.rail.vehicles, &content.files, placed),
                Err(why) => tracing::warn!("no train was put on the tracks: {why:?}"),
            }
        }

        // the parts of models which move, for a gate or a turntable may stand elsewhere now
        if self.rail.leads {
            self.events.begin_step(&mut self.rail, moment);
        }
        self.rail.objects.follow(&self.events);
        self.turn_tables();

        self.rail.wires.update(FRAME, &mut Vec::new());
        if let Some(supply) = &mut self.rail.supply {
            supply.update(FRAME);
        }
        self.hang_wires();
        if self.rail.leads {
            let content = Arc::clone(&self.content);
            roads::step(&content, &mut self.rail, &mut self.events, FRAME);
        }
        self.rail.take_launched(&mut self.events);
        for (vehicle, error) in self.ladders.step(self.rail.vehicles.fleet_mut(), FRAME) {
            tracing::debug!(vehicle = vehicle.0, "a program of a vehicle: {error}");
        }

        self.watch_couplers();
        self.step_vehicles();
        self.rail.network.update(FRAME, &mut self.rail.launched);
        self.rail.take_launched(&mut self.events);

        self.desks
            .step(&mut self.rail, &mut self.events, &self.sky, FRAME);
        self.cabs_heard
            .step(&self.content, &mut self.rail, &self.desks, &self.sky, FRAME);
        let heard = &self.cabs_heard;
        self.desks.follow_lights(&self.rail, |id| heard.lighting(id));
        self.follow_conductors();

        if self.rail.leads {
            let observers = self.observers();
            self.events.finish_step(&mut self.rail, &observers);
            if let Some(scripts) = &mut self.scripts {
                scripts.step(
                    &mut self.rail,
                    &mut self.events,
                    &self.sky,
                    now,
                    &mut self.spawns,
                    &observers,
                );
            }
            self.weather_of_scripts();
            self.step_dispatch();
        }
        self.settle_events();

        let ground = if self.rail.leads {
            crate::people::GroundNeed::All
        } else {
            crate::people::GroundNeed::LocalOnly
        };
        self.folk.follow(
            &self.content,
            &self.rail.objects,
            &mut self.rail.vehicles,
            FRAME,
            ground,
        );
        self.step_shake();
        self.folk.step(FRAME, &mut self.rail.out);
        self.wildlife.step(
            now,
            FRAME,
            &self.rail,
            &self.folk,
            &self.desks,
            &self.sky,
            &self.content,
        );
        self.listen_to_drivers();
        self.follow_regions();
        self.records.step(
            FRAME,
            &self.rail,
            &self.events,
            &self.sky,
            &self.folk,
            &self.desks,
        );
        self.write_logs();
    }

    fn remember_places(&mut self) {
        self.before.clear();
        for vehicle in self.rail.vehicles.vehicles() {
            self.before.resize(vehicle.id().index(), None);
            self.before.push(Some(vehicle.state.frame.pose()));
        }
    }

    fn follow_weather(&mut self) {
        if self.rail.leads {
            for change in self.events.environment_changes() {
                let command = command_of(change);
                if self.sky.is_of_session() {
                    // the host tells it to all, itself among them
                    self.rail.out.push(Happening::WeatherAsked(command));
                } else if let Err(error) = self.sky.apply(&command) {
                    tracing::warn!("an event changed the weather: {error}");
                }
            }
        }
        self.sky.advance_to(self.steps());
        if self.rail.leads && (self.frame % CELLS_EVERY == 1 || !self.events.environment_changes().is_empty())
        {
            let environment = self.sky.environment();
            self.events.write_environment(&environment);
        }
        let world = self.sky.world();
        let physics = self.rail.vehicles.fleet_mut().settings_mut();
        physics.air_temperature = world.temperature();
        let network = &mut self.rail.network;
        // a rail in the sun takes its time to warm up: once in a while is enough
        if (network.settings().buckling == Buckling::Automatic || network.settings().rail_joints)
            && self.frame.is_multiple_of(HEAT_EVERY)
        {
            let heat = rail_temperature(
                world.temperature().into(),
                world.view().sun.height.into(),
                world.overcast().into(),
            );
            network.set_rail_temperature(heat);
        }
    }

    /// What the drivers see of the time, the light and the weather.
    fn look_out(&mut self) {
        let time = self.sky.time();
        let world = self.sky.world();
        self.rail.outlook = Outlook {
            clock: Clock {
                hour: time.hour.into(),
                minute: time.minute.into(),
                second: time.second,
            },
            brightness: world.light().level.into(),
            grip: world
                .friction(&self.rail.vehicles.fleet().settings().weather)
                .into(),
        };
        self.rail.manned = self.desks.vehicles();
    }

    fn step_vehicles(&mut self) {
        let frame = FrameTime::of_steps(STEPS);
        let content = Arc::clone(&self.content);
        let physics = self.rail.vehicles.fleet().settings().weather;
        let weather = self.sky.around(&physics);
        let sway = Sway::new(&self.sky, &physics);
        let hung = self.hung.take();
        let slack = hung.as_ref().map(|(_, shape)| shape);
        let sway = |wire: &rsz_track::Wire, along: f64| {
            let blown = sway.at(wire, along);
            slack.map_or(blown, |slack| blown + slack.offset(wire, along))
        };
        let mut observers = self.folk.places();
        observers.extend(&self.watched);

        // a macro, for each borrow lasts only as long as the call it is for
        macro_rules! around {
            ($rail:ident, $events:ident, $cells:ident, $signs:ident) => {
                Surroundings {
                    network: &mut $rail.network,
                    wires: &mut $rail.wires,
                    supply: $rail.supply.as_mut(),
                    weather,
                    terrain: &content.ground,
                    sway: &sway,
                    cells: &$cells,
                    points: Some(&content.points),
                    signs: &$signs,
                    observers: &observers,
                }
            };
        }
        {
            let (rail, events) = (&mut self.rail, &self.events);
            let cells = |cell| events.cell(cell).map(|contents| contents.values);
            let signs = Trackside(events);
            let mut around = around!(rail, events, cells, signs);
            rail.vehicles.begin(&mut around, frame);
        }
        for id in self.rail.vehicles.ids() {
            let rail = &mut self.rail;
            if let Some(time) = rail.vehicles.prepare(id, &rail.network, frame)
                && rail.drivers.get(id).is_some()
            {
                rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.update(around, id, time);
                });
            }
        }
        let report = {
            let (rail, events) = (&mut self.rail, &self.events);
            let cells = |cell| events.cell(cell).map(|contents| contents.values);
            let signs = Trackside(events);
            let mut around = around!(rail, events, cells, signs);
            rail.vehicles.finish(&mut around, frame)
        };
        self.hung = hung;
        let removed = !report.removed.is_empty();
        for id in &report.removed {
            self.desks.drop_desk(*id);
            self.ladders.remove(*id);
        }
        self.rail.take_report(&mut self.events, report);
        if removed {
            self.rail
                .with_drivers(&mut self.events, |drivers, around| drivers.forget_gone(around));
        }
    }

    /// The wires of the lines made by types hang lower in the heat and under ice. They are hung anew as the weather has changed by a part
    /// one could notice, so that it is the same after a save and on every machine.
    fn hang_wires(&mut self) {
        let Some(line) = &self.content.line else { return };
        let world = self.sky.world();
        let snow = world.snow();
        let parts = [
            (f64::from(world.temperature()) / WARMER).round() as i32,
            (f64::from(snow.wire_ice_total()) / THICKER).round() as i32,
            (f64::from(snow.wire_ice_density()) / DENSER).round() as i32,
        ];
        if self.hung.as_ref().is_some_and(|(known, _)| *known == parts) {
            return;
        }
        let weather = LineWeather {
            temperature: f64::from(parts[0]) * WARMER,
            ice: f64::from(parts[1]) * THICKER,
            ice_density: f64::from(parts[2]) * DENSER,
        };
        self.hung = Some((parts, WireShape::new(line, &weather)));
    }

    /// The turntables stand as their models do.
    fn turn_tables(&mut self) {
        let network = &mut self.rail.network;
        for (track, model) in &self.content.tables {
            if network.state(*track).set == 0 {
                continue;
            }
            let Some(place) = self.content.model(*model) else {
                continue;
            };
            let part = self
                .rail
                .objects
                .get(*model)
                .and_then(|state| state.parts.first());
            // the turn about the upright axis is the third one of an event, and its shift has its axes in the order of a model
            let turn = Turn {
                angle: place.angles.y + part.map_or(0.0, |part| part.angles.z),
                shift: part.map_or(DVec3::ZERO, |part| {
                    DVec3::new(-part.shift.x, part.shift.z, part.shift.y)
                }),
            };
            network.turn(*track, turn, &mut self.rail.launched);
        }
    }

    /// Does what waited for the events, and the effects of the tracks which came of them.
    pub(crate) fn settle_events(&mut self) {
        self.rail.catch_up(&mut self.events);
        self.rail.take_launched(&mut self.events);
        self.flush();
        self.rail.catch_up(&mut self.events);
        self.rail.take_launched(&mut self.events);
    }

    /// What commands and placings did since the last movement is told now, so that nothing waits between two frames: neither for who
    /// saves the state, nor for who hears it.
    fn flush(&mut self) {
        let still = FrameTime { dt: 0.0, steps: 0 };
        let rail = &mut self.rail;
        let mut around = Surroundings::of(&mut rail.network, &mut rail.wires);
        let report = rail.vehicles.finish(&mut around, still);
        rail.take_report(&mut self.events, report);
    }

    /// Who sets launchers off by being near them, with the keys they hold.
    fn observers(&self) -> Vec<Observer> {
        let mut observers = Vec::new();
        for player in self.folk.players() {
            let Some(position) = self.folk.feet(walker_of(player.id)) else {
                continue;
            };
            let train = self.desks.of_player(player.id).and_then(|id| {
                let vehicle = self.rail.vehicles.vehicle(id)?;
                let body = self.rail.vehicles.fleet().vehicle(id)?;
                Some(TrainPlace {
                    head: vehicle.end(rsz_core::End::Front),
                    velocity: body.state.body.velocity * 3.6,
                })
            });
            observers.push(Observer {
                position,
                train,
                keys: player.keys.0.clone(),
                shift: player.keys.1,
            });
        }
        observers
    }

    /// Carries out what the drivers tell, and passes it on.
    fn listen_to_drivers(&mut self) {
        for telling in self.rail.drivers.take_told() {
            match &telling.what {
                Told::Destination {
                    vehicles,
                    station,
                    train,
                } => {
                    let all = || {
                        placing::train_of(&self.rail, telling.by)
                            .into_iter()
                            .map(|(id, _)| id)
                    };
                    for id in vehicles.clone().unwrap_or_else(|| all().collect()) {
                        self.rail.vehicles.set_destination(id, station, train);
                    }
                }
                Told::DestinationOver => {
                    for (id, _) in placing::train_of(&self.rail, telling.by) {
                        self.rail.vehicles.clear_destination(id);
                    }
                }
                Told::HornRequested { .. } => self.wildlife.hear(telling.by),
                Told::BrakesNotCharged { level, reference } => {
                    let train = self.name_of(telling.by);
                    tracing::info!(
                        "{train}: the brakes got to {level:.2} of {reference:.2} bar, it starts all the same"
                    );
                }
                Told::PowerStall { wire } => {
                    let train = self.name_of(telling.by);
                    let why = if *wire {
                        "the wire over it is dead"
                    } else {
                        "there is no wire over it"
                    };
                    tracing::info!("{train}: stands with its pantographs up and has no voltage, {why}");
                }
                _ => {}
            }
            self.records.hear(&telling, &self.rail, &self.events);
            self.rail.out.push(Happening::Driver(telling));
        }
    }

    /// The steps of the physics done so far.
    pub fn steps(&self) -> u64 {
        self.frame * u64::from(STEPS)
    }

    /// The frames done so far.
    pub fn frames(&self) -> u64 {
        self.frame
    }

    /// The time since the start \[s\].
    pub fn time(&self) -> f64 {
        self.frame as f64 * FRAME
    }

    /// The scenery.
    pub fn content(&self) -> &Arc<Content> {
        &self.content
    }

    /// Whether the clock is that of the player's computer, since the weather is that of now: it can't be set then.
    pub fn is_clock_locked(&self) -> bool {
        self.content.is_clock_locked() && !self.clock_free
    }

    /// The player lets the clock go its own way, also with the weather of now (`weather.live.locktime no`). In a session the machine of the
    /// host has the last word.
    pub fn set_clock_free(&mut self, free: bool) {
        self.clock_free = free;
    }

    /// Whether a change of the weather would set a clock which can't be set.
    pub(crate) fn locks(&self, command: &rsz_weather::Command) -> bool {
        matches!(command, rsz_weather::Command::Clock { .. }) && self.is_clock_locked()
    }

    /// The rules it goes by now.
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The vehicles.
    pub fn vehicles(&self) -> &VehicleWorld {
        &self.rail.vehicles
    }

    /// The tracks.
    pub fn network(&self) -> &Network {
        &self.rail.network
    }

    /// Tells how long the blades of the switches are, as [`rsz_track::look::Look::blade_lengths`] has them: there the wheels clatter.
    pub fn set_blade_lengths(&mut self, lengths: impl IntoIterator<Item = (TrackId, [f64; 2])>) {
        self.rail.network.set_blade_lengths(lengths);
    }

    /// The overhead wires.
    pub fn wires(&self) -> &Wires {
        &self.rail.wires
    }

    /// The current of the lines made by types: substations, breakers, disconnectors. None in a scenery with older wires only.
    pub fn supply(&self) -> Option<&Supply> {
        self.rail.supply.as_ref()
    }

    /// The driver in a vehicle, a person's or the program's: his timetable, his hints and what he sees ahead.
    pub fn driver(&self, vehicle: VehicleId) -> Option<&Driver> {
        self.rail.drivers.get(vehicle)
    }

    /// All drivers.
    pub fn drivers(&self) -> &Drivers {
        &self.rail.drivers
    }

    /// The events with the memory cells.
    pub fn events(&self) -> &Events {
        &self.events
    }

    /// From now on it is noted which events run and what they write into memory cells, for [`Simulation::take_event_log`].
    pub(crate) fn log_events(&mut self) {
        self.rail.log.get_or_insert_default();
    }

    /// What was noted since this was asked last.
    pub(crate) fn take_event_log(&mut self) -> Vec<String> {
        self.rail.log.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// The models of the scenery which changed.
    pub fn objects(&self) -> &Objects {
        &self.rail.objects
    }

    /// The weather and the clock.
    pub fn sky(&self) -> &Sky {
        &self.sky
    }

    /// The people, with the ground and the vehicles around them.
    pub fn folk(&self) -> &Folk {
        &self.folk
    }

    /// The cabs with people in them.
    pub fn desks(&self) -> &Desks {
        &self.desks
    }

    /// How the lights of the desk of a vehicle are switched, whatever machine it is at. All are out where nobody works.
    pub fn lighting(&self, vehicle: VehicleId) -> rsz_cab::Lighting {
        self.desks
            .get(vehicle)
            .map_or_else(|| self.cabs_heard.lighting(vehicle), |desk| desk.cab.lighting())
    }

    /// The same, to take the sounds of a cab, to touch its screens and to set how the keys work.
    pub fn desks_mut(&mut self) -> &mut Desks {
        &mut self.desks
    }

    /// The animals beside the line.
    pub fn wildlife(&self) -> &Wildlife {
        &self.wildlife
    }

    /// The black box and the driving log.
    pub fn records(&self) -> &Records {
        &self.records
    }

    /// The same, to begin and to end a recording.
    pub fn records_mut(&mut self) -> &mut Records {
        &mut self.records
    }

    fn name_of(&self, vehicle: VehicleId) -> &str {
        self.rail
            .vehicles
            .vehicle(vehicle)
            .map_or("a vehicle", |vehicle| vehicle.name())
    }

    /// The drivers write down the physics of their trains from now on, each vehicle into its `<name>.dat` in a folder (`physicslog`,
    /// `physicslog.trains`); [`PhysicsLog::Off`] is an end of it. Returns what went wrong with which of the files before.
    pub fn log_physics(&mut self, of: PhysicsLog, folder: &Path) -> std::io::Result<Vec<(String, String)>> {
        let faults = self.records.end_tapes();
        self.rail.driver_settings.physics_log = of;
        self.rules.drivers.physics_log = of;
        if of != PhysicsLog::Off
            && let Err(error) = self.records.begin_tapes(folder)
        {
            self.rail.driver_settings.physics_log = PhysicsLog::Off;
            self.rules.drivers.physics_log = PhysicsLog::Off;
            return Err(error);
        }
        Ok(faults)
    }

    /// The programs of the controllers of the vehicles. Whoever puts a vehicle down gives it one here.
    pub fn ladders_mut(&mut self) -> &mut Ladders {
        &mut self.ladders
    }

    /// What happened since this was asked last, in the order it did.
    pub fn take_happenings(&mut self) -> Vec<Happening> {
        std::mem::take(&mut self.rail.out)
    }

    /// Places somebody looks at from afar: the vehicles near them aren't simplified.
    pub fn watch(&mut self, places: Vec<DVec3>) {
        self.watched = places;
    }

    /// Somebody comes to play, on foot at a place in the world. Their feet look for the ground below it.
    pub fn enter(&mut self, player: Player, position: DVec3, yaw: f64) {
        self.folk.enter(player, position, yaw);
        let ground = if self.rail.leads {
            crate::people::GroundNeed::All
        } else {
            crate::people::GroundNeed::LocalOnly
        };
        self.folk.follow(
            &self.content,
            &self.rail.objects,
            &mut self.rail.vehicles,
            0.0,
            ground,
        );
    }

    /// Somebody who plays alone, and may do everything.
    pub fn enter_alone(&mut self, name: &str, position: DVec3, yaw: f64) -> PlayerId {
        let id = PlayerId(0);
        let player = Player {
            id,
            name: name.to_owned(),
            rights: Rights::ALL,
            outfit: 0,
            remote: false,
            keys: Default::default(),
        };
        self.enter(player, position, yaw);
        id
    }

    /// Somebody leaves. Their train is stopped and braked.
    pub fn leave(&mut self, player: PlayerId) -> bool {
        if let Some(vehicle) = self.desks.of_player(player) {
            self.desks.leave(
                player,
                vehicle,
                crate::action::Leaving::Braked,
                &mut self.rail,
                &mut self.events,
            );
        }
        self.folk.leave(player)
    }

    /// Changes the name or the rights of a player.
    pub fn player_mut(&mut self, id: PlayerId) -> Option<&mut Player> {
        self.folk.player_mut(id)
    }

    /// What the keys of a player ask of their person from now on.
    pub fn walk(&mut self, player: PlayerId, input: WalkInput) -> bool {
        self.folk.walk(player, input)
    }

    /// Puts a person somewhere at once, without a question: at the start, or by the host.
    pub fn place_person(&mut self, id: WalkerId, frame: Frame, position: DVec3, yaw: f64) {
        self.folk.place(id, frame, position, yaw);
        let ground = if self.rail.leads {
            crate::people::GroundNeed::All
        } else {
            crate::people::GroundNeed::LocalOnly
        };
        self.folk.follow(
            &self.content,
            &self.rail.objects,
            &mut self.rail.vehicles,
            0.0,
            ground,
        );
    }

    /// The same for a place another machine told: at that of a seat the person sits.
    #[cfg(feature = "net")]
    pub(crate) fn put_person_back(&mut self, id: WalkerId, frame: Frame, position: DVec3, yaw: f64) {
        self.folk.put_back(id, frame, position, yaw);
        let ground = if self.rail.leads {
            crate::people::GroundNeed::All
        } else {
            crate::people::GroundNeed::LocalOnly
        };
        self.folk.follow(
            &self.content,
            &self.rail.objects,
            &mut self.rail.vehicles,
            0.0,
            ground,
        );
    }

    /// Where the person of a player is, for a game which walks them itself. It is believed.
    pub fn show_person(&mut self, player: PlayerId, state: &WalkState) {
        self.folk.show_own(walker_of(player), state);
    }

    /// Lights the torch of a player or puts it out: the others see it.
    pub fn set_torch(&mut self, player: PlayerId, lit: bool) {
        self.folk.set_torch(player, lit);
    }

    /// The next thing a player at a desk has to do to get the train ready or moving. None on foot.
    pub fn advise(&mut self, player: PlayerId, goal: Goal) -> Option<Advice> {
        let vehicle = self.desks.of_player(player)?;
        let desk = self.desks.get_mut(vehicle)?;
        desk.cab.advise(goal, self.rail.vehicles.fleet_mut())
    }

    /// Whether a step of the driver in a vehicle is done, whoever he is and whether it was asked of him or not. None is without a driver.
    pub fn is_step_done(&mut self, vehicle: VehicleId, hint: rsz_ai::Hint, parameter: f32) -> bool {
        self.rail.with_drivers(&mut self.events, |drivers, around| {
            drivers.is_step_done(around, vehicle, hint, parameter)
        })
    }

    /// The high voltage of a vehicle, from its pantographs or from the other vehicles of its train \[V\].
    pub fn high_voltage(&mut self, vehicle: VehicleId) -> Option<f64> {
        let fleet = self.rail.vehicles.fleet_mut();
        let of_train = fleet.with_turn(vehicle, |turn| {
            rsz_physics::electrics::trainset_high_voltage(turn)
        })?;
        let own = fleet
            .vehicle(vehicle)?
            .state
            .electrics
            .pantograph_circuit
            .supply_voltage;
        Some(own.max(of_train))
    }

    /// Puts a person down at the desk of a cab at once, without a question. They still have to take it.
    pub fn seat_person(&mut self, id: WalkerId, vehicle: VehicleId, cab: u8) -> bool {
        self.folk
            .seat_at_desk(id, vehicle, cab, &self.content, &self.rail.vehicles)
    }

    /// Gives a whole train a speed at once, towards the front of one of its vehicles \[m/s\]: for experiments and tests.
    ///
    /// A train which is led so frame by frame has the acceleration of that and not the one of its forces alone, as the other machines
    /// carry its way on by it. A speed which no train comes to in a frame is a blow, which leaves the acceleration.
    pub fn push_train(&mut self, vehicle: VehicleId, speed: f64) {
        /// No train pulls nor brakes harder \[m/s2\].
        const HARDEST: f64 = 3.0;
        for (id, same_way) in placing::train_of(&self.rail, vehicle) {
            let velocity = if same_way { speed } else { -speed };
            let body = |vehicle: &rsz_physics::Vehicle| {
                (vehicle.state.body.velocity, vehicle.state.body.acceleration)
            };
            let before = self.rail.vehicles.fleet_mut().vehicle(id).map(body);
            let order = rsz_physics::VehicleCommand::SetVelocity { velocity };
            if let Err(error) = self.rail.vehicles.command(id, order) {
                tracing::warn!("{error}");
                continue;
            }
            // the forces have changed the speed since the last push: what they did counts as well
            let gained = before.map(|(before, by_forces)| (velocity - before) / FRAME + by_forces);
            if let Some(gained) = gained.filter(|gained| gained.abs() <= HARDEST)
                && let Some(vehicle) = self.rail.vehicles.fleet_mut().vehicle_mut(id)
            {
                vehicle.state.body.smooth_acceleration = gained;
            }
        }
    }

    /// The train of a driver is on its way to the stop after the next one at once: for experiments and tests.
    pub fn next_stop(&mut self, vehicle: VehicleId) {
        if let Some(driver) = self.rail.drivers.get_mut(vehicle) {
            driver.service.run.advance();
        }
    }

    /// Whom the trains near players are to be reckoned with the physical model of the couplers for, beside those of the players.
    pub(crate) fn watch_couplers(&mut self) {
        let manned = self.desks.vehicles().into_iter().collect();
        self.rail.vehicles.watch_trains(manned);
    }

    /// Updates the cab and interior shake for every vehicle somebody rides in or sits at a desk of, and clears it for any other.
    fn step_shake(&mut self) {
        let strength = rsz_vehicle::shake::Strength::default();
        let rest = rsz_vehicle::shake::Shake::default();
        for id in self.rail.vehicles.ids() {
            let occupied = self.desks.get(id).is_some()
                || self
                    .rail
                    .vehicles
                    .vehicle(id)
                    .is_some_and(|vehicle| vehicle.state.riders > 0);
            if occupied {
                self.rail
                    .vehicles
                    .shake(id, strength, true, &self.rail.network, self.frame, FRAME);
            } else if self
                .rail
                .vehicles
                .vehicle(id)
                .is_some_and(|vehicle| vehicle.state.shake != rest)
            {
                self.rail.vehicles.reset_shake(id);
            }
        }
    }
}
