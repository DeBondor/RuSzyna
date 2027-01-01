# look: the track in 3D

Works out what the track looks like from close up, as meshes and places of shapes which a renderer takes as plain data. Rails with their
profile, blades, frogs, wing and check rails, movable noses, crossings at any angle, sleepers and timbers with fastenings, joints, buffer
stops and the ballast. Every shape and picture is worked out in code, but for those a scenery names files for, which the caller finds
(`Sources`). It reads no files itself and takes no part in the simulation. Ported from
`RailCrossings.cpp`, `RailPlan.cpp`, `RailCarve.cpp`, `RailLayer.cpp`, the lofts of `Segment.cpp`, `SleeperPaths.cpp`,
`SleeperFeatures.cpp`, `SleeperLines.cpp`, `SleeperLayout.cpp`, `SleeperFastenings.cpp`, `SleeperModels.cpp`, `RailProfile.cpp` and `TrackBlend.cpp` of MaSzyna.

```rust
let look = Look::new(&network, &entries, &|texture| info_of(texture), Options::default());
let mut stream = Stream::new(Ranges::default(), 512 << 20);          // how far each level goes, and bytes

let plan = stream.plan(&look, camera);                                // now and then
for (chunk, level) in plan.build {                                    // the nearest first, on any thread
    let built = look.build(chunk, level);
    stream.built(chunk, level, built.bytes());
}
plan.drop.into_iter().for_each(|chunk| stream.dropped(chunk));

let blades = look.moving(switch, &network.blades(switch), level, built.origin);   // again while the blades move
let changed = look.refresh(&network, &[track]);                       // after Effect::Moved, then stream.outdated(&changed)
```

A built `Chunk` has an origin in the world, from which everything in it is measured, and

- `batches`: triangles by `Surface` (steel, paint). `Surface::picture` gives the colours and the gloss of each surface;
- `ballast`: triangles with the texture the scenery names. Where a track passes into the next one, `passing` tells for each corner how far
  it is from the ends, and `passing_weights` how much of which texture that makes, best worked out for each pixel;
- `places`: where each `Shape` is, to be drawn as instances of `Shape::mesh`;
- `models`: where the shapes of the models of sleepers and timbers are which the scenery names, in the same way; `Look::model_shapes` gives them all
  beforehand;
- `switches`: whose blades are to be got with `Look::moving`.

`Look` is a copy, `Send` and `Sync`: the simulation may change its `Network` while chunks are built. What several chunks need (crossings,
planed heads, timbers) is worked out once, by whoever needs it first.

## What it does

- **Rails** by their measures: 60E1, 49E1, R65 and a light one, by the name of the profile in the scenery, or one for all
  (`Options::rails`). `Look::with_sources` asks for `models/tory/railprofile_<name>.txt`, for tracks without a name for `default`, and lays the rail of
  the file, grooved ones too; where it is one of those made here within 3 mm, that one, for its edges are rounder.
- **Wear** (`Wear`): how bright the wheels keep the head and how rusty the rest is, for all tracks or by the names of the textures and the
  quality of the track. It goes over from track to track within `wear_passing` metres. It is no material of its own: `u` of the steel goes from
  rust over dark steel to bright steel, so one material does for all rails. At crossings the wheels of the busier track leave their band.
- **Crossings**: rails are found crossing by their gauge lines, whatever the scenery calls them, cut, and planed off each other.
  Below 20 degrees there are noses with wing rails, check rails opposite, knuckles and points in the middle. Up to 45 degrees guard rails
  around the square are added, and above that the rails are mitred at the corners.
- **Switches**: each blade has tables of its width, its height and its bend, worked out of the two curves, up to the heel, which lies where
  the open blade leaves room for the wheels. The parts of a double slip end their blades before the diamond. `movablenose` gives a nose which moves.
- **Sleepers and timbers**: concrete or wood by the name of the ballast (`tpb...`, `tpd...`). Timbers lie under all rails they can carry, turn
  to the bisector of frogs and crossings, and are parted where tracks go apart. None lies over another one. A track with `sleepermodel` has
  its model whole, with its origin at the top of the rails moved up as the scenery says, and the ballast moved by its last number. One with
  `timbermodel` has timbers put together of the parts `begin`, `main` and `end` of that model, or the whole of it stretched, with the
  fastenings `plate`, `chair`, `check` and `slide` if it has them; timbers of tracks beside take the model most of theirs lie near.
  Where such a model isn't found, and for tracks which name none, the beams are those made here.
- **Fastenings**: plates, clips for concrete and for wood, slide plates and braces under blades, chairs of check rails.
- **Joints** run on through joined tracks: a welded track (`cwr`) has none, nor have rails cut for a crossing. The gap between two rails is as wide as
  the heat of them (`Look::set_rail_temperature`) leaves it, with fishplates and four bolts at each side, also where there are no beams.
- **Ballast** of two heights or widths: where such tracks meet, each goes half of the way to the other in a ramp, so nothing is open between them.
- **Buffer stops** by `bufferstop1` and `bufferstop2`, by their kind and height.
- **Uneven and buckled track** moves the rails, the ballast and the beams.

| Level | Rails | Beams | Fastenings, joints | Crossings |
| --- | --- | --- | --- | --- |
| `Near` | 29 points of the profile, 2 mm off a curve at most | bevelled | yes | whole |
| `Middle` | 14 points, 1 cm | boxes | no | without the blocks between the rails |
| `Far` | 8 points, 5 cm | none | no | rails run through |

## Classic sceneries

