# rsz-wildlife

Animals beside the line and birds in the air: where they are and what they do. The crate draws nothing, reads no files and knows
no models. It is told of the world as plain values and closures, and gives `Instance`s: a kind, a place, a direction and a stance
(a clip with its moment, or the angle of a pair of wings). Ported from `world/{deer,animals,sparrows,ravens}`,
`rendering/common/{fieldinsects,moths,glassinsects}` and their shaders of MaSzyna.

- **At the line, the same for everybody** (`game`). A deer, or a herd of five wild boars, is put before a driven train now and
  then, where it has ground to run over: no switch, no platform, no water, wall or cliff. It flees from the horn, the train or, in
  the dark, its lights. The host has a `Keeper` which decides out of a seed; the others have `Herds` which take its `Change`s. Where
  every animal is follows from these few numbers alone, so nothing is sent while they run: about ten changes for a herd.
  `Keeper::save` and `from_state` keep all of a keeper for a saved game, its next chances among it.
- **A picture of each computer's own** (`Ambient`): sparrows flushed off the wires by the horn or crossing the line, ravens in the
  sky, butterflies and flies over grass and water, moths about lamps. `Budget::of(level)` has the most there may be of each.
- **The windscreen** (`glass`). `GlassInsects` counts what each end of a vehicle meets and remembers where the blades of each cab
  went. A renderer takes the counts (`met`, `Blades::times`, `Blades::met`, as the shader of the original does) or the marks
  themselves from `splats`.
- **Shapes** (`figure`), for a caller without models: a deer, a boar, a sparrow, a raven, 13 butterflies, moths and a fly, computed in
  code, with a colour at each vertex. `shape` makes one in a stance, `Poses` a fixed set of them for instancing.

A caller with the models of the original asks `Clip::baked` for their names and `Instance::baked_turn` for the turn which tells
their shader (`vat`) the clip and the moment.

## Use

```rust,ignore
// the host, each step; `now` is the clock of the session, the same for all
keeper.update(now, dt, &Around { trains: &trains, walkers: &walkers, land: &land, sky: &sky });
for change in keeper.take_changes() { send(change) }
// who joins gets keeper.herds().save(); the others: herds.restore(&snapshot), herds.apply(&change)

// every computer, each frame
ambient.update(dt, &Nearby { camera, sky: &sky, train: Some(&train), wires: &near, lamps: &lamps, tufts: &tufts, soil: &soil });
instances.clear();
herds.show(now, &mut instances);
ambient.show(&mut instances);
for animal in &instances {
    let pose = poses[&animal.kind].pose(animal); // a shape of figure::Poses
    draw(pose, animal.matrix(camera));
}
```

`src/lib.rs` has a whole example which is compiled as a test. `Land` is a closure `(point, ceiling) -> Option<Ground>`; implement the
trait to tell of platforms too. `Way` is the line ahead: `Points`, or `TrackWay` with the feature `track`, made of an axle of
`rsz-track`. The changes have to be taken in a game alone as well, or they pile up. Set `Settings::lead` to 0 there.

## Tests

`cargo test -p rsz-wildlife --features track` has the cases of `test_glass_insects.cpp` (but the one of the block of a shader) and `test_wiper_moments.cpp`; the rest of the
original has no tests, so ours check what its comments and constants promise. `cargo run -p rsz-wildlife --example shapes -- a.png`
draws the shapes.

On an installation (`RSZ_MASZYNA_DIR`): `cargo test -p rsz-wildlife --features track --test installation -- --ignored --nocapture
--test-threads 1` puts a deer or a herd 500 m before a train at 90 km/h which starts at many tracks:

| | td | zwierzyniec_sm42 |
| --- | --- | --- |
| places tried | 85 | 374 |
| deer, herds put | 31, 30 | 47, 46 |
| refused: switch or end of the track | 24 | 264 |
| platform, raised ground, no way off | 0 | 5, 1, 11 |
| animals which got away | 181 of 181 | 276 of 277 |
| the longest search for a place | 0.04 ms | 0.11 ms |

Of the models only those of the deer are in that installation.

`--test frame -- --ignored --nocapture` measures. In the dev build, on a computer busy with other builds: 27, 60, 70 and 134 us a
frame for the four levels of quality with everything flying, 53 us for a shape of a deer (1476 triangles), 39 us for a boar (1124),
8 us for a sparrow (244), 0.8 ms for the marks of a pane of 60 cells and 4.4 ms for one of 150. A frame allocates nothing (tested); a
step of the host does only when it decides something.

## Differences from the original

- The original has the animals at the train of one player and on one computer. Here every driven train counts its metres, all trains
  frighten, and no animal is put within 500 m of another train, somebody on foot or other animals.
- What an animal begins, it begins 0.2 s (`Settings::lead`) after it was decided, so that it reaches the others in time.
- Lights frighten in the dark; the original has only the horn and the train. `Settings::lights` turns it off.
- The way of a herd along the track is a curve through points 10 m apart, so clients need no tracks for it.
- The lean on a slope is worked out from the slopes of the last 0.7 s instead of from frame to frame, with the same result.
- Insects: a point in each square of 40 m² of the ground, not random points of triangles; `soil` tells what covers it, and
  `insects::names` has the original's guess from the names of materials and models.
- `splats` works the marks out once instead of for each pixel. The numbers are drawn the same way, but the marks are not compared
  with a picture of the original.

## Missing

- Drawing, and joining it with the game: `rsz-render`, `rsz-sim` and `rsz-app` have to do it. That includes the shader `vat`, and
  the pictures of the marks on the glass (each has a number 0 to 3, a kind and a tone).
- People animated by textures (the rest of P46) and the snow cloud behind trains (the rest of L10).
- Sounds: hooves, birds, a horn answered.
- A scenery on a curved body: the ground is a plane.
- A train which runs an animal over does nothing to it: a boar without a way off is gone just before, as in the original, and a deer
  hit goes on running.
- How far a model of a platform reaches is up to the caller (`platform_is_near`).
- The settings `deer.*`, `sparrows.*`, `ravens.*`, `insects.*` and `moths.*` of `eu07.ini` are not read; the structs have their
  defaults and bounds.
