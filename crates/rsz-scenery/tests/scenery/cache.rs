// SPDX-License-Identifier: MPL-2.0
//! What comes from a cache is what comes from the files.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use proptest::prelude::*;
use rsz_core::glam::DVec3;
use rsz_scenery::cache::{Cache, CacheError, CacheUse};
use rsz_scenery::near::squares_near;
use rsz_scenery::{Item, Options, Scenery, Sources, Summary};
use rsz_text::{Diagnostic, Diagnostics};
use rsz_vfs::{Layer, LayerSource, UserDir, Vfs};
use tempfile::TempDir;

/// One entry of nearly every kind, with names, faults, a template in a file which another includes, and ground in two squares.
const MAIN: &str = "//$n a name
time 10:30 endtime atmo 0 0 0 100 2000 0 0 0 1.5 endatmo sky clouds.t3d endsky
camera 1 2 3 4 5 6 2 endcamera config friction 0.5 endconfig weather clear endweather
lua main.lua heightmap_terrain hill endheightmap_terrain
origin 100 0 5 rotate 0 90 0
include map.scm end
node -1 0 Fork track switch 34.2 1.435 0.25 25.0 20 0 flat vis r 4 x 0.2 0.5 1.1
 0 0 0 0 0 0 0 0 0 0 0 0 30 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 30 0 2 0 300
 event1 leaves velocity 40 isolated part_one trackbed bed skin endtrack
node -1 0 wire traction pole 3000 1000 0.01 cu 12 0 0 5.6 0 30 5.6 0 0 6.6 0 30 6.6 0 0.8 3 1 0.1 vis parallel other endtraction
node -1 0 pole tractionpowersource 1 2 3 3300 0 0.3 4000 1 2 3 end
node -1 0 way road 1 2 3 \"Some Words\" endroad
node 300 0 bell sound 1 2 3 [ a.ogg b.ogg ] endsound
node -1 0 near eventlauncher 1 2 3 50 k -10 leaves other condition c * 1 * traintriggered end
endorigin
catenary wires.txt endcatenary skin copper
isolated part_one fork endisolated area whole part_one endarea
group
event leaves multiple 5 c a else b condition memcompare Text 1 * randomdelay 3 endevent
event a updatevalues 0 c New * 2 condition probability 0.5 endevent
event b putvalues 0 none 1 2 3 SetVelocity 40 -1 endevent
event d copyvalues 0 c e 3 endevent event f texture 0 lamp 1 skin_a c endevent
event g animation 0 lamp rotate arm 0 90 0 20 endevent event h animation 0 lamp clip Wave 2 endevent
event i lights 0 lamp 1 0 endevent event j message 0 none some words endevent
endgroup
FirstInit
trainset first rail 10 40
node -1 0 EP07-1 dynamic pkp\\ep07 EP07-1 ep07 0 headdriver 3 0 enddynamic
endtrainset
trainset empty rail 10 40 endtrainset
node -1 0 loose dynamic pkp\\x skin x track 5 nobody 2 10 coal enddynamic
trainset last rail 20 0
node -1 0 EP07-2 dynamic pkp\\ep07 EP07-2 ep07 0 headdriver 3 0 enddynamic
endtrainset
unexpected words
";
const MAP: &str = "include lamp.inc lamp 3 end include lamp.inc other x end include missing.scm end
node 500 0 none triangles Dir\\grass 0 0 0 0 1 0 0 0 end 0 0 1 0 1 0 0 1 end 1 0 0 0 1 0 1 0 endtri
node -1 0 none triangle_strip sand 0 0 1500 0 1 0 0 0 end 0 0 1501 0 1 0 0 1 end 1 0 1500 0 1 0 1 0 end 1 0 1501 0 1 0 1 1 endtri
node -1 0 none line_loop 255 0 0 2 0 0 0 5 0 0 5 0 5 endline
";
const LAMP: &str = "node 500 0 (p1) model 1 0 2 90 lamp.t3d Skin lights (p2) 0 lightcolors -1 ff0010 endmodel
node -1 0 c memcell 0 0 0 Text * 2 none endmemcell
";

struct Place {
    _temporary: TempDir,
    game: std::path::PathBuf,
    folder: UserDir,
}

