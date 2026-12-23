// SPDX-License-Identifier: MPL-2.0
//! The weather of the sceneries of an installation. Run with
//! `cargo test -p rsz-weather --test installation -- --ignored --nocapture`; `RSZ_PART` (0 to 3) takes a quarter of them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use rsz_scenery::{Entry, Item, Lines, Options, Triangles, Visitor, read};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::georeference::Origin;
use rsz_weather::{Choice, Setup, Stations, World};

fn installation() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)
}

fn files(folder: &Path) -> Vfs {
    let layer = Layer::scan(LayerSource::installation(folder)).expect("the installation can be read");
    Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts")
}

fn sceneries(folder: &Path) -> Vec<String> {
    let part: Option<usize> = std::env::var("RSZ_PART").ok().and_then(|part| part.parse().ok());
    let mut names: Vec<String> = std::fs::read_dir(folder.join("scenery"))
        .expect("there is a folder of sceneries")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.to_ascii_lowercase().ends_with(".scn"))
        .collect();
    names.sort_unstable();
    let mine = |index: usize| part.is_none_or(|part| index % 4 == part);
    names
        .into_iter()
        .enumerate()
        .filter(|(index, _)| mine(*index))
        .map(|(_, name)| name)
        .collect()
}

/// Keeps what a scenery says about its weather.
#[derive(Default)]
struct Told(Vec<Item>);

impl Visitor for Told {
    fn entry(&mut self, entry: Entry) {
        if matches!(entry.item, Item::Weather(_) | Item::Atmosphere(_) | Item::Time(_)) {
            self.0.push(entry.item);
        }
    }

    fn triangles(&mut self, _: Triangles) {}

    fn lines(&mut self, _: Lines) {}
}

struct Found {
    sections: usize,
    atmospheres: usize,
    times: usize,
    fog: Option<[f64; 2]>,
    overcast: Option<f32>,
    station: Option<String>,
    faults: usize,
}

fn weather_of(files: &Vfs, name: &str) -> Found {
    let mut told = Told::default();
    let options = Options {
        geometry: false,
        parallel: false,
        ..Options::default()
    };
    read(files, name, &options, &Diagnostics::default(), &mut told).expect("the scenery is there");
    let of = |kind: &str| told.0.iter().filter(|item| item.kind() == kind).count();

    let origin = Origin::find(files, "scenery/", name);
    let mut setup = Setup {
        seed: 1,
        ..Setup::default()
    };
    setup.place = origin.map(|origin| origin.place(rsz_core::glam::DVec3::ZERO).into());
    setup.take_scenery(&told.0);
    let mut faults = 0;
    for choice in [Choice::Scenery, Choice::Climate] {
        let (mut world, found) = World::new(
            &Setup {
                choice,
                ..setup.clone()
            },
            Stations::builtin(),
        );
        faults += found.len();
        world.advance(600.0);
        // what isn't sound isn't taken back
        let state = world.snapshot();
        world
            .restore(state)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let told = world.told();
        assert!(
            (0.0..=2.0).contains(&told.overcast) && !told.report.is_empty(),
            "{name}: {told:?}"
        );
    }
    Found {
        sections: of("weather"),
        atmospheres: of("atmo"),
        times: of("time"),
        fog: setup.atmosphere.as_ref().map(|atmosphere| atmosphere.fog),
        overcast: setup
            .atmosphere
            .as_ref()
            .and_then(|atmosphere| atmosphere.overcast),
        station: setup
            .place
            .map(|place| Stations::builtin().at(Some(place)).name.to_string()),
        faults,
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_scenery_makes_a_weather() {
    let Some(folder) = installation() else { return };
    let (files, names) = (files(&folder), sceneries(&folder));
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut found = Vec::new();
        while let Some(name) = names.get(next.fetch_add(1, Ordering::Relaxed)) {
            found.push((name.clone(), weather_of(&files, name)));
        }
        found
    };
    let all: Vec<(String, Found)> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        runs.into_iter().flat_map(|run| run.join().unwrap()).collect()
    });
    assert_eq!(all.len(), names.len());

    let count = |has: fn(&Found) -> bool| all.iter().filter(|(_, found)| has(found)).count();
    println!("{} sceneries in {:.1?}", all.len(), start.elapsed());
    println!("with a weather section {}", count(|f| f.sections > 0));
    println!(
        "with an atmo {}, with several {}",
        count(|f| f.atmospheres > 0),
        count(|f| f.atmospheres > 1)
    );
    println!("with a time {}", count(|f| f.times > 0));
    println!(
        "with words of a weather not understood {}",
        count(|f| f.faults > 0)
    );
    println!(
        "with a fog drawn between two numbers {}",
        count(|f| f.fog.is_some_and(|[from, to]| from != to))
    );
    println!(
        "with clouds drawn {}",
        count(|f| f.overcast.is_some_and(|o| o < 0.0))
    );
    println!(
        "with rain or snow {}",
        count(|f| f.overcast.is_some_and(|o| o > 1.0))
    );
    println!("on the map {}", count(|f| f.station.is_some()));
    let mut stations: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, found) in &all {
        *stations
            .entry(found.station.as_deref().unwrap_or("nowhere"))
            .or_default() += 1;
    }
    println!("their climates: {stations:?}");
}
