// SPDX-License-Identifier: MPL-2.0
//! The heights of far terrain in a folder of the player, and what they cost on an installation:
//! `RSZ_SCENERY=l053.scn cargo test -p rsz-scenery --test far -- --ignored --nocapture --test-threads 1`.
//! `RSZ_FAR_GAME` names another folder of a game than `RSZ_MASZYNA_DIR`, `RSZ_FAR_CACHE` the one the heights are made in.

use std::alloc::System;
use std::collections::BTreeMap;
use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use cap::Cap;
use rayon::prelude::*;
use rsz_core::glam::{DVec2, DVec3};
use rsz_scenery::cache::CacheError;
use rsz_scenery::far::{FarCache, FarSettings, FarTerrain};
use rsz_scenery::heights::{DrawnSections, FINEST_LEVEL, HeightsFile, corner_of, side_of};
use rsz_scenery::near::squares_near;
use rsz_scenery::{Error, Sources};
use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};
use tempfile::TempDir;

/// Counts every byte the program has on its heap.
#[global_allocator]
static HEAP: Cap<System> = Cap::new(System, usize::MAX);

/// A field of 600 m, and one beside it which isn't ground: it is in no file of terrain.
const FIELD: &str = "node -1 0 none triangles field
0 100 0 0 1 0 0 0 end 600 100 0 0 1 0 1 0 end 0 106 600 0 1 0 0 1 endtri\n";
const HOUSES: &str = "node -1 0 none triangles wall
5000 200 0 0 1 0 0 0 end 5600 200 0 0 1 0 1 0 end 5000 200 600 0 1 0 0 1 endtri\n";

const ON: FarSettings = FarSettings {
    enabled: true,
    most_kept: 512 << 20,
};

fn vfs_of(game: &Path) -> Vfs {
    let layer = Layer::scan(LayerSource::installation(game)).expect("the folder can be read");
    Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts")
}

struct Place {
    _temporary: TempDir,
    game: PathBuf,
    folder: UserDir,
}

impl Place {
    fn new() -> Self {
        let temporary = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let game = temporary.path().join("game");
        fs::create_dir_all(game.join("scenery")).unwrap();
        let folder = UserDir::open(&temporary.path().join("far"), &[&game]).unwrap();
        let place = Self {
            _temporary: temporary,
            game,
            folder,
        };
        place.write("day.scn", "include map.scm end\ntime 10:00 4:00 20:00 endtime\n");
        place.write(
            "night.scn",
            "include map.scm end\ntime 23:00 4:00 20:00 endtime\n",
        );
        place.write("bare.scn", "include houses.scm end\n");
        place.write("map.scm", "include field_ter.scm end include houses.scm end\n");
        place.write("field_ter.scm", FIELD);
        place.write("houses.scm", HOUSES);
        place
    }

    fn path(&self, name: &str) -> PathBuf {
        self.game.join("scenery").join(name)
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.path(name), text).unwrap();
    }

    fn prepare(&self, scenery: &str, settings: FarSettings) -> Option<Arc<HeightsFile>> {
        let vfs = vfs_of(&self.game);
        let cache = FarCache::new(&self.folder, &vfs, settings);
        cache
            .prepare(
                &Sources::of_vfs(&vfs),
                scenery,
                &mut |_| ControlFlow::Continue(()),
            )
            .unwrap()
    }

    fn open(&self, scenery: &str) -> Result<Option<Arc<HeightsFile>>, CacheError> {
        let vfs = vfs_of(&self.game);
        FarCache::new(&self.folder, &vfs, ON).open(&Sources::of_vfs(&vfs), scenery)
    }

    /// The files with this ending.
    fn files(&self, end: &str) -> Vec<String> {
        let files = self.folder.list("").unwrap().into_iter();
        files
            .map(|file| file.name)
            .filter(|name| name.ends_with(end))
            .collect()
    }

    /// Makes a file of the folder so many seconds older.
    fn age(&self, name: &str, seconds: u64) {
        let path = self.folder.disk_path(name).unwrap();
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(seconds))
            .unwrap();
    }
}

