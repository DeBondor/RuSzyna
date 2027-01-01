# rsz-scenery

Sceneries of MaSzyna as plain data: `.scn` files with the `.scm`, `.inc` and `.ctr` files they include, and timetables.
The crate reads text and gives typed values. It has no behaviour: names stay names, and no model, texture or sound is opened.

- `read` goes through a scenery and hands it to a `Visitor`, part by part.
  - Everything but the shapes comes as an `Entry` in the order of the text. It has its file and line, all the include directives
    which led there (`from`), the use of a template (an `.inc` file) and the group it belongs to, and an `Item`: tracks of every kind, wires, power sources, models,
    vehicles, trainsets, sounds, memory cells, event launchers, all 20 types of events, sections, and the settings of the world.
  - Triangles and lines come in chunks: one look, one square of 1 km, at most 65 532 vertices, `f32` positions from an `f64`
    origin. A `Vertex` is `bytemuck::Pod`, so a chunk goes to the graphics card as it is. A triangle belongs to the square of its middle; one
    which reaches out of it by more than 200 m (`OVERHANG`) is cut along the squares, as in the original.
  - All places are in the world, with `origin`, `scale` and `rotate` applied as the original applies them to each kind of entry.
- `read_from` does the same with all `Sources` there are, and is the one for a game: `Sources::of_vfs(&vfs)`. Large files are read
  in parts of 4 MB, ground in the binary files of the original where its text is gone, and packages where they are up to date.
- `cache::Cache` keeps what was read in a folder of the caller's: the second start takes a tenth of the time or less, and the
  ground can be read square by square, only what is near a place (`near`).
- `heightmap::Heightmap` is ground as a grid of heights (`terrain/<name>/`): materials, holes, meshes with levels of detail, the
  height at a point.
- `far::FarTerrain` draws the ground from where it is no longer drawn from near up to the horizon, of the `heights` made of a scenery;
  `far::FarCache` keeps those in a folder of the player. Off unless asked for.
- `planet::SceneryPlacement` says where a scenery lies on a globe, and `planet::Body` which way is up there.
- `ground::Region` and `ground::TerrainFile` read the binary files of the original, `.sbt` and `.btf`, on their own.
- `config::Config` has the settings a scenery changes as typed values, `weather_entries` those of its weather, `LampState` what the
  lights of a model do, and `powerline` the power lines beside the railway.
- `Scenery::read` keeps all of it in memory, for small sceneries, tools and tests.
- `read_header` reads what a launcher shows: the `//$` comments, the trainsets with their vehicles, the time and the weather.
  It takes one file and opens no other.
- `timetable::Timetable` reads a timetable by its name, from `.json` or `.txt`.
- `read_packaged` and `Scenery::read_packaged` do the same as `read`, but take the maps of a scenery from the world packages
  (`.eu07`) of the development version of the original where there are any.
- `ScenarioIndex` has what a launcher shows of a scenario, from one small file or from the texts, without reading a map.

Faults of the content go to `rsz_text::Diagnostics` with the file, the line and what was expected. They never stop the
reading: a broken value becomes its default, as in the original.

```rust
use rsz_scenery::{Item, Options, Scenery};

let diagnostics = rsz_text::Diagnostics::default();
let scenery = Scenery::read(&files, "td.scn", &Options::default(), &diagnostics)?;
for track in scenery.items(|item| match item { Item::Track(track) => Some(track), _ => None }) {
    println!("{:?} {}", track.node.name, track.paths.len());
}

let header = rsz_scenery::read_header(&bytes, "td.scn", &diagnostics);
println!("{} has {} trains", header.title_or("td.scn"), header.trainsets.len());
```

`Options` can leave out the overhead line, the shapes and the trackbeds of switches, change trainsets by the line they begin
in (what the player set in the launcher), and keep the reading on one thread.

## Ground in files of its own

`terrain <file> endterrain` names a text of triangles (`.txtf`), or a binary file with all shapes of a scenery (`.sbt`). The first is read
like any include; where it is gone, the `.btf` the original made of it is taken. What becomes of an `.sbt` is up to
`Options::binary_ground`: it is read where a text of the ground (`_ter.scm`) is missing, never, or as the original does. The original
leaves the shapes in the text out once it has taken such a file, and takes none after the first shape in the text.

`heightmap_terrain <name>` comes as `Item::HeightMap`, and the caller opens it:

