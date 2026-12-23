# rsz-scenery

Sceneries of MaSzyna as plain data: `.scn` files with the `.scm`, `.inc` and `.ctr` files they include, and timetables.
The crate reads text and gives typed values. It has no behaviour: names stay names, and no model, texture or sound is opened.

- `read` goes through a scenery and hands it to a `Visitor`, part by part.
  - Everything but the shapes comes as an `Entry` in the order of the text. It has its file and line, the use of a template
    (an `.inc` file) and the group it belongs to, and an `Item`: tracks of every kind, wires, power sources, models,
    vehicles, trainsets, sounds, memory cells, event launchers, all 20 types of events, sections, and the settings of the world.
  - Triangles and lines come in chunks: one look, one square of 1 km, at most 65 532 vertices, `f32` positions from an `f64`
    origin. A `Vertex` is `bytemuck::Pod`, so a chunk goes to the graphics card as it is.
  - All places are in the world, with `origin`, `scale` and `rotate` applied as the original applies them to each kind of entry.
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

Large files with nothing but shapes are cut into pieces of about 8 MB which the threads of rayon read, at most 512 MB of
them at a time. Measured on an installation, a release build, 24 threads:

| What | Time |
| --- | --- |
| the headers of all 161 sceneries | 0.05 s |
| `mini.scn` | 0.3 ms |
| `zwierzyniec_sm42.scn`: 18 579 entries, 303 836 triangles | 0.35 s |
| `Galicja_poludnie.scn`: 9.25 GB of text, 714 171 entries, 40 740 608 triangles | 55 s from the disk, 17 to 21 s from the cache of the system |

The last one peaks at 1.07 GB of memory, with the chunks given away. All 161 sceneries were read to their end without their shapes, 417 s one after
another; the ones above and a few more also with them.

## Differences from the original

- A package is taken only if what it stands for is a run of whole include directives. The original compares the text alone.
- The names of the regions in a package, the number inside of each region file and the count of the runs are always checked. A
  package with a part missing is refused as a whole, and never gives a scenery with a hole.
- A vehicle with a word too many (`40 L0 0 enddynamic`) ends at its `enddynamic`. The original takes that word for the
  destination and loses the next vehicle.
- `traintriggered end` closes an event launcher without a complaint.
- Faults the original passes over in silence are reported.
- `velocity` and `overhead` of a track are given as written; what they come to is for the tracks to decide.

## Tests

`cargo test -p rsz-scenery` reads small sceneries written for it, and garbage. The tests on an installation are ignored:

```sh
RSZ_MASZYNA_DIR=... cargo test --release -p rsz-scenery --test installation -- --ignored --nocapture --test-threads 1
RSZ_SCENERY=Galicja_poludnie.scn ... --exact named
```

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
- A binary cache. A hash of the content needs all of the text to be read again, which is most of a cold start, so it would
  help only when keyed by size and time. The vertices are half as large as the text; the renderer packs them further, so
  a cache belongs behind its own format. The chunks are ready to be stored.
- The nodes of the newer C++ versions (`road`, `junction`, `crossing`, `powerline`, `sweep` and so on) come as raw words in
  `Item::Other`. No scenery of the installation has them.
- `config` and `weather` are lists of words.
- The files named by `catenary`, `heightmap_terrain` and `terrain` with an `.sbt` file are named but not read.
- The marks the editor of the original writes are kept as text in `Header::marks`, without a meaning.
- Names which stand twice are left to those who look names up.
- What belongs to drawing isn't done: splitting large triangles, sorting translucent ones, mending texture coordinates.
- A fault inside of a large file of terrain names the file and the nearest file which includes it, not the whole way.
