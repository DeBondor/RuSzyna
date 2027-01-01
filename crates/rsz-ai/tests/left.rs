// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_crew.cpp
//! Vehicles of an installation whose computer driver is taken off on the way: they stop and stay braked. Run with
//! `cargo test --release -p rsz-ai --test left -- --ignored`.

use std::path::PathBuf;
use std::sync::Arc;

use rsz_ai::{Around, Clock, Drivers, EventSigns, Settings, Timetables};
use rsz_core::{Rng, VehicleId};
use rsz_events::{Events, Linker};
use rsz_physics::{FrameTime, VehicleState};
use rsz_scenery::Scenery;
use rsz_scenery::timetable::{Timetable, Unread};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_track::{Network, NoNames, Wires};
use rsz_vehicle::world::placing::{Placing, Seat};
use rsz_vehicle::world::{Stock, Surroundings, VehicleWorld};
use rsz_vehicle_def::fiz::Couplings;
use rsz_vehicle_def::{VehicleSource, read_vehicle};
use rsz_vfs::{Layer, LayerSource, Vfs};

struct NoTimetables;

impl Timetables for NoTimetables {
    fn timetable(&self, name: &str) -> Result<Timetable, Box<Unread>> {
        Timetable::load(&MemoryFiles::default(), name, &Diagnostics::default())
    }
}

struct Line {
    network: Network,
    wires: Wires,
    vehicles: VehicleWorld,
    drivers: Drivers,
    events: Events,
    train: Vec<VehicleId>,
}

/// A train on a line of 5 km which climbs by so much, `on` a railway or a road, at a speed \[km/h\], its driver in the first
/// vehicle. None without an installation.
fn line(on: &str, slope: f64, vehicles: &[(&str, &str)], speed: f64) -> Option<Line> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
    let shape = if on == "road" {
        "6 0.6 25 20 0 flat unvis"
    } else {
        "1.435 0.15 25 20 0 flat unvis"
    };
    let mut text = MemoryFiles::default();
    text.insert(
        "scenery/line.scn",
        &*format!(
            "node -1 0 line track {on} 5000 {shape} 0 0 0 0 0 0 0 0 0 0 0 {} 5000 0 0 endtrack\n",
            5000.0 * slope
        ),
    );
    let told = Diagnostics::default();
    let scenery = Scenery::read(&text, "line.scn", &Default::default(), &told).expect("it is there");
    let mut network = Network::new(&scenery.entries, &NoNames, Default::default(), &told);
    // nobody looks on here, and a train far from everybody goes in steps of several frames
    let settings = rsz_vehicle::world::Settings {
        kinematic_radius: 0.0,
        ..Default::default()
    };
    let mut world = VehicleWorld::new(&network, Default::default(), settings, 1);
    let track = network.find("line").expect("the scenery has it");
    let mut offset = 500.0;
    let mut train = Vec::new();
    for (number, (folder, type_name)) in vehicles.iter().enumerate() {
        let source = VehicleSource {
            folder,
            type_name,
            name: "test",
            skin: "none",
        };
        let read = read_vehicle(&files, source, Some(&mut Rng::named(1, type_name)), &told);
        let stock = Stock::new(read.expect("the installation has it"), None).expect("it can be built");
        let length = stock.definition.length();
        let mut placing = Placing::new(format!("v{number}"), stock, track, offset);
        placing.velocity = speed;
        placing.seat = if number == 0 { Seat::HeadCab } else { Seat::Nobody };
        train.push(world.place(&mut network, &placing).expect("there is a place"));
        offset -= length;
    }
    let couplings = Couplings::COUPLER.with(Couplings::BRAKE_HOSE);
    world.fleet_mut().join_line(&train, couplings);
    let program = Linker::link(&scenery.entries, &Default::default(), &|_, _| true);
    let mut line = Line {
        network,
        wires: Wires::new(&scenery.entries, &told),
        vehicles: world,
        drivers: Drivers::new(1),
        events: Events::new(Arc::new(program), 1),
        train,
    };
    let first = line.train[0];
    line.act(|around, drivers| assert!(drivers.seat(around, first, Seat::HeadCab, false)));
    Some(line)
}

impl Line {
    fn act<R>(&mut self, work: impl FnOnce(&mut Around<'_>, &mut Drivers) -> R) -> R {
        let mut signs = EventSigns::new(&mut self.events);
        let mut around = Around {
            vehicles: &mut self.vehicles,
            network: &self.network,
            signs: &mut signs,
            timetables: &NoTimetables,
            settings: Settings::default(),
            clock: Clock::default(),
            brightness: 1.0,
            grip: 1.0,
        };
        work(&mut around, &mut self.drivers)
    }

    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / 0.02) as usize {
            let mut around = Surroundings::of(&mut self.network, &mut self.wires);
            self.vehicles.step(&mut around, FrameTime::of_steps(2));
        }
    }

    fn state(&self, number: usize) -> &VehicleState {
        &self
            .vehicles
            .fleet()
            .vehicle(self.train[number])
            .expect("there")
            .state
    }

    /// The driver leaves. Returns how long it took to stop, looked at every second, at most so many seconds.
    fn left(&mut self, most: u32) -> Option<u32> {
        let first = self.train[0];
        self.act(|around, drivers| drivers.remove_driver(around, first));
        (0..most).find(|_| {
            let stands = self.state(0).body.velocity.abs() < 0.01;
            if !stands {
                self.run(1.0);
            }
            stands
        })
    }
}

const EU07: (&str, &str) = ("dynamic/pkp/4e_v1/", "4e");
const WAGON: (&str, &str) = ("dynamic/pkp/11xa_v2/", "93a");

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_left_on_the_way_stops_and_stays_on_a_slope() {
    let Some(mut line) = line("normal", 0.02, &[EU07], 40.0) else {
        return;
    };
    line.run(1.0);
    assert!(line.state(0).body.velocity.abs() > 5.0);
    let stopped = line.left(120);
    let air = &line.state(0).air;
    println!(
        "the locomotive stood after {stopped:?} s, {:.2} bar",
        air.brakes.cylinder_pressure
    );
    assert!(stopped.is_some());
    assert!(air.brake_pipe.pressure < 1.0, "{}", air.brake_pipe.pressure);
    assert!(air.brakes.cylinder_pressure > 2.0);
    line.run(120.0);
    assert!(line.state(0).body.velocity.abs() < 0.01);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_left_on_the_way_is_braked_through_the_whole_of_it() {
    let Some(mut line) = line("normal", 0.0, &[EU07, WAGON, WAGON], 40.0) else {
        return;
    };
    line.run(1.0);
    let stopped = line.left(180);
    let last = line.state(2);
    println!("the train stood after {stopped:?} s");
    assert!(stopped.is_some() && last.body.velocity.abs() < 0.01);
    assert!(last.air.brake_pipe.pressure < 1.0);
    assert!(last.air.brakes.cylinder_pressure > 1.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_bus_left_on_the_way_gets_the_brake_it_has() {
    let Some(mut line) = line("road", 0.0, &[("dynamic/road/man/", "nl293")], 40.0) else {
        return;
    };
    line.run(1.0);
    let stopped = line.left(60);
    println!("the bus stood after {stopped:?} s");
    assert_eq!(line.state(0).air.brakes.levers.independent, 1.0);
    assert!(stopped.is_some());
}