```rust
let map = Heightmap::open(&vfs, &vfs, &vfs, &name, &diagnostics);      // reads the lists of the packs, not the ground
for key in map.tiles_near(DVec2::new(x, z), 3_000.0) {
    let tile = map.read(key)?;                                         // on any thread: 250 x 250 m, about 1 ms
    let stride = wanted_stride(&tile, distance, 120.0, now);           // every how many-th point is drawn
    let mesh = map.mesh(&tile, stride);                                // with skirts, lit along its edges as its neighbours
}
let ground = map.height(DVec2::new(x, z));                             // None in a hole; keeps the squares read last
let floor = map.triangles(low, high);                                  // to walk on
```

The weights of the materials (`Tile::paint`), the grass, waters and pieces with a surface of their own (`patch_triangles`,
`water_triangles`) are for the renderer. The heights in the packs have the tracks and the roads cut in; `carve` cuts others.

## Memory, a cache, and only what is near

Whoever draws gets the chunks in `Visitor::triangles` while the reading goes on, and can pack them or send them to the graphics card at
once; the whole ground never lies in memory. With a cache not even that is needed:

```rust
let cache = Cache::new(&folder, &vfs);                                 // `folder` is an rsz_vfs::UserDir, never the installation
let stored = cache.make(&Sources::of_vfs(&vfs), "l053.scn", &Options::default(), &diagnostics)?;
stored.entries(&mut |entry| entries.push(entry))?;
for square in squares_near(place, 3_000.0) {
    draw(stored.read_square(square)?);                                 // on any thread
}
```

`StoredScenery::lines` has the lines and `surfaces` the looks of all triangles without reading any. `Cache::read` takes a `Visitor` as `read_from` does, and `Cache::tidy` removes the oldest caches over a size and what was left unfinished more than an hour ago. `near::squares_ahead` puts the squares
a train comes to in order, along a route the caller has. A cache is good while every file it was made from has its size and its
time; where only the time is another, the content is compared by its hash. Files which were looked for and not found, and the
folders of packages, count too. Trainsets changed in a launcher don't make another cache.

**Raise `VERSION` in `src/cache/mod.rs`** when the reader makes something else of a text than before.

Measured with 24 threads on a machine busy with other work, one after another, the heap counted by the allocator. "Before" is the state of
23 December 2026, 05:40. "Given away" keeps only the entries.

| | `lk197_osobowy` | `galicja_96` | `calkowo_v2_cementa` | `Galicja_poludnie` |
| --- | --- | --- | --- | --- |
| text, triangles | 0.9 GB, 5.6 M | 7.3 M | 9.2 M | 9.25 GB, 40.7 M |
| given away, before: result, peak | 10, 702 MB | 107, 769 MB | 69, 291 MB | 386, 1280 MB |
| given away, now: result, peak | 11, 251 MB | 109, 251 MB | 71, 206 MB | 395, 667 MB |
| all kept, before: result, peak | 736, 1128 MB | 1052, 1391 MB | 1295, 1299 MB | stopped at 3202 MB for want of memory |
| all kept, now: result, peak | 521, 603 MB | 778, 823 MB | 924, 962 MB | 4153, 4255 MB |
| from the files | 4 to 5 s | 3 to 10 s | 15 to 23 s | 32 to 50 s |
| making the cache on the way: time, peak | 5.1 s, 302 MB | 6.0 s, 312 MB | 21.4 s, 255 MB | 38.5 s, 743 MB |
| **from the cache** | **0.4 s** | **1.2 s** | **0.9 s** | **3.9 s** |
| the cache on the disk | 87 MB | 160 MB | 75 MB | 896 MB |
| 26 December, nothing else running: from the files | 3.4 to 4.1 s | 3.5 to 7.2 s | 9.6 to 12.6 s | 21.5 to 41.1 s |
| the same: from the cache | 0.3 s | 0.6 s | 0.4 s | 2.3 s |
| 2 km around the fullest square, opening included | 0.1 s | 0.1 s | 0.1 s | 0.1 s |

What was held twice: files of up to 400 MB as a whole while their last piece was read, and lists of vertices with half of their
memory unused. The 20 GB a test once took weren't found again; nothing here comes near them.

```sh
RSZ_SCENERY=Galicja_poludnie.scn cargo test --release -p rsz-scenery --test memory -- --ignored --nocapture --test-threads 1
```

## Ground to the horizon

