// SPDX-License-Identifier: MPL-2.0
//! Runs the events of the sceneries of an installation. Run with
//! `cargo test -p rsz-events --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names other sceneries for `small_sceneries_run_an_hour`, with commas between them, and `RSZ_PART` (0 to 7)
//! is an eighth of all for `every_scenery_links`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use rsz_events::{
    Effect, Environment, Events, Linker, Moment, Note, Observer, Options, Passage, Problem, Program,
    Standing, State, World,
};
use rsz_scenery::{Item, Scenery};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, Vfs};

fn installation() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)
}

fn files() -> Option<Vfs> {
    let source = LayerSource::installation(&installation()?);
    let layer = Layer::scan(source).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

/// Trains without a shape which go from every track to the one written after it.
#[derive(Default)]
struct Traffic {
    trains: Vec<TrackId>,
    effects: BTreeMap<&'static str, u64>,
    standing: Standing,
    launched: u64,
    lost: u64,
    gave_up: u64,
}

impl World for Traffic {
    fn vehicles_on(&self, track: TrackId) -> Vec<VehicleId> {
        let trains = (0..).map(VehicleId).zip(&self.trains);
        trains.filter(|(_, on)| **on == track).map(|(id, _)| id).collect()
    }
    fn has_driver(&self, _: VehicleId) -> bool {
        true
    }
    fn driver_in_charge(&self, vehicle: VehicleId) -> Option<VehicleId> {
        Some(vehicle)
    }
    fn apply(&mut self, effect: Effect) {
        self.standing.record(&effect);
        let kind = match effect {
            Effect::DriverCommand { .. } => "driver",
            Effect::VehicleCommand { .. } => "vehicle",
            Effect::Crew { .. } => "crew",
            Effect::Timetable { .. } => "timetable",
            Effect::Switch { .. } => "switch",
            Effect::TrackVelocity { .. } => "velocity",
            Effect::TrackBuckle { .. } => "buckle",
            Effect::Disconnector { .. } => "disconnector",
            Effect::Sound { .. } => "sound",
            Effect::Skin { .. } => "skin",
            Effect::Lights { .. } => "lights",
            Effect::Animate { .. } => "animation",
            Effect::Voltage { .. } => "voltage",
            Effect::Visible { .. } => "visible",
            Effect::Friction(_) => "friction",
            Effect::Message(_) => "message",
        };
        *self.effects.entry(kind).or_default() += 1;
    }
    fn note(&mut self, note: Note<'_>) {
        match note {
            Note::Launched { .. } => self.launched += 1,
            Note::AlreadyQueued { .. } => self.lost += 1,
            Note::TooManyEvents => self.gave_up += 1,
            _ => {}
        }
    }
}

const STEPS_IN_SECOND: u32 = 50;

/// The steps of the simulation up to the last one.
fn run(events: &mut Events, world: &mut Traffic, places: &[DVec3], steps: std::ops::Range<u32>) {
    let tracks = places.len() as u32;
    for index in steps {
        let now = f64::from(index) / f64::from(STEPS_IN_SECOND);
        let minutes = 12 * 60 + (now / 60.0) as i32;
        let moment = Moment {
            now,
            dt: 1.0 / f64::from(STEPS_IN_SECOND),
            hour: minutes / 60,
            minute: minutes % 60,
            second: now % 60.0,
        };
        events.write_environment(&Environment {
            hour: moment.hour,
            minute: moment.minute,
            period: "day:".into(),
            ..Environment::default()
        });
        events.begin_step(world, moment);
        for train in 0..world.trains.len() {
            let id = VehicleId(train as u32);
            let on = world.trains[train];
            let both = |events: &mut Events, world: &mut Traffic, passage| {
                events.launch_of_track(world, on, passage, true, id, None);
                events.launch_of_track(world, on, passage, false, id, None);
            };
            // every train goes on after three seconds, and stands every tenth time
            let turn = index / (3 * STEPS_IN_SECOND) + train as u32;
            if index % (3 * STEPS_IN_SECOND) == train as u32 {
                if turn.is_multiple_of(10) {
                    continue;
                }
                both(events, world, Passage::ByEnd);
                let next = TrackId((on.0 + 1) % tracks);
                world.trains[train] = next;
                events.count_axles(world, next, 4, id);
                events.count_axles(world, on, -4, id);
            } else if turn.is_multiple_of(10) {
                both(events, world, Passage::Standing);
            }
        }
        let observer = Observer {
            position: world.trains.first().map_or(DVec3::ZERO, |on| places[on.index()]),
            ..Observer::default()
        };
        events.finish_step(world, &[observer]);
    }
}

/// The faults by their kinds, each with the names it is about.
fn faults(program: &Program) -> BTreeMap<String, BTreeSet<String>> {
    let mut kinds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for fault in program.faults() {
        let (kind, name) = match &fault.problem {
            Problem::Missing { wanted, name } => (format!("no such {wanted}"), name.to_string()),
            Problem::NotATrack(name) => ("not a track".to_owned(), name.to_string()),
            other => (other.to_string(), fault.subject.to_string()),
        };
        kinds.entry(kind).or_default().insert(name);
    }
    kinds
}

fn read(files: &Vfs, name: &str) -> Scenery {
    let options = rsz_scenery::Options {
        geometry: false,
        ..Default::default()
    };
    Scenery::read(files, name, &options, &Diagnostics::default()).expect("the scenery is there")
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_sceneries_run_an_hour() {
    let Some(files) = files() else { return };
    let small = "mini.scn,mini_road.scn,td.scn,zwierzyniec_sm42.scn".to_owned();
    for name in std::env::var("RSZ_SCENERY").unwrap_or(small).split(',') {
        let scenery = read(&files, name);
        let start = Instant::now();
        // the models aren't read here, so every submodel is taken to be there
        let program = Arc::new(Linker::link(&scenery.entries, &Options::default(), &|_, _| true));
        let linking = start.elapsed();
        println!(
            "{name}: linked in {linking:.2?}: {} events, {} cells, {} launchers",
            program.event_count(),
            program.cell_count(),
            program.launcher_count()
        );
        for (kind, names) in faults(&program) {
            let some: Vec<&String> = names.iter().take(8).collect();
            println!("    {kind}: {} names, {some:?}", names.len());
        }
        let places: Vec<DVec3> = (scenery.entries.iter())
            .filter_map(|entry| match &entry.item {
                Item::Track(track) => Some(track.paths.first().map_or(DVec3::ZERO, |path| path.whole.start)),
                _ => None,
            })
            .collect();
        const HOUR: u32 = 3600 * STEPS_IN_SECOND;
        let mut world = Traffic {
            trains: (0..10)
                .map(|index| TrackId(index * places.len() as u32 / 10))
                .collect(),
            ..Traffic::default()
        };
        let mut events = Events::new(Arc::clone(&program), 1);
        for effect in program.setup() {
            world.apply(effect.clone());
        }
        let start = Instant::now();
        run(&mut events, &mut world, &places, 1..HOUR / 2);
        let half = postcard::to_allocvec(events.state()).expect("a state can be written");
        let trains = world.trains.clone();
        run(&mut events, &mut world, &places, HOUR / 2..HOUR);
        let time = start.elapsed();
        println!(
            "    an hour in {time:.2?}, {:.2?} for a step: {} launched, {} calls lost, {:?}",
            time / HOUR,
            world.launched,
            world.lost,
            world.effects
        );
        println!(
            "    state: {} bytes, {} queued, {} cells changed; what stands: {} bytes, {} effects",
            half.len(),
            events.state().queued(),
            events.state().changed_cells(),
            postcard::to_allocvec(&world.standing).map_or(0, |bytes| bytes.len()),
            world.standing.effects().count()
        );
        assert_eq!(world.gave_up, 0);
        // who joins in the middle ends with the same
        let state: State = postcard::from_bytes(&half).expect("it was written just now");
        let mut late = Events::from_state(program, state).expect("it is the same scenery");
        let mut other = Traffic {
            trains,
            ..Traffic::default()
        };
        run(&mut late, &mut other, &places, HOUR / 2..HOUR);
        assert_eq!(late.state(), events.state());
        assert_eq!(other.trains, world.trains);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_scenery_links() {
    let Some(files) = files() else { return };
    let part = std::env::var("RSZ_PART")
        .ok()
        .and_then(|part| part.parse::<usize>().ok());
    let folder = installation().expect("it is there").join("scenery");
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("there is a folder of sceneries")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.to_ascii_lowercase().ends_with(".scn"))
        .collect();
    names.sort_unstable();
    let (mut count, mut events, mut linking, mut longest) = (0, 0, Duration::ZERO, Duration::ZERO);
    let mut kinds: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (index, name) in names.iter().enumerate() {
        if part.is_some_and(|part| index % 8 != part) {
            continue;
        }
        let scenery = read(&files, name);
        let start = Instant::now();
        let program = Linker::link(&scenery.entries, &Options::default(), &|_, _| true);
        let time = start.elapsed();
        (linking, longest) = (linking + time, longest.max(time));
        count += 1;
        events += program.event_count();
        for (kind, names) in faults(&program) {
            kinds.entry(kind).or_default().extend(names);
        }
        // the first minute as well
        let (mut world, mut events) = (Traffic::default(), Events::new(Arc::new(program), 1));
        run(&mut events, &mut world, &[DVec3::ZERO], 1..60 * STEPS_IN_SECOND);
        assert_eq!(world.gave_up, 0, "{name}");
    }
    println!("{count} sceneries, {events} events, linked in {linking:.2?}, the longest in {longest:.2?}");
    for (kind, names) in &kinds {
        println!("    {kind}: {} names", names.len());
    }
    assert!(count > 0 && events > 0);
}
