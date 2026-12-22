// SPDX-License-Identifier: MPL-2.0
//! Reads the sceneries of an installation. Run with
//! `cargo test --release -p rsz-scenery --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names other sceneries for the test `named`, with commas between them.

use std::collections::{BTreeMap};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_scenery::{Entry, Lines, Options, Triangles, Vertex, Visitor, read};
use rsz_text::{Diagnostics, Severity};
use rsz_vfs::{Layer, LayerSource, Vfs};

fn installation() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)
}

fn files() -> Option<Vfs> {
    let layer = Layer::scan(LayerSource::installation(&installation()?)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

/// Counts, and gives everything away.
#[derive(Default, PartialEq, Debug)]
struct Count {
    kinds: BTreeMap<String, u64>,
    chunks: u64,
    vertices: u64,
    /// A sum over all the vertices, to compare two readings by.
    sum: u64,
}

impl Visitor for Count {
    fn entry(&mut self, entry: Entry) {
        *self.kinds.entry(entry.item.kind().to_owned()).or_default() += 1;
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.chunks += 1;
        self.vertices += triangles.vertices.len() as u64;
        let last = triangles.vertices.last().copied().unwrap_or(Vertex::default());
        self.sum = self.sum.wrapping_add(u64::from(last.position[0].to_bits()) * triangles.vertices.len() as u64);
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
    println!("{name}: {:.2?}, {summary:?}, {} chunks", start.elapsed(), count.chunks);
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
        assert!(count.kinds["track"] > 0 && count.kinds["firstinit"] == 1, "{name}");
        let alone = Options {
            parallel: false,
            ..Options::default()
        };
        assert_eq!(count.kinds, read_scenery(&files, name, &alone).kinds, "{name}");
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