impl Place {
    fn new() -> Self {
        let temporary = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let game = temporary.path().join("game");
        fs::create_dir_all(game.join("scenery")).unwrap();
        for (name, text) in [("test.scn", MAIN), ("map.scm", MAP), ("lamp.inc", LAMP)] {
            fs::write(game.join("scenery").join(name), text).unwrap();
        }
        let folder = UserDir::open(&temporary.path().join("cache"), &[&game]).unwrap();
        Self {
            _temporary: temporary,
            game,
            folder,
        }
    }

    fn vfs(&self) -> Vfs {
        let layer = Layer::scan(LayerSource::installation(&self.game)).unwrap();
        Vfs::new(vec![Arc::new(layer)]).unwrap()
    }

    fn file(&self) -> std::path::PathBuf {
        let mut files = self.folder.list("").unwrap();
        assert_eq!(files.len(), 1, "{files:?}");
        self.folder.disk_path(&files.remove(0).name).unwrap()
    }

    /// Reads through the cache.
    fn read(&self, options: &Options) -> (Scenery, Summary, CacheUse, Vec<Diagnostic>) {
        let vfs = self.vfs();
        let (mut scenery, diagnostics) = (Scenery::default(), Diagnostics::default());
        let cache = Cache::new(&self.folder, &vfs);
        let read = cache.read(
            &Sources::of_vfs(&vfs),
            "test.scn",
            options,
            &diagnostics,
            &mut scenery,
        );
        let (summary, how) = read.unwrap();
        (sorted(scenery), summary, how, diagnostics.list())
    }

    /// Reads from the files.
    fn read_files(&self, options: &Options) -> (Scenery, Vec<Diagnostic>) {
        let diagnostics = Diagnostics::default();
        let vfs = self.vfs();
        let scenery = Scenery::read_from(&Sources::of_vfs(&vfs), "test.scn", options, &diagnostics);
        (sorted(scenery.unwrap()), diagnostics.list())
    }

    fn set_time(&self, name: &str, seconds: u64) {
        let file = fs::File::options()
            .write(true)
            .open(self.game.join("scenery").join(name))
            .unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }
}

fn sorted(mut scenery: Scenery) -> Scenery {
    scenery
        .triangles
        .sort_by_key(|chunk| (chunk.at.line, chunk.origin.z as i64));
    scenery
        .lines
        .sort_by_key(|chunk| (chunk.at.line, chunk.origin.z as i64));
    scenery
}

fn text_of(faults: &[Diagnostic]) -> Vec<String> {
    let mut texts: Vec<String> = faults
        .iter()
        .map(|fault| format!("{fault} {:?} {:?}", fault.phrase, fault.included_from))
        .collect();
    texts.sort();
    texts
}

#[test]
fn the_second_reading_gives_the_same() {
    let place = Place::new();
    let options = Options::default();
    let (plain, plain_faults) = place.read_files(&options);
    let kinds: std::collections::BTreeSet<&str> =
        plain.entries.iter().map(|entry| entry.item.kind()).collect();
    assert_eq!(kinds.len(), 24, "{kinds:?}");
    assert!(plain_faults.len() >= 4, "{plain_faults:#?}");
    for expected in [CacheUse::Made, CacheUse::Current, CacheUse::Current] {
        let (scenery, summary, how, faults) = place.read(&options);
        assert_eq!(how, expected);
        assert_eq!(scenery.entries, plain.entries);
        assert_eq!(scenery.triangles, plain.triangles);
        assert_eq!(scenery.lines, plain.lines);
        assert_eq!(text_of(&faults), text_of(&plain_faults));
        assert_eq!(summary.entries, plain.entries.len() as u64);
        assert_eq!((summary.triangles, summary.lines), (3, 3));
    }
    // another wish has another cache
    let without = Options {
        overhead_line: false,
        ..Options::default()
    };
    let (scenery, _, how, _) = place.read(&without);
    assert_eq!(how, CacheUse::Made);
    assert_eq!(scenery.entries, place.read_files(&without).0.entries);
    assert_eq!(place.folder.list("").unwrap().len(), 2);
    let vfs = place.vfs();
    let cache = Cache::new(&place.folder, &vfs);
    assert_eq!((cache.tidy(1 << 30).unwrap(), cache.tidy(0).unwrap()), (0, 2));
    assert!(place.folder.list("").unwrap().is_empty());
}

