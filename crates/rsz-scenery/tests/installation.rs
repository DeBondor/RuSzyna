// SPDX-License-Identifier: MPL-2.0
//! Reads the sceneries of an installation. Run with
//! `cargo test --release -p rsz-scenery --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names other sceneries for the test `named`, with commas between them, and `RSZ_PART` (0 to 3) a quarter
//! of all for `every_scenery_without_shapes`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_scenery::timetable::Timetable;
use rsz_scenery::{Entry, Header, Item, Lines, Options, Scenery, Triangles, Visitor, read, read_header};
use rsz_text::{Diagnostics, Severity};
use rsz_vfs::{Layer, LayerSource, Vfs};

fn installation() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)
}

fn files() -> Option<Vfs> {
    let layer =
        Layer::scan(LayerSource::installation(&installation()?)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

/// Counts, and gives everything away.
#[derive(Default, PartialEq, Debug)]
struct Count {
    kinds: BTreeMap<String, u64>,
    chunks: u64,
    vertices: u64,
}

impl Visitor for Count {
    fn entry(&mut self, entry: Entry) {
        *self.kinds.entry(entry.item.kind().to_owned()).or_default() += 1;
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.chunks += 1;
        self.vertices += triangles.vertices.len() as u64;
    }

    fn lines(&mut self, lines: Lines) {
        self.chunks += 1;
        self.vertices += lines.points.len() as u64;
    }

    fn progress(&mut self, _done: f64) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}

/// The message without what differs from place to place.
fn kind_of(message: &str) -> String {
    let mut kind = String::new();
    let mut quoted = false;
    for c in message.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                kind.push(c);
            }
            _ if quoted => {}
            '0'..='9' => {
                if !kind.ends_with('#') {
                    kind.push('#');
                }
            }
            _ => kind.push(c),
        }
    }
    kind
}

fn report(diagnostics: &Diagnostics) {
    let mut kinds: BTreeMap<(Severity, String), (u64, usize, String)> = BTreeMap::new();
    for fault in diagnostics.list() {
        let entry = kinds
            .entry((fault.severity, kind_of(&fault.message)))
            .or_insert_with(|| (0, 0, fault.to_string()));
        entry.0 += u64::from(fault.count);
        entry.1 += 1;
    }
    for ((severity, kind), (count, places, example)) in kinds {
        println!("    {severity} x{count} in {places} places: {kind}\n        {example}");
    }
    println!("    left out of the list: {}", diagnostics.left_out());
}

fn read_scenery(files: &Vfs, name: &str, options: &Options) -> Count {
    let diagnostics = Diagnostics::default();
    let mut count = Count::default();
    let start = Instant::now();
    let summary = read(files, name, options, &diagnostics, &mut count).expect("the scenery is there");
    println!(
        "{name}: {:.2?}, {summary:?}, {} chunks",
        start.elapsed(),
        count.chunks
    );
    println!("    {:?}", count.kinds);
    report(&diagnostics);
    count
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_sceneries() {
    let Some(files) = files() else { return };
    for name in ["mini.scn", "mini_road.scn", "td.scn", "zwierzyniec_sm42.scn"] {
        let count = read_scenery(&files, name, &Options::default());
        assert!(
            count.kinds["track"] > 0 && count.kinds["firstinit"] == 1,
            "{name}"
        );
        let alone = Options {
            parallel: false,
            ..Options::default()
        };
        let alone = read_scenery(&files, name, &alone);
        assert_eq!(
            (&count.kinds, count.vertices),
            (&alone.kinds, alone.vertices),
            "{name}"
        );
    }
}

/// All of the sceneries without their shapes, `RSZ_PART` of 4 at a time.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_scenery_without_shapes() {
    let Some(files) = files() else { return };
    let part = std::env::var("RSZ_PART").ok().and_then(|part| part.parse().ok());
    let options = Options {
        geometry: false,
        ..Options::default()
    };
    let diagnostics = Diagnostics::default();
    let mut count = Count::default();
    let start = Instant::now();
    for (index, name) in sceneries().iter().enumerate() {
        if part.is_none_or(|part: usize| index % 4 == part) {
            read(&files, name, &options, &diagnostics, &mut count).expect("the scenery is there");
        }
    }
    println!("{:.2?}: {:?}", start.elapsed(), count.kinds);
    report(&diagnostics);
}