`FarCache::prepare` makes the heights of a scenery the first time, on the threads of rayon, and opens a file later. They are made of the shapes in files of
terrain (`_ter.scm`, `.txtf`) and of a terrain of heights, as in the original: shapes in other files may be buildings, so a scenery with its ground
in an `.inc` has no far terrain. There are seven levels, from tiles of 1024 m to tiles of 65 km. Scenarios of one map share a file, and
the oldest go when all of them take more than `FarSettings::most_kept`.

`FarTerrain::walk` says what is drawn from a place, with the squares left out which are drawn from near, `plan` gives what is to be made as
tasks for any thread, `take` takes the result, and `let_go` tells which meshes aren't needed any more. The example is at the top of
`src/far/mod.rs`. Gaps between tiles of different levels, and to the near ground, are hidden by skirts.

Measured with a debug build of the tests on a machine that was busy with other builds, so the times are upper bounds; a cache folder of
its own for each scenery. Drawn is what a camera 3 m over the middle of the ground needs in all directions, less the squares within 2.5 km:

| Scenery | Ground | Made in | Peak memory | File | Opened in | Drawn | Triangles | Meshes |
|---|---|---|---|---|---|---|---|---|
| `braniewo_szeroki.scn` | 19639 km2 | 40.8 s | 379 MB | 169.5 MB | 8 ms | 232 tiles | 2 293 888 | 66.2 MB |
| `calkowo_v2_cementa.scn` | 304 km2 | 10.5 s | 98 MB | 13.5 MB | 8 ms | 50 tiles | 223 148 | 13.2 MB |
| `lk197_osobowy.scn` | 4 km2 | 6.7 s | 37 MB | 0.1 MB | 3 ms | none, all is near | 0 | 0 |
| Testowo, its ground renamed to `teren_ter.scm` | 2 km2 | 0.2 s | 23 MB | 0.3 MB | 2 ms | none, all is near | 0 | 0 |
| Testowo as it is (ground in `teren.inc`) | none | 0.1 s | | | | | | |

One tile takes 2 to 9 ms on average where tiles are drawn, 15 ms at most; a walk 0.18 ms at most.

```sh
RSZ_SCENERY=l053.scn cargo test -p rsz-scenery --test far -- --ignored --nocapture
```

## On a globe

`SceneryPlacement::new(body, georeference_of(&header))` puts the zero of a scenery where its `//$g` line says, or in the middle of Poland. The
distance and the direction from the zero are kept, and so are heights and slopes. `place`, `frame` and `locate` go between the plane of the
scenery and the world of the globe, `place_chunk` puts a chunk of triangles there with 4 cm of error at most. The simulation stays on the
plane; `rsz-sim` has the rest in `planet`.

## World packages

The development version of the original can keep the maps of a scenery as packages, `scenery/source/**/*.<tag>.eu07/`, cut by
regions, as text or packed, and can leave the text files out. `read_packaged` gives the same entries and the same shapes as `read`
does from the files; only the files and lines they say they are from are others. For a scenery without packages it costs a look
at a few folders, so a game can always call it.

```rust
use rsz_scenery::world::{Packages, StoredFiles, When, stored_scenarios};
use rsz_scenery::{ScenarioIndex, Scenery};

// `vfs` is an `rsz_vfs::Vfs`, or anything which is both `rsz_text::Files` and `world::Listing`
let packages = Packages { listing: &vfs, when: When::Current };
let scenery = Scenery::read_packaged(&vfs, "l053.scn", &Options::default(), &packages, &diagnostics)?;

// a launcher: the scenarios whose files are there are listed as ever, these are the others
for name in stored_scenarios(&vfs) {
    let index = match ScenarioIndex::read(&vfs, &name)? {
        Some(index) => index,                                                        // one small file
        None => ScenarioIndex::make(&StoredFiles::new(&vfs), &name, &diagnostics)?,  // the scenario and what it includes
    };
    println!("{} has {} trains", index.header(&diagnostics).title_or(&name), index.trainsets.len());
}
```

- **When a package is read.** A package stands for a run of includes in the scenario, whose text it has. With `When::Current` it is
  read where that text is the same, the rotation, the origin and the scale there are those it was made with, and the files of the
  map haven't changed; or where they are gone. With `When::Gone` only the latter. Otherwise the files are read, and the diagnostics
  say why: a remark if the package is only out of date, an error if it is broken.
