// SPDX-License-Identifier: MPL-2.0
//! Trains with drivers on small sceneries written as text, for the tests.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_core::{EventId, InstanceId, MemCellId, VehicleId};
use rsz_events::signalling::{Head, Indication, SignalCell};
use rsz_events::{Events, Linker, Options, Program};
use rsz_physics::rig::wagon;
use rsz_physics::{FrameTime, VehicleCommand};
use rsz_scenery::Scenery;
use rsz_scenery::timetable::{Clock as Time, Fault, StationName, Stop, Timetable, Unread, station_ascii};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_track::road::{RoadPlan, Roads, Traffic};
use rsz_track::{Names, Network, Wires};
use rsz_vehicle::world::placing::{Placing, Seat};
use rsz_vehicle::world::{Report, Settings as WorldSettings, Stock, Surroundings, VehicleWorld};
use rsz_vehicle_def::VehicleDef;
use rsz_vehicle_def::fiz::{Couplings, FizDef};

use crate::crews::Drivers;
use crate::driver::Driver;
use crate::orders::Orders;
use crate::scene::{Around, Clock, DepartureCall, EventSigns, Scene, Settings, Timetables, WrittenSignals};
use crate::told::Told;

/// The timetables of a test.
#[derive(Default)]
pub(crate) struct Tables {
    pub known: BTreeMap<String, Timetable>,
    pub call: Option<DepartureCall>,
}

impl Timetables for Tables {
    fn timetable(&self, name: &str) -> Result<Timetable, Box<Unread>> {
        self.known.get(name).cloned().ok_or_else(|| {
            let read = Timetable {
                train: name.to_owned(),
                ..Timetable::default()
            };
            Box::new(Unread {
                fault: Fault::Missing,
                read,
            })
        })
    }