fn height(heights: &HeightsFile, x: f64, z: f64) -> Option<f64> {
    let finest = heights.tiles().filter(|tile| tile.level() == FINEST_LEVEL);
    let mut found = finest.filter_map(|tile| heights.read(tile).unwrap().height(DVec2::new(x, z)));
    found.next()
}

#[test]
fn without_the_setting_nothing_is_read_or_written() {
    let place = Place::new();
    assert!(!FarSettings::default().enabled);
    assert!(place.prepare("day.scn", FarSettings::default()).is_none());
    // not even whether there is such a scenery
    assert!(place.prepare("missing.scn", FarSettings::default()).is_none());
    assert_eq!(place.files(""), [""; 0]);
}

#[test]
fn heights_are_made_once_of_the_files_of_terrain() {
    let place = Place::new();
    assert!(matches!(place.open("day.scn"), Err(CacheError::None)));
    let heights = place.prepare("day.scn", ON).unwrap();
    assert_eq!(heights.materials(), ["field"]);
    let there = height(&heights, 100.0, 200.0).unwrap();
    assert!((there - 102.0).abs() < 0.01, "{there}");
    assert_eq!(height(&heights, 5_100.0, 100.0), None);
    let files = place.files("");
    assert_eq!(files.len(), 2, "{files:?}");
    // the next time they are only opened: a file which is a day old stays so
    let name = &place.files(".heights")[0];
    place.age(name, 86_400);
    let modified = |place: &Place| place.folder.list("").unwrap().iter().map(|f| f.modified).min();
    let before = modified(&place);
    assert!(place.open("day.scn").unwrap().is_some());
    assert!(place.prepare("day.scn", ON).is_some());
    assert_eq!(modified(&place), before);
}

#[test]
fn the_scenarios_of_a_map_share_its_heights() {
    let place = Place::new();
    place.prepare("day.scn", ON).unwrap();
    place.prepare("night.scn", ON).unwrap();
    assert_eq!(place.files(".far").len(), 2);
    assert_eq!(place.files(".heights").len(), 1);
}

#[test]
fn a_scenery_without_files_of_terrain_has_none_and_that_is_kept() {
    let place = Place::new();
    assert!(place.prepare("bare.scn", ON).is_none());
    assert_eq!((place.files(".far").len(), place.files(".heights").len()), (1, 0));
    assert!(matches!(place.open("bare.scn"), Ok(None)));
}

#[test]
fn another_ground_makes_other_heights() {
    let place = Place::new();
    place.prepare("day.scn", ON).unwrap();
    place.write("field_ter.scm", &FIELD.replace("106", "112.5"));
    assert!(matches!(place.open("day.scn"), Err(CacheError::Old(_))));
    let heights = place.prepare("day.scn", ON).unwrap();
    let there = height(&heights, 100.0, 300.0).unwrap();
    assert!((there - 106.25).abs() < 0.01, "{there}");
}

#[test]
fn what_is_damaged_or_gone_is_made_again() {
    let place = Place::new();
    place.prepare("day.scn", ON).unwrap();
    for end in [".far", ".heights"] {
        let name = place.files(end).remove(0);
        place.folder.write(&name, b"nothing").unwrap();
        assert!(place.open("day.scn").is_err(), "{end}");
        assert!(place.prepare("day.scn", ON).is_some(), "{end}");
        place.folder.remove_file(&name).unwrap();
        assert!(matches!(place.open("day.scn"), Err(CacheError::None)), "{end}");
        assert!(place.prepare("day.scn", ON).is_some(), "{end}");
    }
}

#[test]
fn it_can_be_stopped_and_leaves_nothing() {
    let place = Place::new();
    let vfs = vfs_of(&place.game);
    let cache = FarCache::new(&place.folder, &vfs, ON);
    let stopped = cache.prepare(&Sources::of_vfs(&vfs), "day.scn", &mut |_| ControlFlow::Break(()));
    assert!(
        matches!(stopped, Err(CacheError::Scenery(Error::Stopped))),
        "{stopped:?}"
    );
    assert_eq!(place.files(""), [""; 0]);
}

