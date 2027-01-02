// SPDX-License-Identifier: MPL-2.0
//! A steam locomotive with the figures of its engine in its file (`SteamLocomotive:`), its tender and its train, made up here to the
//! last file: driven by the computer over a line, saved, shown on another machine and written down.

mod common;
#[cfg(feature = "net")]
#[path = "common/play.rs"]
mod play;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{run, speed, vehicle};
use rsz_ai::Orders;
use rsz_core::glam::DVec3;
use rsz_core::{PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_physics::diesel::steam::SteamState;
use rsz_record::blackbox::{Engine, Item, Record, RecordReader};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Action, Rules, Saved, Simulation, walker_of};
use rsz_text::Severity;
use rsz_vfs::{Layer, LayerSource, Vfs};

const LOCOMOTIVE: &str = include_str!("fixtures/steam/parowoz.fiz");
const CAB: &str = include_str!("fixtures/steam/parowoz.mmd");
const WALK: &str = include_str!("fixtures/steam/parowoz.walk.toml");
const TENDER: &str = include_str!("fixtures/steam/tender.fiz");
const COACH: &str = include_str!("fixtures/steam/wagon.fiz");
/// The coaches of the train.
const COACHES: usize = 10;
/// A piece of the track \[m\].
const PIECE: f64 = 1000.0;
/// Where the locomotive begins \[m\].
const BEGIN: f64 = 400.0;

/// A straight and level track of so many pieces with the train on it.
fn scenery(pieces: usize) -> String {
    let mut text = String::from("time 10:00 6:00 19:30 endtime\n");
    for piece in 0..pieces {
        let (from, to) = (PIECE * piece as f64, PIECE * (piece + 1) as f64);
        let _ = writeln!(
            text,
            "node -1 0 tor{piece} track normal {PIECE} 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0 endtrack"
        );
    }
    // coupler, hose of the brake, heating: a train of steam times has no main hose
    // a train with a speed, however low, is ready to go: with 0 it would have to pump the air for its brakes first
    text.push_str("FirstInit\ntrainset none tor0 400 0.1\n");
    text.push_str("node -1 0 PAROWOZ dynamic zmyslone none parowoz 0 headdriver 67 0 enddynamic\n");
    text.push_str("node -1 0 TENDER dynamic zmyslone none tender 0 nobody 67 0 enddynamic\n");
    for coach in 1..=COACHES {
        let couplings = if coach < COACHES { 67 } else { 0 };
        let _ = writeln!(
            text,
            "node -1 0 WAGON{coach} dynamic zmyslone none wagon 0 nobody {couplings} 0 enddynamic"
        );
    }
    text.push_str("endtrainset\n");
    text
}

/// A model of the locomotive for whoever is to stand in it: a slab with the floor of the cab on it, all along.
fn slab() -> String {
    let (x, long, bottom, floor) = (1.5, 7.4, 1.0, 1.6);
    let corner = |bits: usize| {
        let side = |bit: usize, low: f64, high: f64| if bits & bit == 0 { low } else { high };
        // the models have the height last
        [side(1, -x, x), side(2, -long, long), side(4, bottom, floor)]
    };
    let faces = [
        [0, 1, 3, 2],
        [4, 6, 7, 5],
        [0, 4, 5, 1],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 5, 7, 3],
    ];
    let mut text = String::from(
        "parent: none\ntype: mesh\nname: ostoja\nanim: false\nambient: 255 255 255\ndiffuse: 255 255 255\n\
         specular: 20 20 20\nselfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: -1\nmaxdistance: -1\n\
         mindistance: 0\ntransform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\nnumverts: 36\n",
    );
    for [a, b, c, d] in faces {
        for triangle in [[a, b, c], [a, c, d]] {
            text.push_str("0\n");
            for [x, y, z] in triangle.map(corner) {
                let _ = writeln!(text, "{x} {y} {z} 0 0");
            }
        }
    }
    text
}