- **Speed.** Long stretches of shapes in a package are read by many threads, as the large files of terrain are. A stretch with a broken
  node in it, one with a word too few, is left to the one reader, for only the reading tells what it takes along.
- **What is gone.** `StoredFiles` opens the files, templates and scenarios which are only kept beside the packages. `read_packaged`
  has it built in; `read_header` and the timetables can be given it.
- **For tools**, `world::Package`, `world::Header` and `world::Template` read the files one by one, versions 3 to 6.
- The `.eu07` files which lie beside the `.scn` files of today's installations are caches of the original, not packages. They are
  never opened.

## Speed

Large files with nothing but shapes are cut into pieces of 4 MB which the threads of rayon read, at most 128 MB of them at a time.
Measured on an installation, a release build, 24 threads:

| What | Time |
| --- | --- |
| the headers of all 161 sceneries | 0.05 s |
| `mini.scn` | 0.3 ms |
| `zwierzyniec_sm42.scn`: 18 579 entries, 303 836 triangles | 0.35 s |
| all 161 sceneries without their shapes, in four parts side by side | 122 to 153 s each |

The triangles of a template (an `.inc` file) are read once for each choice of the parameters in them, from its second use on
(`src/load/templates.rs`), and placed at the others. What comes out is the same to the bit. Who can draw one shape in many places takes
them with `Visitor::placed` instead of as triangles; a cache keeps triangles only.
`calkowo_v2_cementa.scn`, with nearly all its triangles in such shapes, takes 6.5 s instead of 26 to 32 s, and 156 MB instead of 924 MB for who
keeps all of it with `placed` (31 December 2026). Sceneries without much grass take as long as before.

## Differences from the original

- A package is taken only if what it stands for is a run of whole include directives. The original compares the text alone.
- The names of the regions in a package, the number inside of each region file and the count of the runs are always checked. A
  package with a part missing is refused as a whole, and never gives a scenery with a hole.
- A vehicle with a word too many (`40 L0 0 enddynamic`) ends at its `enddynamic`. The original takes that word for the
  destination and loses the next vehicle.
- `traintriggered end` closes an event launcher without a complaint.
- Faults the original passes over in silence are reported.
- The word `none` in the place of a number (what a missing parameter reads as) and a `*` in a memory cell are 0, as in the
  original, and only a remark. Other words in the place of a number are 0 with a warning.
- A scenery may set only the keys of `config::ALLOWED` and `config::RULES`. The original lets it set all but the dangerous ones.
- The text of the ground comes before an `.sbt` file; the original does it the other way round. The `.sbt` files which the original keeps beside
  the scenarios (26 of the 27 there are) are its caches, and aren't read by themselves.