#[test]
fn the_oldest_go_when_there_is_no_room_and_the_newest_stay() {
    let place = Place::new();
    for number in 0..3_u32 {
        let scenery = format!("s{number}.scn");
        place.write(&scenery, &format!("include s{number}_ter.scm end\n"));
        let text = FIELD.replace("106", &format!("{}", 110 + number));
        place.write(&format!("s{number}_ter.scm"), &text);
        place.prepare(&scenery, ON).unwrap();
        // the first is the oldest
        for file in place.files("") {
            let old = place.folder.list("").unwrap();
            let old = old.iter().find(|entry| entry.name == file).unwrap();
            let age = old.modified.unwrap().elapsed().unwrap_or_default().as_secs();
            place.age(&file, age + 60);
        }
    }
    let size = |place: &Place| -> u64 {
        let files = place.folder.list("").unwrap();
        let heights = files.iter().filter(|file| file.name.ends_with(".heights"));
        heights.map(|file| file.size).sum()
    };
    let all = size(&place);
    let vfs = vfs_of(&place.game);
    let cache = FarCache::new(&place.folder, &vfs, ON);
    assert_eq!(cache.tidy(all).unwrap(), 0);
    assert_eq!(cache.tidy(all - 1).unwrap(), 2);
    assert!(matches!(place.open("s0.scn"), Err(CacheError::None)));
    assert!(place.open("s1.scn").is_ok() && place.open("s2.scn").is_ok());
    // a scenery without heights which was asked for later doesn't push the last ones out
    let tight = FarSettings { most_kept: 1, ..ON };
    assert!(place.prepare("bare.scn", tight).is_none());
    assert_eq!(place.files(".heights").len(), 1);
    assert!(place.open("s2.scn").is_ok());
    // what a program left unfinished long ago goes, what another may be making stays, and so do files of others
    let left = ["0123456789abcdef.heights.7.tmp", "x-0123.far.8.tmp", "notes.txt"];
    for name in left {
        place.folder.write(name, b"half").unwrap();
    }
    assert_eq!(cache.tidy(u64::MAX).unwrap(), 0);
    for name in left {
        place.age(name, 7_200);
    }
    assert_eq!(cache.tidy(u64::MAX).unwrap(), 2);
    assert_eq!(place.files(".txt"), ["notes.txt"]);
}

fn mb(bytes: usize) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// What the tiles of a level come to.
#[derive(Default)]
struct Level {
    tiles: usize,
    pieces: usize,
    triangles: usize,
    bytes: usize,
    slowest: f64,
    seconds: f64,
}

/// Makes the heights of sceneries and everything which is drawn of them from their middle.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn what_it_costs() {
    let game = std::env::var_os("RSZ_FAR_GAME").or_else(|| std::env::var_os("RSZ_MASZYNA_DIR"));
    let Some(game) = game.map(PathBuf::from) else {
        return;
    };
    let temporary = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let kept = std::env::var_os("RSZ_FAR_CACHE").map_or(temporary.path().join("far"), PathBuf::from);
    let folder = UserDir::open(&kept, &[&game]).unwrap();
    let vfs = vfs_of(&game);
    let names = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| "l053.scn".to_owned());
    for name in names.split(',') {
        let cache = FarCache::new(&folder, &vfs, ON);
        let sources = Sources::of_vfs(&vfs);
        let (before, start) = (HEAP.allocated(), Instant::now());
        let heights = cache.prepare(&sources, name, &mut |_| ControlFlow::Continue(()));
        let heights = heights.unwrap_or_else(|error| panic!("{name}: {error}"));
        let (made, peak) = (start.elapsed().as_secs_f64(), HEAP.max_allocated() - before);
        let Some(heights) = heights else {
            println!("{name}: no ground in files of terrain, {made:.1} s");
            continue;
        };
        drop(heights);
        let start = Instant::now();
        let heights = cache.open(&sources, name).unwrap().unwrap();
        let opened = start.elapsed().as_secs_f64();
        let summary = heights.summary().clone();
        println!(
            "{name}: made in {made:.1} s, peak {:.0} MB, opened in {opened:.3} s, {:.1} MB on the disk, {:.0} km2, {} materials, list {:.1} MB",
            mb(peak),
            mb(heights.size() as usize),
            summary.area,
            heights.materials().len(),
            mb(HEAP.allocated() - before),
        );
        draw(name, heights);
    }
}