/// An installation with nothing but these files.
fn files(name: &str, pieces: usize) -> Vfs {
    let root: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("steam-{name}"));
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    let vehicles = root.join("dynamic/zmyslone");
    for folder in [root.join("scenery"), vehicles.clone()] {
        std::fs::create_dir_all(folder).expect("a folder for tests");
    }
    let write = |path: PathBuf, text: &str| std::fs::write(path, text).expect("it can be written");
    write(root.join("scenery/parowoz.scn"), &scenery(pieces));
    for (file, text) in [
        ("parowoz.fiz", LOCOMOTIVE),
        ("parowoz.mmd", CAB),
        ("parowoz.walk.toml", WALK),
        ("parowoz.t3d", &slab()),
        ("tender.fiz", TENDER),
        ("tender.mmd", "models: tender.t3d\nendmodels\n"),
        ("wagon.fiz", COACH),
        ("wagon.mmd", "models: wagon.t3d\nendmodels\n"),
    ] {
        write(vehicles.join(file), text);
    }
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    Vfs::new(vec![Arc::new(layer)]).expect("one layer")
}

fn wish() -> Wish {
    Wish {
        scenery: "parowoz.scn".into(),
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    }
}

fn load(name: &str, pieces: usize) -> Arc<Content> {
    let content = Content::load(files(name, pieces), &wish(), &Watch::new()).expect("it can be read");
    let faults = content.report.faults.iter();
    let errors: Vec<String> = faults
        .filter(|fault| fault.severity == Severity::Error)
        .map(ToString::to_string)
        .collect();
    assert_eq!(errors, [] as [String; 0]);
    content
}

fn steam(simulation: &Simulation, id: VehicleId) -> &SteamState {
    let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
    body.state.diesel.steam.as_deref().expect("it has steam")
}

/// A player in the cab of the locomotive, at its desk; the trains nobody is near go without their forces.
fn aboard(simulation: &mut Simulation) -> (PlayerId, VehicleId) {
    let engine = vehicle(simulation, "PAROWOZ");
    let me = simulation.enter_alone("Player", DVec3::new(-3.0, 0.0, BEGIN), 0.0);
    assert!(simulation.seat_person(walker_of(me), engine, 1));
    simulation.step();
    (me, engine)
}

fn order(simulation: &mut Simulation, me: PlayerId, engine: VehicleId, speed: f64) {
    // a driver still at his preparations would go on as if he shunted after them, at 40 km/h
    let prepares = |simulation: &Simulation| {
        let driver = simulation.driver(engine).expect("there is one");
        driver.assignment.list.current() == Orders::PREPARE_ENGINE
    };
    for _ in 0..60 {
        if !prepares(simulation) {
            break;
        }
        run(simulation, 0.5);
    }
    let go = Action::Order {
        vehicle: engine,
        text: "SetVelocity".into(),
        values: [speed, speed],
    };
    simulation.act(me, &go).expect("one may");
}

/// What was seen of a drive.
#[derive(Debug, Default)]
struct Trip {
    /// How long it took \[s\], and how far it went \[m\].
    seconds: f64,
    way: f64,
    /// The highest speed \[km/h\].
    fastest: f64,
    /// The water and the coal out of the tender \[kg\].
    water: f64,
    coal: f64,
    /// The steam the engine and the rest used \[kg\].
    steam: f64,
    /// The pressure of the boiler \[bar\] and the water in its glass at their lowest and highest.
    pressure: [f64; 2],
    glass: [f64; 2],
    /// How long the safety valves blew \[s\].
    blew: f64,
}

