// SPDX-License-Identifier: MPL-2.0
//! Animals on the lines of real sceneries. Run with
//! `cargo test --release -p rsz-wildlife --features track --test installation -- --ignored --nocapture --test-threads 1`.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};
use rsz_scenery::{Item, Options, Scenery, TrackKind};
use rsz_text::Diagnostics;
use rsz_track::{Follower, Network, NoNames, Run, Settings as TrackSettings};
use rsz_vfs::{Layer, LayerSource, Vfs, VfsPath};
use rsz_wildlife::flock::{SparrowSettings, Sparrows};
use rsz_wildlife::insects::names;
use rsz_wildlife::*;

fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

const CELL: f64 = 25.0;

/// The triangles of a scenery by the squares they are over.
struct Terrain {
    triangles: Vec<([DVec3; 3], bool)>,
    cells: HashMap<[i32; 2], Vec<u32>>,
    platforms: Vec<DVec3>,
}

fn cell(x: f64, z: f64) -> [i32; 2] {
    [x, z].map(|value| (value / CELL).floor() as i32)
}

impl Terrain {
    fn new(scenery: &Scenery) -> Self {
        let mut terrain = Self {
            triangles: Vec::new(),
            cells: HashMap::new(),
            platforms: Vec::new(),
        };
        for shape in &scenery.triangles {
            let water = shape.surface.material.as_deref().is_some_and(is_water_material);
            for corners in shape.vertices.as_chunks::<3>().0 {
                let corners =
                    corners.map(|vertex| shape.origin + DVec3::from(vertex.position.map(f64::from)));
                let low = corners.iter().fold(DVec3::MAX, |a, b| a.min(*b));
                let high = corners.iter().fold(DVec3::MIN, |a, b| a.max(*b));
                let (from, to) = (cell(low.x, low.z), cell(high.x, high.z));
                if i64::from(to[0] - from[0] + 1) * i64::from(to[1] - from[1] + 1) > 10_000 {
                    continue;
                }
                let index = terrain.triangles.len() as u32;
                terrain.triangles.push((corners, water));
                for x in from[0]..=to[0] {
                    for z in from[1]..=to[1] {
                        terrain.cells.entry([x, z]).or_default().push(index);
                    }
                }
            }
        }
        for entry in &scenery.entries {
            if let Item::Model(model) = &entry.item
                && is_platform_model(&model.model)
            {
                terrain.platforms.push(model.position);
            }
        }
        terrain
    }
}

impl Land for Terrain {
    fn ground(&self, point: DVec3, ceiling: f64) -> Option<Ground> {
        let mut found: Option<Ground> = None;
        for index in self.cells.get(&cell(point.x, point.z))? {
            let ([a, b, c], water) = self.triangles[*index as usize];
            let d = (b.z - c.z) * (a.x - c.x) + (c.x - b.x) * (a.z - c.z);
            if d.abs() < 1e-9 {
                continue;
            }
            let u = ((b.z - c.z) * (point.x - c.x) + (c.x - b.x) * (point.z - c.z)) / d;
            let v = ((c.z - a.z) * (point.x - c.x) + (a.x - c.x) * (point.z - c.z)) / d;
            let w = 1.0 - u - v;
            let height = u * a.y + v * b.y + w * c.y;
            if u >= 0.0
                && v >= 0.0
                && w >= 0.0
                && height <= ceiling
                && found.is_none_or(|f| height > f.height)
            {
                found = Some(Ground { height, water });
            }
        }
        found
    }

    fn platform(&self, point: DVec3) -> bool {
        // the reach of the models isn't read here
        self.platforms
            .iter()
            .any(|platform| platform_is_near(point, *platform, 30.0))
    }
}

/// An axle at the start of a track.
fn axle(network: &mut Network, track: TrackId, forwards: bool) -> Follower {
    let mut axle = Follower::default();
    let mut run = Run {
        vehicle: VehicleId(0),
        train: rsz_track::Train {
            speed_kmh: 0.0,
            braking: false,
            pantographs: false,
        },
        primary: false,
        on_rails: true,
        driver: true,
        cab_occupied: true,
        intended: None,
        others: &[],
        wish: &mut |_, _| None,
    };
    assert!(axle.put(network, track, forwards, &mut run, &mut Vec::new()));
    axle
}

fn told(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Track => "a switch or the end of the track",
        Refusal::Platform { .. } => "a platform",
        Refusal::RaisedGround { .. } => "raised ground",
        Refusal::NoWayOff { .. } => "no way off",
        Refusal::Seen => "seen",
    }
}