fn sceneries() -> Vec<String> {
    let folder = installation().expect("checked by the caller").join("scenery");
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .expect("there is a folder of sceneries")
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.to_ascii_lowercase().ends_with(".scn"))
        .collect();
    names.sort_unstable();
    names
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn named() {
    let (Some(files), Ok(names)) = (files(), std::env::var("RSZ_SCENERY")) else {
        return;
    };
    let options = Options {
        parallel: std::env::var_os("RSZ_ALONE").is_none(),
        ..Options::default()
    };
    for name in names.split(',') {
        read_scenery(&files, name, &options);
    }
}

fn headers(diagnostics: &Diagnostics) -> Vec<(String, Header)> {
    let folder = installation().expect("checked by the caller").join("scenery");
    let read = |name: String| {
        let bytes = std::fs::read(folder.join(&name)).expect("the scenery can be read");
        let header = read_header(&bytes, &name, diagnostics);
        (name, header)
    };
    sceneries().into_iter().map(read).collect()
}

/// What the launcher shows of all the sceneries.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_header() {
    let Some(files) = files() else { return };
    let diagnostics = Diagnostics::default();
    let start = Instant::now();
    let headers = headers(&diagnostics);
    println!("{} headers in {:.2?}", headers.len(), start.elapsed());
    let count = |what: &str, of: fn(&Header) -> usize| {
        let counts: Vec<usize> = headers.iter().map(|(_, header)| of(header)).collect();
        let some = counts.iter().filter(|count| **count > 0).count();
        println!("    {what}: {} in {some} sceneries", counts.iter().sum::<usize>());
    };
    count("titles", |header| usize::from(header.title.is_some()));
    count("lines of descriptions", |header| header.description.len());
    count("categories", |header| usize::from(header.category.is_some()));
    count("pictures", |header| usize::from(header.image.is_some()));
    count("links", |header| header.links.len());
    count("places on the map", |header| {
        usize::from(header.georeference.is_some())
    });
    count("old", |header| usize::from(header.old));
    count("times", |header| usize::from(header.time.is_some()));
    count("includes", |header| header.includes.len());
    count("trainsets", |header| header.trainsets.len());
    count("described trainsets", |header| {
        header
            .trainsets
            .iter()
            .filter(|trainset| trainset.description.is_some())
            .count()
    });
    count("vehicles", |header| {
        header
            .trainsets
            .iter()
            .map(|trainset| trainset.vehicles.len())
            .sum()
    });
    report(&diagnostics);

    // the header has the trainsets the whole scenery has, but for those without vehicles
    let name = "zwierzyniec_sm42.scn";
    let scenery = Scenery::read(&files, name, &Options::default(), &Diagnostics::default())
        .expect("the scenery is there");
    let whole: Vec<_> = scenery
        .entries
        .iter()
        .filter(|entry| entry.at.file.ends_with(name))
        .filter_map(|entry| match &entry.item {
            Item::Trainset(trainset) => {
                Some((trainset.lines, trainset.name.clone(), trainset.vehicles.len()))
            }
            _ => None,
        })
        .collect();
    let (_, header) = headers
        .iter()
        .find(|(other, _)| other == name)
        .expect("the scenery is there");
    let trainsets = header
        .trainsets
        .iter()
        .filter(|trainset| !trainset.vehicles.is_empty());
    let brief: Vec<_> = trainsets
        .map(|trainset| (trainset.lines, trainset.name.clone(), trainset.vehicles.len()))
        .collect();
    assert_eq!(brief, whole);
}

/// The timetables of all trainsets of the `.scn` files.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_timetable() {
    let Some(files) = files() else { return };
    let headers = headers(&Diagnostics::default());
    let trainsets = headers.iter().flat_map(|(_, header)| &header.trainsets);
    let names: BTreeSet<_> = trainsets.map(|trainset| trainset.name.clone()).collect();
    let diagnostics = Diagnostics::default();
    let (mut read, mut stops, mut limits) = (0, 0, 0);
    let mut faults: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let start = Instant::now();
    for name in names.iter().filter(|name| &***name != "none") {
        match Timetable::load(&files, name, &diagnostics) {
            Ok(timetable) if timetable.stops.is_empty() => limits += 1,
            Ok(timetable) => {
                read += 1;
                stops += timetable.stops.len();
            }
            Err(unread) => faults
                .entry(unread.fault.to_string())
                .or_default()
                .push(name.to_string()),
        }
    }
    println!(
        "{} names in {:.2?}: {read} timetables with {stops} stops, {limits} speed limits",
        names.len(),
        start.elapsed()
    );
    for (fault, names) in faults {
        println!(
            "    x{} {fault}: {:?}",
            names.len(),
            &names[..names.len().min(12)]
        );
    }
    report(&diagnostics);
}