    fn departure_call(&self, _: &str) -> Option<DepartureCall> {
        self.call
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

/// Signals written as statements: what the cell of each holds, and what the signal tells with it.
#[derive(Debug, Default)]
pub(crate) struct Written(pub BTreeMap<String, (SignalCell, Indication, Head)>);

impl WrittenSignals for Written {
    fn told_by(&self, cell: &str, held: &SignalCell) -> Option<(Indication, Head)> {
        let (own, told, head) = self.0.get(cell)?;
        (own == held).then(|| (*told, head.clone()))
    }
}

/// A scenery with its trains and drivers.
pub(crate) struct Yard {
    pub network: Network,
    pub wires: Wires,
    pub roads: Roads,
    pub traffic: Traffic,
    pub events: Events,
    pub vehicles: VehicleWorld,
    pub drivers: Drivers,
    pub tables: Tables,
    pub settings: Settings,
    pub written: Written,
    pub clock: Clock,
    pub grip: f64,
    pub brightness: f64,
}

/// A straight track along +z between two places, with these words after its shape.
pub(crate) fn track(name: &str, from: f64, to: f64, more: &str) -> String {
    let length = to - from;
    format!(
        "node -1 0 {name} track normal {length} 1.435 0.15 25 20 0 flat unvis
         0 0 {from} 0 0 0 0 0 0 0 0 0 {to} 0 0 {more} endtrack\n"
    )
}

/// A track on to 3000 m, and another one: the end of the line isn't in sight.
pub(crate) fn onward(name: &str, from: f64, more: &str) -> String {
    track(name, from, 3000.0, more) + &track("far", 3000.0, 3100.0, "")
}

/// The same as a road, 6 m wide.
pub(crate) fn road(name: &str, from: f64, to: f64, more: &str) -> String {
    let length = to - from;
    format!(
        "node -1 0 {name} track road {length} 6 0.5 25 20 0 flat unvis
         0 0 {from} 0 0 0 0 0 0 0 0 0 {to} 0 0 {more} endtrack\n"
    )
}

/// A signal: a memory cell beside the line at a place, and the event which reads it.
pub(crate) fn signal(name: &str, at: f64, says: &str) -> String {
    format!(
        "node -1 0 {name} memcell 2 0 {at} {says} none endmemcell
         event {name}_read getvalues 0 {name} endevent\n"
    )
}

/// A sign with a command of its own.
pub(crate) fn sign(name: &str, at: f64, says: &str) -> String {
    format!("event {name} putvalues 0 none 2 0 {at} {says} endevent\n")
}

/// A stop of a timetable.
pub(crate) fn stop(name: &str, arrival: Option<(i32, f32)>, departure: (i32, f32), ware: &str) -> Stop {
    let time = |(hour, minute)| Time { hour, minute };
    Stop {
        station: StationName {
            ascii: station_ascii(name),
            written: name.to_owned(),
        },
        arrival: arrival.map(time),
        departure: Some(time(departure)),
        speed: Some(80.0),
        ware: ware.to_owned(),
        ..Stop::default()
    }
}

pub(crate) fn stock_with(change: impl FnOnce(&mut FizDef)) -> Arc<Stock> {
    let mut fiz = wagon();
    fiz.brakes.pipe_section = 0.507;
    change(&mut fiz);
    let definition = VehicleDef {
        folder: "test/".into(),
        type_name: "wagon".into(),
        fiz,
        mmd: Default::default(),
    };
    Stock::new(definition, None).expect("it can be built")
}

impl Yard {
    pub fn new(text: &str) -> Self {
        let mut files = MemoryFiles::default();
        files.insert("scenery/yard.scn", text);
        let diagnostics = Diagnostics::default();
        let scenery =
            Scenery::read(&files, "yard.scn", &Default::default(), &diagnostics).expect("it is there");
        let program = Arc::new(Linker::link(&scenery.entries, &Options::default(), &|_, _| true));
        let plan = RoadPlan::read(&scenery.entries, &diagnostics);
        let (network, roads) = Network::with_roads(
            &scenery.entries,
            &plan,
            &Known(&program),
            Default::default(),
            &diagnostics,
        );
        assert_eq!(diagnostics.take(), [], "faults of the scenery");
        Self {
            vehicles: VehicleWorld::new(
                &network,
                rsz_physics::Settings::default(),
                // nobody looks on here, and a train far from everybody goes in steps of several frames
                WorldSettings {
                    kinematic_radius: 0.0,
                    ..WorldSettings::default()
                },
                1,
            ),
            wires: Wires::new(&scenery.entries, &diagnostics),
            network,
            traffic: Traffic::new(&roads, 1).0,
            roads,
            events: Events::new(program, 1),
            drivers: Drivers::new(1),
            tables: Tables::default(),
            settings: Settings::default(),
            written: Written::default(),
            clock: Clock {
                hour: 10,
                minute: 0,
                second: 0.0,
            },
            grip: 1.0,
            brightness: 1.0,
        }
    }

    /// Puts a vehicle on a track, its end ahead at an offset.
    pub fn put(
        &mut self,
        name: &str,
        track: &str,
        offset: f64,
        change: impl FnOnce(&mut FizDef),
    ) -> VehicleId {
        let track = self.network.find(track).expect("the scenery has it");
        let placing = Placing::new(name, stock_with(change), track, offset);
        self.vehicles
            .place(&mut self.network, &placing)
            .expect("there is a place")
    }

    /// Puts a train of so many vehicles of 14 m on a track, the head at an offset, with a driver in the first one. He drives
    /// towards the end of the track.
    pub fn train(&mut self, name: &str, track: &str, offset: f64, count: usize, person: bool) -> VehicleId {
        let mut train = Vec::new();
        for number in 0..count {
            let id = self.put(
                &format!("{name}{number}"),
                track,
                offset - 14.0 * number as f64,
                |_| {},
            );
            train.push(id);
        }
        self.couple(&train);
        self.man(train[0], person);
        train[0]
    }

    /// Couples vehicles which stand one behind another.
    pub fn couple(&mut self, train: &[VehicleId]) {
        self.vehicles.fleet_mut().join_line(train, Couplings::COUPLER);
    }

    /// Somebody sits down in the front cab of a vehicle and is ready to go.
    pub fn man(&mut self, vehicle: VehicleId, person: bool) {
        self.ready_cab(vehicle);
        self.act(|around, drivers| assert!(drivers.seat(around, vehicle, Seat::HeadCab, person)));
        self.with(vehicle, |driver, scene| {
            driver.assignment.direction = 1;
            driver.assignment.wanted_direction = 1;
            driver.check_vehicles(scene, Orders::WAIT);
            driver.flags.active = true;
            driver.power.engine_active = true;
            driver.timers.action = 1.0;
        });
        self.told();
    }

    /// The cab at the front switched on and the reverser forward, whatever the vehicle needs for it.
    pub fn ready_cab(&mut self, vehicle: VehicleId) {
        let state = &mut self
            .vehicles
            .fleet_mut()
            .vehicle_mut(vehicle)
            .expect("there")
            .state;
        (state.cab.active, state.cab.occupied, state.cab.master) = (1, 1, true);
        (state.controllers.direction, state.controllers.direction_absolute) = (1, 1);
        state.air.brakes.levers.handle = 0;
    }

    pub fn act<R>(&mut self, work: impl FnOnce(&mut Around<'_>, &mut Drivers) -> R) -> R {
        let mut signs = EventSigns::new(&mut self.events)
            .with_roads(&self.roads, &self.traffic)
            .with_wires(&self.wires)
            .with_written(&self.written);
        let mut around = Around {
            vehicles: &mut self.vehicles,
            network: &self.network,
            signs: &mut signs,
            timetables: &self.tables,
            settings: self.settings,
            clock: self.clock,
            brightness: self.brightness,
            grip: self.grip,
        };
        work(&mut around, &mut self.drivers)
    }

    /// Lets a driver do something.
    pub fn with<R>(
        &mut self,
        vehicle: VehicleId,
        work: impl FnOnce(&mut Driver, &mut Scene<'_, '_>) -> R,
    ) -> R {
        self.act(|around, drivers| drivers.with(around, vehicle, work))
            .expect("he is there")
    }

    pub fn driver(&self, vehicle: VehicleId) -> &Driver {
        self.drivers.get(vehicle).expect("he is there")
    }

    /// Gives a driver a command.
    pub fn say(&mut self, vehicle: VehicleId, text: &str, values: [f64; 2]) {
        let command = rsz_events::Contents::new(text, values);
        assert!(self.act(|around, drivers| drivers.command(around, vehicle, &command, None)));
    }

    /// He looks along the way, and reads the table with these speeds to begin with.
    pub fn look(&mut self, vehicle: VehicleId) {
        self.with(vehicle, |driver, scene| {
            driver.look_at_way(scene);
            driver.reckon_braking_distance(scene);
            driver.reckon_margins(scene);
            driver.scan_route(scene, 1500.0);
            driver.scan_obstacles(scene, 1500.0);
        });
    }

    /// And makes up his mind.
    pub fn think(&mut self, vehicle: VehicleId) {
        self.look(vehicle);
        self.with(vehicle, |driver, scene| driver.pick_optimal_speed(scene, 1500.0));
    }

    /// Everything a driver said since.
    pub fn told(&mut self) -> Vec<Told> {
        let told = self.drivers.take_told().into_iter().map(|telling| telling.what);
        told.filter(|told| !matches!(told, Told::OrdersChanged { .. }))
            .collect()
    }

    /// The whole train goes so far at 36 km/h, the drivers looking round every 5 m, and stands then.
    pub fn go(&mut self, vehicle: VehicleId, metres: f64) -> Report {
        self.go_with(vehicle, metres, |yard| yard.look(vehicle))
    }

    /// The same with something else every 5 m.
    pub fn go_with(&mut self, vehicle: VehicleId, metres: f64, every: impl FnMut(&mut Self)) -> Report {
        self.go_at(vehicle, metres, 10.0, every)
    }

    /// At walking pace, nobody looking round.
    pub fn creep(&mut self, vehicle: VehicleId, metres: f64) {
        self.go_at(vehicle, metres, 1.0, |_| {});
    }

    fn go_at(
        &mut self,
        vehicle: VehicleId,
        metres: f64,
        velocity: f64,
        mut every: impl FnMut(&mut Self),
    ) -> Report {
        let train = self
            .vehicles
            .train(vehicle, rsz_core::End::Front, Couplings::COUPLER);
        let start = self.vehicles.vehicle(vehicle).expect("there").state.travelled;
        let mut report = Report::default();
        let mut next = 5.0;
        for _ in 0..100_000 {
            self.set_speed(&train, velocity * metres.signum());
            report.effects.extend(self.step().effects);
            let gone = (self.vehicles.vehicle(vehicle).expect("there").state.travelled - start).abs();
            if gone >= next {
                next += 5.0;
                every(self);
            }
            if gone >= metres.abs() {
                break;
            }
        }
        self.set_speed(&train, 0.0);
        report
    }

    fn set_speed(&mut self, train: &[(VehicleId, bool)], velocity: f64) {
        for (id, same_way) in train {
            let body = &mut self
                .vehicles
                .fleet_mut()
                .vehicle_mut(*id)
                .expect("there")
                .state
                .body;
            body.velocity = if *same_way { velocity } else { -velocity };
            body.speed = 3.6 * velocity.abs();
        }
    }

    /// A step of the vehicles and of the events.
    pub fn step(&mut self) -> Report {
        let frame = FrameTime::of_steps(2);
        let mut around = Surroundings::of(&mut self.network, &mut self.wires);
        self.vehicles.step(&mut around, frame)
    }

    /// A memory cell says something else now.
    pub fn write(&mut self, cell: &str, text: &str, values: [f64; 2]) {
        let cell = self.events.program().cell(cell).expect("the scenery has it");
        assert!(self.events.write_cell(cell, Some(&text.into()), values.map(Some)));
    }

    pub fn command(&mut self, vehicle: VehicleId, command: VehicleCommand) -> bool {
        self.vehicles.command(vehicle, command).expect("it can be done")
    }
}