fn check(files: &Vfs, name: &str) {
    let start = Instant::now();
    let diagnostics = Diagnostics::default();
    let scenery =
        Scenery::read(files, name, &Options::default(), &diagnostics).expect("the scenery can be read");
    let mut network = Network::new(&scenery.entries, &NoNames, TrackSettings::default(), &diagnostics);
    let terrain = Terrain::new(&scenery);
    let wires: Vec<Wire> = rsz_track::Wires::new(&scenery.entries, &diagnostics)
        .wires()
        .iter()
        .map(|wire| Wire {
            start: wire.ends[0],
            end: wire.ends[1],
        })
        .collect();
    let mut covers = [0_usize; 3];
    for shape in &scenery.triangles {
        let of = shape.surface.material.as_deref().and_then(names::of_material);
        covers[of.map_or(0, |growth| growth as usize + 1)] += shape.vertices.len() / 3;
    }
    println!(
        "{name}: made in {:.1} s, {} tracks, {} wires, {} triangles: {} of grass, {} of water",
        start.elapsed().as_secs_f64(),
        network.tracks().len(),
        wires.len(),
        terrain.triangles.len(),
        covers[1],
        covers[2],
    );
    let rails: Vec<TrackId> = (0..network.tracks().len())
        .map(TrackId::from)
        .filter(|id| {
            let track = network.track(*id).expect("it is one of them");
            track.kind == TrackKind::Plain && track.way == rsz_scenery::Way::Rail
        })
        .collect();
    let mut refusals: BTreeMap<&str, u32> = BTreeMap::new();
    let (mut put, mut met, mut safe, mut flushed, mut tried) = ([0_u32; 2], 0_u32, 0_u32, 0_u32, 0_u32);
    let mut deciding = 0.0_f64;
    let sky = Sky::default();
    for (number, track) in rails.iter().step_by((rails.len() / 300).max(1)).enumerate() {
        let axle = axle(&mut network, *track, number % 2 == 0);
        let line = rsz_wildlife::TrackWay::new(&network, &axle, true);
        let Some(here) = line.place(0.0, Switches::AsSet) else {
            continue;
        };
        let speed = 25.0;
        let train = Train::new(1, here.position, here.forward, speed, &line);
        tried += 1;
        let near: Vec<Wire> = wires
            .iter()
            .filter(|wire| wire.start.distance(here.position) < 300.0)
            .copied()
            .collect();
        flushed += u32::from(Sparrows::new(number as u64, SparrowSettings::default()).flush(&train, &near));
        let boars = number % 4 < 2;
        let mut keeper = Keeper::new(
            number as u64,
            Settings {
                interval: 0.0,
                ..Settings::default()
            },
        );
        let distance = 500.0;
        let start = Instant::now();
        let result = keeper.put(0.0, &train, boars, distance, &terrain);
        deciding = deciding.max(start.elapsed().as_secs_f64());
        if let Err(refusal) = result {
            *refusals.entry(told(refusal)).or_default() += 1;
            continue;
        }
        put[usize::from(boars)] += 1;
        // the train goes there, without a horn
        let mut hit = [false; 5];
        let mut shown = Vec::new();
        for step in 0..1500 {
            let now = f64::from(step) * 0.02;
            let Some(front) = line.place(speed * now, Switches::AsSet) else {
                break;
            };
            let train = Train::new(1, front.position, front.forward, speed, &NoWay);
            keeper.update(
                now,
                0.02,
                &Around {
                    trains: &[train],
                    walkers: &[],
                    land: &terrain,
                    sky: &sky,
                },
            );
            keeper.take_changes().for_each(drop);
            shown.clear();
            keeper.herds().show(now, &mut shown);
            for (index, animal) in shown.iter().enumerate() {
                assert!(animal.position.is_finite());
                hit[index] |= animal.position.distance(front.position) < 1.5;
            }
            // the ground was looked at where it runs
            if let Some(deer) = shown.first().filter(|_| !boars) {
                let ground = terrain.ground(deer.position, deer.position.y + 1.0);
                if deer.position.distance(front.position) > 60.0 && step > 1300 {
                    assert!(ground.is_some_and(|ground| !ground.water));
                }
            }
        }
        let count = if boars { 5 } else { 1 };
        met += count;
        safe += count - hit.iter().filter(|hit| **hit).count() as u32;
    }
    println!(
        "  at {tried} places: {} deer and {} herds put, refused {refusals:?}; {safe} of {met} animals got away; \
         the longest search {:.2} ms; sparrows on the wires at {flushed}",
        put[0],
        put[1],
        deciding * 1e3
    );
    assert!(put[0] + put[1] > 0);
    assert!(safe * 100 >= met * 97);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn td() {
    if let Some(files) = files() {
        check(&files, "td.scn");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn zwierzyniec() {
    if let Some(files) = files() {
        check(&files, "zwierzyniec_sm42.scn");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn models_of_the_animals() {
    let Some(files) = files() else { return };
    for clip in Clip::ALL {
        let model = clip.baked().model;
        let path =
            |extension: &str| VfsPath::parse(&format!("models/{model}.{extension}")).expect("a sound path");
        let there = ["e3d", "t3d"].map(|extension| files.find(&path(extension)).is_some());
        println!(
            "{clip:?}: {model} {}",
            if there[0] || there[1] {
                "is there"
            } else {
                "is not there"
            }
        );
        if model.contains("jelen") {
            assert!(there[0] || there[1]);
        }
    }
}
