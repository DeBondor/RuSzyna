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

## Missing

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
