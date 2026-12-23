# look: the track in 3D

Works out what the track looks like from close up, as meshes and places of shapes which a renderer takes as plain data. Rails with their
profile, blades, frogs, wing and check rails, movable noses, crossings at any angle, sleepers and timbers with fastenings, joints, buffer
stops and the ballast. Every shape and picture is worked out in code. It reads no files and takes no part in the simulation. Ported from
`RailCrossings.cpp`, `RailPlan.cpp`, `RailCarve.cpp`, `RailLayer.cpp`, the lofts of `Segment.cpp`, `SleeperPaths.cpp`,
`SleeperFeatures.cpp`, `SleeperLines.cpp`, `SleeperLayout.cpp`, `SleeperFastenings.cpp` and `TrackBlend.cpp` of MaSzyna.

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
- `switches`: whose blades are to be got with `Look::moving`.

`Look` is a copy, `Send` and `Sync`: the simulation may change its `Network` while chunks are built. What several chunks need (crossings,
planed heads, timbers) is worked out once, by whoever needs it first.

## What it does

- **Rails** by their measures: 60E1, 49E1, R65 and a light one, by the name of the profile in the scenery, or one for all
  (`Options::rails`).
- **Wear** (`Wear`): how bright the wheels keep the head and how rusty the rest is, for all tracks or by the names of the textures and the
  quality of the track. It goes over from track to track within `wear_passing` metres. It is no material of its own: `u` of the steel goes from
  rust over dark steel to bright steel, so one material does for all rails. At crossings the wheels of the busier track leave their band.
- **Crossings**: rails are found crossing by their gauge lines, whatever the scenery calls them, cut, and planed off each other.
  Below 20 degrees there are noses with wing rails, check rails opposite, knuckles and points in the middle. Up to 45 degrees guard rails
  around the square are added, and above that the rails are mitred at the corners.
- **Switches**: each blade has tables of its width, its height and its bend, worked out of the two curves, up to the heel, which lies where
  the open blade leaves room for the wheels. The parts of a double slip end their blades before the diamond. `movablenose` gives a nose which moves.
- **Sleepers and timbers**: concrete or wood by the name of the ballast (`tpb...`, `tpd...`). Timbers lie under all rails they can carry, turn
  to the bisector of frogs and crossings, and are parted where tracks go apart. None lies over another one.
- **Fastenings**: plates, clips for concrete and for wood, slide plates and braces under blades, chairs of check rails.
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
Those textures have sleepers painted on them, which show between the real ones; see "Missing".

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

NUMBERS

The original has no unit tests of this part, only checks in its editor which need the running game, so no numbers of it could be ported, and
the meshes were not compared with its own.

## Differences from the original

- The polish of the wheels is a number at each corner, not a material of its own for each band of the head.
- Curves are divided by how far a chord is off them, not by the intervals of the path.
- Fastenings: rails whose fastenings would touch lie on one plate. The original fits single plates to the room between them.
- The blades which can't be made as real ones (paths which don't part steadily) are 65 % of the path long and as thick as the paths are apart.
- Timbers laid together are found for the whole group at once, however large. The original stops at 256 tracks.

## Missing

- Grooved rails of trams: they are laid as plain ones. No installed scenery names a grooved profile.
- Profiles from the files of an installation (`railprofile_*.txt`): only their names are used. `RailProfile` of `mesh` keeps its points to itself.
- The section of the blades is that of the rail with its foot raised. Wing rails are raised too, but keep the web and the foot of the plain rail.
- A blade doesn't begin at the joint between two pieces of a path, as the original has it where the scenery gives pieces.
- Sleepers painted on classic ballast aren't hidden. A texture of stone only, named by `info_of` or by the material, helps.
- A list of the models of classic sceneries which this takes the place of.
- Turntables: their track is drawn by `mesh`.
- `timbermodel` and `sleepermodel` aren't used: the beams are always our own.
- Loose stones, cables, magnets, point machines and rods between the blades.
- What it costs to draw was not measured, only what it costs to build.