#[test]
fn what_is_left_of_an_unfinished_cache_is_removed() {
    let place = Place::new();
    place.read(&Options::default());
    let write = |name: &str, minutes: u64| {
        let path = place.folder.disk_path(name).unwrap();
        fs::write(&path, "part of a cache").unwrap();
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(60 * minutes))
            .unwrap();
    };
    write("test-0123456789abcdef.scenery.0.tmp", 90);
    write("test-0123456789abcdef.scenery.12.tmp", 90);
    // one being written, and what isn't of these caches
    let others = [
        ("test-0123456789abcdef.scenery.1.tmp", 1),
        ("test.txt.0.tmp", 90),
        ("test.scenery.x.tmp", 90),
        ("notes.tmp", 90),
    ];
    for (name, minutes) in others {
        write(name, minutes);
    }
    let vfs = place.vfs();
    assert_eq!(Cache::new(&place.folder, &vfs).tidy(1 << 30).unwrap(), 2);
    let left: Vec<_> = place
        .folder
        .list("")
        .unwrap()
        .into_iter()
        .map(|file| file.name)
        .collect();
    assert_eq!(left.len(), 1 + others.len(), "{left:?}");
    assert!(
        others
            .iter()
            .all(|(name, _)| left.iter().any(|left| left == name)),
        "{left:?}"
    );
}

#[test]
fn names_are_shared_again() {
    let place = Place::new();
    place.read(&Options::default());
    let (scenery, ..) = place.read(&Options::default());
    let skins = scenery.entries.iter().filter_map(|entry| match &entry.item {
        Item::Model(model) => model.skin.clone(),
        _ => None,
    });
    let skins: Vec<_> = skins.collect();
    assert_eq!(skins.len(), 2);
    assert!(Arc::ptr_eq(&skins[0], &skins[1]));
}

#[test]
fn a_change_of_the_files_makes_it_anew() {
    let place = Place::new();
    let options = Options::default();
    let how = || place.read(&options).2;
    let write = |name: &str, text: &str| fs::write(place.game.join("scenery").join(name), text).unwrap();
    assert_eq!((how(), how()), (CacheUse::Made, CacheUse::Current));
    // another time alone is nothing, once the content was compared
    place.set_time("lamp.inc", 1_000_000);
    assert_eq!(how(), CacheUse::Current);
    // the same size with another content
    write("lamp.inc", &LAMP.replace("lamp.t3d", "mast.t3d"));
    place.set_time("lamp.inc", 2_000_000);
    assert_eq!((how(), how()), (CacheUse::Made, CacheUse::Current));
    write("map.scm", &format!("{MAP} // more"));
    assert_eq!((how(), how()), (CacheUse::Made, CacheUse::Current));
    // a file which was missing is there now, and then gone again
    write("missing.scm", "node -1 0 new memcell 0 0 0 x 0 0 none endmemcell");
    assert_eq!((how(), how()), (CacheUse::Made, CacheUse::Current));
    fs::remove_file(place.game.join("scenery/missing.scm")).unwrap();
    assert_eq!((how(), how()), (CacheUse::Made, CacheUse::Current));
    let vfs = place.vfs();
    write("map.scm", MAP);
    let cache = Cache::new(&place.folder, &vfs);
    let old = cache.open(&Sources::of_vfs(&vfs), "test.scn", &options);
    assert!(matches!(old, Err(CacheError::Old(file)) if file == "scenery/map.scm"));
}

#[test]
fn changed_trainsets_are_put_in_their_places() {
    let place = Place::new();
    let lines: Vec<u32> = MAIN
        .lines()
        .enumerate()
        .filter(|(_, line)| line.starts_with("trainset"))
        .map(|(index, _)| index as u32 + 1)
        .collect();
    let vehicle = |name: &str| format!("node -1 0 {name} dynamic a b c 0 headdriver 3 0 enddynamic");
    let of = |changes: &[(usize, String)]| Options {
        trainsets: changes
            .iter()
            .map(|(index, text)| (lines[*index], text.clone()))
            .collect(),
        ..Options::default()
    };
    let two = format!(
        "trainset x y 1 q\n{} endtrainset trainset z y 5 0 {} endtrainset",
        vehicle("one"),
        vehicle("two")
    );
    let first = of(&[
        (0, two),
        (1, format!("trainset n y 1 0 {} endtrainset", vehicle("new"))),
    ]);
    let gone = of(&[(2, String::new())]);
    // the first time as the cache is made, the second time from it
    for options in [&first, &first, &gone] {
        let (plain, plain_faults) = place.read_files(options);
        let (scenery, summary, _, faults) = place.read(options);
        assert_eq!(scenery.entries, plain.entries);
        assert_eq!(scenery.triangles, plain.triangles);
        assert_eq!(text_of(&faults), text_of(&plain_faults));
        assert_eq!(summary.entries, plain.entries.len() as u64);
    }
    assert_eq!(place.read(&Options::default()).2, CacheUse::Current);
    place.file();
}