/// Lets the computer drive so far \[m\] at a speed \[km/h\], and stop.
fn drive(simulation: &mut Simulation, me: PlayerId, engine: VehicleId, way: f64, limit: f64) -> Trip {
    const LOOK: f64 = 0.5;
    let place = |simulation: &Simulation| {
        let vehicle = simulation.vehicles().vehicle(engine).expect("it is there");
        vehicle.state.travelled.abs()
    };
    let tender = vehicle(simulation, "TENDER");
    let stores = |simulation: &Simulation| steam(simulation, tender).tender.expect("it is a tender");
    let (from, full, began) = (place(simulation), stores(simulation), simulation.time());
    let mut trip = Trip {
        pressure: [f64::INFINITY, 0.0],
        glass: [f64::INFINITY, 0.0],
        ..Trip::default()
    };
    order(simulation, me, engine, limit);
    let mut stops = false;
    while simulation.time() - began < 3.0 * way / (limit / 3.6) {
        run(simulation, LOOK);
        let readings = steam(simulation, engine).readings;
        let now = speed(simulation, engine);
        trip.fastest = trip.fastest.max(now);
        trip.steam += readings.steam_used * LOOK;
        trip.blew += if readings.safety_valves > 0.0 { LOOK } else { 0.0 };
        for (range, value) in [
            (&mut trip.pressure, readings.boiler_pressure),
            (&mut trip.glass, readings.water_glass),
        ] {
            *range = [range[0].min(value), range[1].max(value)];
        }
        if !stops && place(simulation) - from > way {
            stops = true;
            order(simulation, me, engine, 0.0);
        }
        if stops && now.abs() < 0.01 {
            break;
        }
    }
    let left = stores(simulation);
    trip.seconds = simulation.time() - began;
    trip.way = place(simulation) - from;
    (trip.water, trip.coal) = (full.water - left.water, full.coal - left.coal);
    println!("{trip:.2?}");
    trip
}

/// A drive as the document has its numbers: 1.3 to 4.9 kg/s of steam at work, 5 to 8 kg of it of each kg of coal.
fn assert_as_in_the_document(trip: &Trip) {
    assert!(
        trip.pressure[0] > 11.0 && trip.pressure[1] < 15.3,
        "{:?}",
        trip.pressure
    );
    assert!(trip.glass[0] > 0.1 && trip.glass[1] < 0.95, "{:?}", trip.glass);
    let by_coal = trip.steam / trip.coal;
    assert!(
        (4.5..8.5).contains(&by_coal),
        "{by_coal} kg of steam of a kg of coal"
    );
    assert!(trip.blew < 0.1 * trip.seconds, "{} s", trip.blew);
}

#[test]
#[ignore = "takes minutes without --release"]
fn twenty_kilometres_with_ten_coaches() {
    let content = load("far", 23);
    let mut simulation = Simulation::new(&content, Rules::default());
    let (me, engine) = aboard(&mut simulation);
    let trip = drive(&mut simulation, me, engine, 20_000.0, 80.0);
    assert!((20_000.0..21_500.0).contains(&trip.way), "{} m", trip.way);
    assert!((75.0..85.0).contains(&trip.fastest), "{} km/h", trip.fastest);
    assert_as_in_the_document(&trip);
}

#[test]
fn the_computer_drives_off_and_stops_again() {
    let content = load("near", 4);
    let mut simulation = Simulation::new(&content, Rules::default());
    let (me, engine) = aboard(&mut simulation);
    let trip = drive(&mut simulation, me, engine, 1500.0, 50.0);
    assert!((1500.0..2200.0).contains(&trip.way), "{} m", trip.way);
    assert!((45.0..55.0).contains(&trip.fastest), "{} km/h", trip.fastest);
    assert!(trip.coal > 10.0 && trip.steam > 100.0);
}

/// Works a lever of the cab the player has taken.
fn work(simulation: &mut Simulation, me: PlayerId, command: Command, value: f64) {
    let action = Action::Cab {
        command,
        phase: Phase::Press,
        value: [value, 0.0],
    };
    assert_eq!(simulation.act(me, &action), Ok(()), "{command:?}");
    simulation.step();
}

/// Drives off by hand: the brakes off, the screw all the way out, the cocks open and some steam. The fireman does the rest.
fn drive_off(simulation: &mut Simulation, me: PlayerId) {
    for (command, value) in [
        (Command::ReverserIncrease, 0.0),
        (Command::TrainBrakeRelease, 0.0),
        (Command::IndependentBrakeSet, 0.0),
        (Command::SecondControllerSet, 20.0),
        (Command::SteamCocksEnable, 0.0),
        (Command::MasterControllerSet, 6.0),
    ] {
        work(simulation, me, command, value);
    }
}

