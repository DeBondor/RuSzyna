// SPDX-License-Identifier: MPL-2.0
//! How much memory the reading of a scenery takes. Run one after another, on an installation:
//! `RSZ_SCENERY=mini.scn cargo test --release -p rsz-scenery --test memory -- --ignored --nocapture --test-threads 1`.

use std::alloc::System;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use cap::Cap;
use rsz_core::glam::DVec3;
use rsz_scenery::cache::{Cache, CacheUse};
use rsz_scenery::near::squares_near;
use rsz_scenery::{
    CELL, Entry, Lines, Options, Place, Scenery, Sources, TemplateShape, Triangles, Visitor, read_from,
};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};

/// Counts every byte the program has on its heap.
#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

fn files() -> Option<Vfs> {
    let game = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&game)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

fn names() -> Vec<String> {
    let names = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "mini.scn".to_owned());
    names.split(',').map(str::to_owned).collect()
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// Gives the shapes away and keeps the entries.
#[derive(Default)]
struct Away {
    entries: Vec<Entry>,
}

impl Visitor for Away {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    fn triangles(&mut self, _: Triangles) {}

    fn lines(&mut self, _: Lines) {}
}

fn measure<T>(name: &str, how: &str, read: impl FnOnce(&Diagnostics) -> T) {
    let diagnostics = Diagnostics::default();
    let before = HEAP.allocated();
    let peak_before = HEAP.max_allocated();
    let start = Instant::now();
    let result = read(&diagnostics);
    let time = start.elapsed().as_secs_f64();
    let (now, peak) = (HEAP.allocated() - before, HEAP.max_allocated());
    let raised = if peak > peak_before { "" } else { " at most" };
    println!(
        "{name}, {how}: {time:.1} s, result {:.0} MB, peak{raised} {:.0} MB",
        mb(now),
        mb(peak - before)
    );
    drop(result);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn shapes_given_away() {
    let Some(files) = files() else { return };
    for name in names() {
        measure(&name, "shapes given away", |diagnostics| {
            let mut away = Away::default();
            let sources = Sources::of_vfs(&files);
            read_from(&sources, &name, &Options::default(), diagnostics, &mut away)
                .expect("the scenery is there");
            away
        });
    }
}

/// Makes the cache, reads from it, and then only what is near the middle of the ground. The cache is removed at the end.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_a_cache() {
    let Some(files) = files() else { return };
    let game = std::env::var_os("RSZ_MASZYNA_DIR")
        .map(PathBuf::from)
        .expect("it is there");
    let temporary = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).expect("a folder can be made");
    let folder = UserDir::open(temporary.path(), &[&game]).expect("the folder is one of ours");
    let cache = Cache::new(&folder, &files);
    let sources = Sources::of_vfs(&files);
    let options = Options::default();
    for name in names() {
        let mut faults = Vec::new();
        for how in ["the cache made", "from the cache"] {
            measure(&name, how, |diagnostics| {
                let mut away = Away::default();
                let read = cache.read(&sources, &name, &options, diagnostics, &mut away);
                let (summary, used) = read.expect("the scenery is there");
                assert_eq!(used == CacheUse::Current, how == "from the cache", "{used:?}");
                faults.push((summary, diagnostics.len(), away.entries.len()));
                away
            });
        }
        assert_eq!(faults[0], faults[1]);
        let size: u64 = folder
            .list("")
            .expect("it can be listed")
            .iter()
            .map(|file| file.size)
            .sum();
        println!(
            "{name}: {:?}, the cache has {:.0} MB",
            faults[0],
            mb(size as usize)
        );
        measure(&name, "2 km around a place, from the cache", |_| {
            let stored = cache.open(&sources, &name, &options).expect("it is up to date");
            let squares: Vec<_> = stored.squares().collect();
            // where there is most to see
            let (square, _) = squares
                .iter()
                .max_by_key(|(_, size)| *size)
                .expect("there is ground");
            let place = DVec3::new(f64::from(square.0) + 0.5, 0.0, f64::from(square.1) + 0.5) * CELL;
            let near = squares_near(place, 2000.0);
            let shapes: Vec<_> = near
                .iter()
                .map(|square| stored.read_square(*square).expect("it is whole"))
                .collect();
            (stored, shapes)
        });
        cache.tidy(0).expect("it can be removed");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn everything_kept() {
    let Some(files) = files() else { return };
    for name in names() {
        measure(&name, "everything kept", |diagnostics| {
            Scenery::read_from(&Sources::of_vfs(&files), &name, &Options::default(), diagnostics)
                .expect("the scenery is there")
        });
    }
}

/// Keeps everything, the shapes of templates once with their places.
#[derive(Default)]
struct Sharing {
    rest: Scenery,
    placed: Vec<(Arc<TemplateShape>, Place)>,
}

impl Visitor for Sharing {
    fn entry(&mut self, entry: Entry) {
        self.rest.entry(entry);
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.rest.triangles(triangles);
    }

    fn lines(&mut self, lines: Lines) {
        self.rest.lines(lines);
    }

    fn placed(&mut self, shape: &Arc<TemplateShape>, place: &Place, _: &rsz_text::Location) -> bool {
        // as whoever draws them would have them
        shape.vertices();
        self.placed.push((Arc::clone(shape), *place));
        true
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn shapes_of_templates_shared() {
    let Some(files) = files() else { return };
    for name in names() {
        measure(&name, "all kept, templates shared", |diagnostics| {
            let mut kept = Sharing::default();
            let sources = Sources::of_vfs(&files);
            let read = read_from(&sources, &name, &Options::default(), diagnostics, &mut kept);
            let all = read.expect("the scenery is there").triangles;
            let shared: usize = kept.placed.iter().map(|(shape, _)| shape.triangles()).sum();
            let places = kept.placed.len();
            println!("{name}: {all} triangles, {shared} of them in {places} places of shapes read once");
            kept
        });
    }
}

/// A file of some kilobytes whose frames together have far more than it says.
#[test]
fn the_frames_of_a_package_take_no_more_than_it_says() {
    // blocks which each repeat one byte 128 KiB times, 16 MiB of them, in a window as large
    let frame = |says: Option<u64>| {
        let mut frame = vec![0x28, 0xB5, 0x2F, 0xFD];
        frame.extend([if says.is_some() { 0xC0 } else { 0 }, 0x70]);
        frame.extend(says.map(u64::to_le_bytes).into_iter().flatten());
        for block in 1..=128_u32 {
            let head = (1 << 17) << 3 | 1 << 1 | u32::from(block == 128);
            frame.extend(&head.to_le_bytes()[..3]);
            frame.push(0);
        }
        frame
    };
    for (says, frames) in [(None, 1), (None, 40), (Some(16 << 20), 40), (Some(1000), 40)] {
        let mut file = b"EU07ESPK\x05\0\0\0\0\0\0\0".to_vec();
        file.extend((16_u64 << 20).to_le_bytes());
        for _ in 0..frames {
            file.extend(frame(says));
        }
        let before = HEAP.allocated();
        assert!(rsz_scenery::world::Header::parse(&file).is_err());
        let most = mb(HEAP.max_allocated() - before);
        // what it says, and what one frame keeps until it shows, both with room to grow
        assert!(most < 100.0, "{} bytes took {most:.0} MB", file.len());
    }
}