#[test]
fn the_ground_near_a_place() {
    let place = Place::new();
    let vfs = place.vfs();
    let cache = Cache::new(&place.folder, &vfs);
    let (sources, options, diagnostics) = (Sources::of_vfs(&vfs), Options::default(), Diagnostics::default());
    assert!(matches!(
        cache.open(&sources, "test.scn", &options),
        Err(CacheError::None)
    ));
    let stored = cache.make(&sources, "test.scn", &options, &diagnostics).unwrap();
    assert!(!diagnostics.is_empty());
    let squares: Vec<_> = stored
        .squares()
        .map(|(square, size)| (square, size > 0))
        .collect();
    // the ground is turned: what was to the north is to the west
    assert_eq!(squares, [((0, -1), true), ((0, 0), true), ((1, 0), true)]);
    let near = squares_near(DVec3::new(1500.0, 0.0, 500.0), 100.0);
    assert_eq!(near, [(1, 0)]);
    let shapes = stored.read_square(near[0]).unwrap();
    assert_eq!(shapes.triangles.len(), 1);
    assert_eq!(shapes.triangles[0].surface.material.as_deref(), Some("sand"));
    assert!(stored.read_square((9, 9)).unwrap().triangles.is_empty());
    let (plain, _) = place.read_files(&options);
    let all = stored
        .squares()
        .map(|(square, _)| stored.read_square(square).unwrap());
    let count: usize = all
        .map(|shapes| shapes.triangles.len() + shapes.lines.len())
        .sum();
    assert_eq!(count, plain.triangles.len() + plain.lines.len());
    let missing = cache.make(&sources, "none.scn", &options, &diagnostics);
    assert!(matches!(missing, Err(CacheError::Scenery(_))));
    place.file();
}

fn harmless(place: &Place, vfs: &Vfs, file: &Path, content: &[u8], plain: &Scenery) {
    fs::write(file, content).unwrap();
    let cache = Cache::new(&place.folder, vfs);
    let Ok(stored) = cache.open(&Sources::of_vfs(vfs), "test.scn", &Options::default()) else {
        return;
    };
    let mut entries = Vec::new();
    if stored.entries(&mut |entry| entries.push(entry)).is_ok() {
        assert_eq!(entries, plain.entries);
    }
    for square in stored.squares().map(|(square, _)| square).collect::<Vec<_>>() {
        let _ = stored.read_square(square);
    }
}

#[test]
fn a_damaged_cache_does_no_harm() {
    let place = Place::new();
    let plain = place.read(&Options::default()).0;
    let vfs = place.vfs();
    let file = place.file();
    let whole = fs::read(&file).unwrap();
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(400));
    let damage = (0..whole.len(), any::<u8>(), prop::option::of(0..whole.len()));
    runner
        .run(&damage, |(at, value, length)| {
            let mut content = whole.clone();
            content[at] = value;
            content.truncate(length.unwrap_or(whole.len()));
            harmless(&place, &vfs, &file, &content, &plain);
            Ok(())
        })
        .unwrap();
    // and it is made anew
    fs::write(&file, &whole[..whole.len() - 3]).unwrap();
    assert_eq!(place.read(&Options::default()).2, CacheUse::Made);
    let mut content = fs::read(&file).unwrap();
    // in the entries, which only a look at all of it tells
    content[100] ^= 1;
    fs::write(&file, content).unwrap();
    let (scenery, _, how, _) = place.read(&Options::default());
    assert_eq!((how, scenery.entries), (CacheUse::Made, plain.entries));
}