/// Everything drawn from over the middle of the ground, with the squares within 2.5 km drawn from near.
fn draw(name: &str, heights: Arc<HeightsFile>) {
    let finest: Vec<_> = heights
        .tiles()
        .filter(|tile| tile.level() == FINEST_LEVEL)
        .collect();
    let sum: DVec2 = finest.iter().map(|tile| corner_of(*tile)).sum();
    let mean = sum / finest.len() as f64;
    let from_mean = |tile: &&_| corner_of(**tile).distance_squared(mean);
    let middle = finest
        .iter()
        .min_by(|a, b| from_mean(a).total_cmp(&from_mean(b)))
        .unwrap();
    let at = corner_of(*middle) + DVec2::splat(512.0);
    let camera = DVec3::new(at.x, f64::from(heights.range(*middle).unwrap().1) + 3.0, at.y);
    let mut near = DrawnSections::around(camera, 2_500.0);
    for square in squares_near(camera, 2_500.0) {
        near.mark_square(square);
    }
    let summary = heights.summary().clone();
    let mut far = FarTerrain::new(heights);
    let mut levels: BTreeMap<u8, Level> = BTreeMap::new();
    let mut sizes = BTreeMap::new();
    let start = Instant::now();
    let walk = loop {
        let walk = far.walk(camera, &near, &|_, _| true);
        let tasks = far.plan(&walk, 256);
        if tasks.is_empty() {
            break walk;
        }
        let made: Vec<_> = tasks
            .par_iter()
            .map(|task| {
                let start = Instant::now();
                (task.run(&|_| true), start.elapsed().as_secs_f64())
            })
            .collect();
        for (tile, seconds) in made {
            assert!(tile.fault.is_none(), "{name}: {:?}", tile.fault);
            let level = levels.entry(tile.id.level()).or_default();
            level.seconds += seconds;
            level.slowest = level.slowest.max(seconds);
            sizes.insert(tile.id, (tile.pieces.len(), tile.triangles(), tile.bytes()));
            far.take(&tile);
        }
    };
    let all = start.elapsed().as_secs_f64();
    let mut drawn: Vec<_> = walk.pieces.iter().map(|piece| piece.tile).collect();
    drawn.dedup();
    let makes = sizes.len();
    for tile in &drawn {
        let level = levels.entry(tile.level()).or_default();
        let (_, triangles, bytes) = sizes[tile];
        level.tiles += 1;
        level.triangles += triangles;
        level.bytes += bytes;
    }
    for piece in &walk.pieces {
        levels.entry(piece.tile.level()).or_default().pieces += 1;
    }
    for (level, own) in levels.iter().rev() {
        let stored = summary.levels[usize::from(FINEST_LEVEL - level)];
        let made = sizes.keys().filter(|tile| tile.level() == *level).count().max(1);
        println!(
            "  level {level}, {:.0} m: {} tiles of {:.1} MB in the file; drawn {} tiles in {} pieces, {} triangles, {:.1} MB; {:.2} ms a tile, {:.2} ms at most",
            side_of(*level),
            stored.tiles,
            mb(stored.bytes as usize),
            own.tiles,
            own.pieces,
            own.triangles,
            mb(own.bytes),
            own.seconds * 1e3 / made as f64,
            own.slowest * 1e3,
        );
    }
    let start = Instant::now();
    for _ in 0..100 {
        far.walk(camera, &near, &|_, _| true);
    }
    let sum = |pick: &dyn Fn(&Level) -> usize| levels.values().map(pick).sum::<usize>();
    println!(
        "  together {} tiles drawn of {makes} made, {} pieces, {} triangles, {:.1} MB, made in {all:.2} s; a walk takes {:.3} ms",
        sum(&|level| level.tiles),
        walk.pieces.len(),
        sum(&|level| level.triangles),
        mb(sum(&|level| level.bytes)),
        start.elapsed().as_secs_f64() * 10.0,
    );
}