fn take_cab(simulation: &mut Simulation, me: PlayerId, engine: VehicleId) {
    let take = Action::TakeCab {
        vehicle: engine,
        cab: 1,
    };
    assert_eq!(simulation.act(me, &take), Ok(()));
    simulation.step();
}

#[test]
fn a_boiler_let_down_is_fired_up_again() {
    // the fireman holds it between 13.6 and 14.0 bar: from there on the valves would never shut
    const HELD: f64 = 13.6;
    let content = load("fired", 2);
    let mut simulation = Simulation::new(&content, Rules::default());
    let (me, engine) = aboard(&mut simulation);
    let pressure = |simulation: &Simulation| steam(simulation, engine).readings.boiler_pressure;
    take_cab(&mut simulation, me, engine);
    // the fireman goes, no coal, no air, cold water into the boiler
    work(&mut simulation, me, Command::SteamFiremanDisable, 0.0);
    for (command, value) in [
        (Command::SteamFiringSet, 0.0),
        (Command::SteamDampersSet, 0.0),
        (Command::SteamBlowerSet, 0.0),
        (Command::SteamLiveInjectorSet, 1.0),
        (Command::SteamBlowdownSet, 0.5),
    ] {
        work(&mut simulation, me, command, value);
    }
    let before = pressure(&simulation);
    run(&mut simulation, 60.0);
    let low = pressure(&simulation);
    assert!(low < before - 1.0, "{before} and {low} bar");
    // he comes back and has it all as it was after a while
    work(&mut simulation, me, Command::SteamFiremanEnable, 0.0);
    for _ in 0..60 {
        run(&mut simulation, 10.0);
        if pressure(&simulation) > HELD {
            break;
        }
    }
    let readings = steam(&simulation, engine).readings;
    assert!(readings.boiler_pressure > HELD, "{readings:?}, from {low}");
    assert!((0.2..0.9).contains(&readings.water_glass), "{readings:?}");
    assert!(readings.tender_coal < 9990.0, "{readings:?}");
}

/// The exhaust of the cylinders goes out against the air there is: in a deep low there is a bit more of the steam to use.
#[test]
fn the_engine_works_against_the_air_of_the_report() {
    let content = load("pressure", 2);
    let state = |report: &str| {
        let mut simulation = Simulation::new(&content, Rules::default());
        let (me, engine) = aboard(&mut simulation);
        let command = rsz_weather::Command::Text {
            text: report.to_owned(),
            seconds: 0.0,
        };
        simulation
            .act(me, &Action::Weather(Box::new(command)))
            .expect("one may");
        take_cab(&mut simulation, me, engine);
        drive_off(&mut simulation, me);
        run(&mut simulation, 20.0);
        steam(&simulation, engine).clone()
    };
    let standard = state("00000KT 9999 15/10");
    assert_eq!(standard, state("00000KT 9999 15/10"));
    assert_ne!(standard, state("00000KT 9999 15/10 Q0950"));
}

#[test]
fn a_drive_saved_goes_on_to_the_bit() {
    let content = load("saved", 4);
    let mut simulation = Simulation::new(&content, Rules::default());
    let (me, engine) = aboard(&mut simulation);
    order(&mut simulation, me, engine, 60.0);
    for _ in 0..3 {
        run(&mut simulation, 15.0);
        let bytes = simulation
            .save()
            .expect("it can be saved")
            .to_bytes()
            .expect("and written");
        let saved = Saved::from_bytes(&bytes).expect("and read");
        let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
        run(&mut simulation, 5.0);
        run(&mut again, 5.0);
        let states = [&simulation, &again].map(|one| one.save().expect("it can be saved"));
        let apart = states[0].differences(&states[1]);
        assert!(apart.is_empty(), "{apart:?}");
    }
    assert!(speed(&simulation, engine) > 5.0);
}