`Options::crossings` is `Everywhere` by default: the switches of classic sceneries get frogs too, though none is marked with `frogs`. Who takes
this look has to leave out three things, or they are there twice: the rails and the ballast of `mesh::Mesher`, the sleepers of
`Mesher::sleepers`, and the models of frogs, check rails and timbers which the scenery puts at its switches. The ballast keeps its texture.
Those textures have sleepers painted on them, which show between the real ones: `Ballast::beams` tells where, and rsz-app covers them
in the picture. `Look::build_on` takes the height of the ground and keeps the ballast between the beams over it; from afar (`Far`) it lies as
sceneries reckon with. Where the name of the texture doesn't tell the kind of the sleepers, `TextureInfo::sleepers` does, then the models of
sleepers of the track, and for a switch its neighbours.

## Looking at it

```text
cargo run --release --manifest-path crates/rsz-track/examples/track-look/Cargo.toml -- <folder> [scene...]
cargo run --release --manifest-path crates/rsz-track/examples/track-look/Cargo.toml -- <folder> --scenery <name.scn>,<x>,<y>,<z>,<x>,<y>,<z>
```

It draws a straight, a curve with cant, a switch and a crossover set both ways, a movable nose, a double slip and crossings at several angles
through rsz-render, without a window. It is a package of its own, so that the tests of rsz-track don't build the renderer. The second form draws a
place of an installed scenery; such pictures never go into the repository.

## Tests

`cargo test -p rsz-track look` and `--test look`. A flange 26 mm thick goes along every path of eleven layouts, with all switches set both
ways, and must meet no steel; a tread must find a rail all the way. Beams must be under the rails and not over each other. Random tangles
of tracks must give sound meshes.

On an installation (`RSZ_SCENERY` names another scenery):

```text
cargo test --release -p rsz-track --test look -- --ignored --nocapture --test-threads 1
```

It builds everything within 600 m of the place with the most switches (Core i7-13700F shared with other programs; memory without the shapes
themselves):

| | zwierzyniec_sm42 | calkowo_v2_osoba_jar_dzien | Galicja_poludnie |
| --- | --- | --- | --- |
| `Look::new` for the whole scenery | 4 ms | 36 ms | 81 ms |
| the station | 37 switches, 6.7 km | 58 switches, 22.6 km | 117 switches, 34.9 km |
| `Near`: triangles, memory | 3.62 M, 21.6 MB | 12.27 M, 60.6 MB | 19.19 M, 99.2 MB |
| ... the first time on 4 threads, the longest chunk | 0.06 s, 51 ms | 0.19 s, 59 ms | 0.46 s, 142 ms |
| ... again on 4 threads, on 1 | 0.02 s, 0.04 s | 0.06 s, 0.19 s | 0.13 s, 0.48 s |
| `Middle`: triangles, memory, time on 4 threads | 0.19 M, 4.7 MB, under 5 ms | 0.69 M, 14.3 MB, 0.01 s | 0.96 M, 20.2 MB, 0.02 s |
| `Far` | 0.01 M, 0.6 MB | 0.04 M, 1.7 MB | 0.08 M, 3.2 MB |
| all levels by `Ranges::default()` from the middle of it | 1.07 M, 9.8 MB | 3.07 M, 24.1 MB | 3.80 M, 23.3 MB |
| rails a flange goes along within 400 m, those with steel in its way | 512, 1 | 1684, 2 | 2200, 6 |
| rails within 600 m with more than 1 m without a beam | 7 | 0 | 7 |

Steel in the way was found at switches 2.8 m long, at the ends of two plain tracks which meet in one place, and in zwierzyniec where a slip
and the tracks beside it lie 10 cm apart in height; why each of them fails was not looked into further. The beams are missing in one place of each
of the two sceneries: that of zwierzyniec is the same one, that of Galicja has a switch and two tracks running together.

## Differences from the original

- The polish of the wheels is a number at each corner, not a material of its own for each band of the head.
- Curves are divided by how far a chord is off them, not by the intervals of the path.
- Fastenings: rails whose fastenings would touch lie on one plate. The original fits single plates to the room between them.
- The blades which can't be made as real ones (paths which don't part steadily) are 65 % of the path long and as thick as the paths are apart.
- Timbers laid together are found for the whole group at once, however large. The original stops at 256 tracks.

## Missing

- The grooves of tram rails at crossings and switches (`rail_size::grooved`): there they are cut as plain rails are. No installed scenery names one.
- The blade of a profile of a file: the blades are made of the rail.
- The section of the blades is that of the rail with its foot raised. Wing rails are raised too, but keep the web and the foot of the plain rail.
- A blade doesn't begin at the joint between two pieces of a path, as the original has it where the scenery gives pieces.
- A list of the models of classic sceneries which this takes the place of.
- The model of fishplates the original takes where it is installed (`tory/elementy/lubek_60e1_sruby`): those here are its own of code, scaled to the
  height of the rail.
- Turntables: their track is drawn by `mesh`.
- The models for all tracks which name none (`sleepers3d`, `sleepers3dplain`): the beams made here stand for them.
- Fastenings of a model of timbers: each rail has one, plates are narrowed between two rails close to each other; one check chair under
  several rails (`fastened_rails::fit`, `whole`, `crowd`, `along`) isn't made. The blades slide 18 mm up whatever its slide plate says. No
  installed model was there to look at.
- Loose stones, cables, magnets, point machines and rods between the blades.
- Beams where three tracks too close to part run together, or two at different heights: some are left out, see the table.
- What it costs to draw was not measured, only what it costs to build.