- A broken value in `terrain.yaml` keeps its default; the original drops the whole description. Anchors in it are refused.
- `velocity` and `overhead` of a track are given as written; what they come to is for the tracks to decide.
- As the newer MaSzyna has it, and its older versions don't: the name of a track before an `@` keeps its last letter (#1366); a command of
  an event is turned and scaled with its include (eu07/maszyna#599); nodes outside the region are told of (#1193, `load/lost.rs`); water of a
  terrain of heights may have levels of its own (#1476, `WaterBody::levels`); a switch keeps the joint distance of its entry; a signal may be
  written as a statement, `node ... signal ... endsignal` (`signal::Signal`), and one with a fault is left out as a whole.

## Tests

`cargo test -p rsz-scenery` reads small sceneries written for it, and garbage. The tests on an installation are ignored:

```sh
RSZ_MASZYNA_DIR=... cargo test --release -p rsz-scenery --test installation -- --ignored --nocapture --test-threads 1
RSZ_SCENERY=Galicja_poludnie.scn ... --exact named
```

The ground formats and the cache have tests of their own, `binary_ground`, `heightmap` and `memory`, run the same way.

- **`.sbt` against the texts.** Of each file the area by material and its middle were compared with what the texts give, for these
  don't change when triangles are cut otherwise. 26 files lie beside the scenarios and one is named by a scenery. Every one but two is
  read to its end; those two are of the first version, which the original refuses as well. Only some can be compared, for nothing
  says from which state of the texts a file was made:

  | Files | Materials the same | What differs |
  | --- | --- | --- |
  | `td` | all | nothing |
  | `lk197`, 2 | 77 of 78 | 9 m2 of a switch's trackbed |
  | `calkowo_v2`, 6 | 100 of 103, 106 of 109 | three trackbeds of switches, which the original can leave out by a setting |
  | `calkowo_lotos`, `_sn61`, `_wycieczka` | 163 or 170, 14 others | bushes: the texts have up to a fifth more of a kind. **Not explained** |
  | `lk2`, 2 | 3 of 48 | the whole area is the same to 2 in 10 million, but under other names; probably those of missing materials |
  | `zwierzyniec`, `linia_107`, `baltyk` (4), `wrzosy` (4) | 8 to 67 | much; the files are probably older than the installed texts |

  `l107_teren.sbt`, the one a scenery names, gives 4608.496 km2 when read as the original does, as the texts do.
- **Heights.** Both installed terrains, 9151 squares, are read without a fault in 0.6 s. The weights of the paint add up everywhere, and of
  8844 pairs of neighbours 85 are more than 2 cm apart at the middle of their edge. Neither has holes, grass, waters or corridors: those are
  tested with files written here.
- The corridors and the cutting of outlines into triangles give the hashes of the C++ tests to the bit.

There are no packages to test with, so the tests write their own, and MaSzyna's code judges both sides. `tests/cpp/build.sh` builds
`world.exe` of the files of `world/` and `utilities/` it takes as they are in `RSZ_CPP_DIR`. Nothing of it is needed for the
other tests.

```sh
sh crates/rsz-scenery/tests/cpp/build.sh      # says where the program is
RSZ_SCENERY_REFERENCE=.../world.exe cargo test --release -p rsz-scenery --test world -- --include-ignored --nocapture
```

| What | Result |
| --- | --- |
| a small scenery with everything packages mind, packed by MaSzyna's code as text and binary | read here as from the files, 16 ways each |
| packages written here in versions 3 to 6 | MaSzyna's code reads the same statements |
| the index MaSzyna's code makes | the same as `ScenarioIndex::make` gives |
| 6000 damaged files of all kinds | 2261 can still be read, and both sides agree on all of them but one, which ends the original for want of memory |
| `zwierzyniec_sm42.scn`, `calkowo_osobowy.scn`, `braniewo_szeroki.scn` packed by MaSzyna's code: text, binary, and binary with the files gone | the same entries (18 579, 20 949 and 240 759), shapes and trainsets |

`RSZ_SCENERY` names other sceneries for the last one. MaSzyna's code takes several times the size of the text in memory to pack
one, so the largest are out of reach on a busy machine: `lk197_osobowy.scn` (0.9 GB of text) was compared in the text form only.

A package takes longer than the files: `braniewo_szeroki.scn`, nearly all models, took 0.4 s instead of 0.3 s. Of 386 MB of real
terrain in one package many threads made 18 s out of 43 s, on a machine busy with other work.

## Missing

- Making, changing and saving packages (`world/worldsourcepatch.cpp`, `world/worldsourceeditor.cpp`): that is done in MaSzyna.
- The nodes of the newer C++ versions (`road`, `junction`, `crossing`, `sweep` and so on) come as raw words in `Item::Other`; `rsz-track`
  reads those of roads and of the newer overhead line, `powerline` here those of power lines. No scenery of the installation has them.
  `sweep` has no reader anywhere yet.
- `Item::Signal` is only read: its memory cell, its events and its lamps are for `rsz-events` to make.
- What the poles of power lines look like (`data/powerline_catalog.txt`) and the files named by `catenary` are read by `rsz-track`
  (`power_lines`, `catenary::Plans`).
- Of the terrain of heights: changing and saving it.
- Far terrain is made of the text of a scenery, not of its world packages, nor of an `.sbt`: that one doesn't say which shapes were in
  files of terrain, in the original neither.
- A scenery written in the coordinates of a globe instead of a plane (`world.planet.ecef`). None is known.
- The shapes of templates kept once in a cache too (the file of `scene/prefabblocks.cpp`), and drawing them from one copy: nobody answers
  `Visitor::placed` yet.
- The route a train takes, for `near::squares_ahead`: that needs the tracks.
- The original also reads `.sbt` files as a cache of its own and terrain models as shapes. Models of terrain stay models here.
- The marks the editor of the original writes are kept as text in `Header::marks`, without a meaning.
- Names which stand twice are left to those who look names up.
- What belongs to drawing isn't done: splitting large triangles, sorting translucent ones, mending texture coordinates.