#[test]
fn a_drive_is_written_down_with_its_steam() {
    let content = load("written", 4);
    let mut simulation = Simulation::new(&content, Rules::default());
    let (me, engine) = aboard(&mut simulation);
    take_cab(&mut simulation, me, engine);
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a folder");
    let begin = rsz_sim::record::Begin {
        player: me,
        folder: Some(folder.path().to_owned()),
        local: rsz_record::blackbox::LocalTime {
            year: 2026,
            month: 12,
            day: 31,
            hour: 9,
            minute: 0,
            second: 0,
        },
        version: "test".into(),
        odometers: None,
    };
    simulation.begin_recording(&begin).expect("the file can be made");
    // the box writes down the cab its player sits in, so they drive it themselves
    drive_off(&mut simulation, me);
    run(&mut simulation, 40.0);
    let ended = simulation.records_mut().end().expect("it was recorded");
    let path = ended.path.expect("there is a file");
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("it can be opened"));
    let mut reader = RecordReader::new(file)
        .expect("it can be read")
        .expect("it is one");
    let mut looks = Vec::new();
    while let Some(item) = reader.next_item().expect("whole records") {
        if let Item::Record(Record::Cab(look)) = item {
            looks.push(look);
        }
    }
    let last = looks.last().expect("the cab was looked at");
    assert_eq!(last.engine, Engine::Steam);
    // the regulator, the cut-off, the turns of the wheels, the power, and the valve the pump gets its steam through
    let controllers = |at: usize| {
        looks
            .iter()
            .map(move |look| [look.main_controller, look.secondary_controller][at])
    };
    assert!(controllers(0).any(|notch| notch > 0) && controllers(1).any(|notch| notch > 10));
    assert!(
        looks
            .iter()
            .any(|look| look.engine_rpm > 5.0 && look.engine_power > 20.0)
    );
    assert!(last.speed_kmh > 5.0 && last.reverser == 1);
    assert!(speed(&simulation, engine) > 5.0);
}

/// The levers and the readings go with the train from machine to machine.
#[cfg(feature = "net")]
#[test]
fn in_a_session_it_is_driven_and_seen_on_two_machines() {
    use play::{Play, is_playing};
    use rsz_net::virtual_net::LineQuality;

    let mut play = Play::with(load("session", 4), &wish(), &[]);
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let engine = vehicle(&play.simulation, "PAROWOZ");
    let apart = |play: &Play| {
        let [here, there] = [&play.simulation, play.of(index)].map(|one| steam(one, engine).clone());
        let (one, other) = (here.readings, there.readings);
        assert!(
            (one.boiler_pressure - other.boiler_pressure).abs() < 0.2,
            "{one:?} {other:?}"
        );
        assert!(
            (one.water_glass - other.water_glass).abs() < 0.05,
            "{one:?} {other:?}"
        );
        assert!(
            (one.tender_water - other.tender_water).abs() < 200.0,
            "{one:?} {other:?}"
        );
        assert_eq!(here.fireman, there.fireman);
    };
    apart(&play);
    // the guest drives: the locomotive goes over to their machine with its fire and its water
    play.take(index, engine, 1);
    apart(&play);
    let work = |play: &mut Play, command: Command, value: f64| {
        let action = Action::Cab {
            command,
            phase: Phase::Press,
            value: [value, 0.0],
        };
        assert_eq!(play.act(index, &action), Ok(()), "{command:?}");
        play.run(0.5);
    };
    work(&mut play, Command::SteamFiremanDisable, 0.0);
    work(&mut play, Command::SteamBlowerSet, 0.5);
    work(&mut play, Command::SteamCocksEnable, 0.0);
    work(&mut play, Command::SteamFireDoorSet, 0.4);
    play.run(2.0);
    apart(&play);
    let state = |play: &Play| {
        let body = play
            .simulation
            .vehicles()
            .fleet()
            .vehicle(engine)
            .expect("it is there");
        body.state.diesel.steam_controls
    };
    let levers = state(&play);
    assert!((levers.blower - 0.5).abs() < 0.02 && (levers.firehole_door - 0.4).abs() < 0.02);
    assert!(levers.cylinder_cocks && !steam(&play.simulation, engine).fireman);
    assert!(steam(&play.simulation, engine).readings.blower > 0.0);
}
