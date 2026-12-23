# Particles

What flies through the air: smoke, steam, dust, leaves, sparks and arcs, rain and snow. The mathematics of the smoke, of the light on it, of
the rain and of the arcs is ported from MaSzyna; the store, the sorting, the push of trains, the look of the puffs, what the rain falls on and
the splashes are our own.

```rust
// a source named in a model or a scenery: `smokesource_x` is described in `data/smokesource_x.txt`
let text = files.read(&EmitterTemplate::file("smokesource_x"))?;
let smoke = EmitterTemplate::parse("smokesource_x", &text, &diagnostics);

let emitters = [
    Emitter { rate, opacity, speed, vehicle_speed: Some(20.0), ..Emitter::new(id, &smoke, exhaust) },   // rsz_vehicle::smoke tells the three
    Emitter { burning: true, ..Emitter::new(id, &chimney, top) },                                       // its plume is there from the first frame
    Emitter { axis, ..Emitter::new(id, &EmitterTemplate::STEAM_JET, cocks) },
];
let passing = [Passing { snow: wake.strength, leaves: 0.4, ..Passing::new(id, middle, front, speed, size) }];
let struck = arcing.step(&strips, weather.icing(), dt);                                                  // for the sounds
let particles = ParticleInput { emitters: &emitters, passing: &passing, arcs: arcing.arcs(), temperature };
renderer.render(&Frame { particles, ..frame }, &target);
```

- `Emitter::rate` is in particles a second. `rsz_vehicle::smoke::spawn_count` with nothing pending, a fidelity of 1, no limit and a step of
  1 s gives it, `exhaust` the opacity and the speed.
- An emitter which gives nothing may stay in the list with a rate of 0 or be left out. Its id must stay its own.
- `Passing` whirls up snow, leaves, dust and water by itself, and pushes all that floats near it. Vehicles which stand may stay in the list.
- Arcs light what is around; the application adds no lamp for them.
- Rain and snow follow `Frame::weather`, how many drops there are is `Settings::precipitation` times
  `ParticleSettings::drops`. The boxes of `Weather::dry` keep them, and
  the smoke, out of a cab that moves.

## How it works

The processor draws the lots of the births and knows when each particle ends, so it keeps the list of free places, and nothing is read back
from the card. On the card (`simulate.wgsl`) the new ones are put into their places, all go on by the time of the frame, and what is seen is
sorted: by 2047 steps of the depth, then exactly within each step, so that the order depends on nothing but the depth and nothing flickers. The
light of the lamps and the shade of the sun are worked out once for each puff, in a small picture with a texel for each (`lit.wgsl`), because
only programs which draw may look into the maps of the shadows. The puffs are drawn with a normal and a noise of their own, made in code
(`puff.rs`): they have a light and a dark side and break up into wisps as they get older.

**The budget.** `ParticleSettings::puffs` and `layers` hold whatever the scenery asks for: the first is the number at a time, the second how
often all of them together may cover the picture. When they are not enough, the largest askers are cut and the small ones get all they want
(`places.rs`). A source with half of its puffs has them twice as dense, so the plume stays, only coarser. Plumes far away are made of fewer
puffs anyway, and of too many sources the smallest on the picture are left out.

**Rain** falls in three boxes around the camera. Every six frames, or when the camera has gone some metres, the scene is drawn from where
the drops come from, slanted as they are. A drop under something is left out, and splashes stand where the ways of the drops end.

| | Low | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Puffs and leaves at a time | 1000 | 4000 | 12 000 | 32 000 |
| Sparks at a time | 128 | 500 | 1500 | 3000 |
| They cover the picture so many times | 2 | 6 | 14 | 30 |
| Puffs against the description | 0.5 | 1 | 1 | 2 |
| Soft where they meet things | no | yes | yes | yes |
| Picture from above | no | 512 | 1024 | 1024 |
| Splashes | no | 600 | 2000 | 5000 |
| Drops or flakes in the hardest fall | 6000 | 20 000 | 48 000 | 99 000 |

What it takes of the card, milliseconds at 1920x1080 on a Radeon RX 9070 XT under Vulkan (medians; other programs were running, and between
runs the numbers differ by up to a half; `what_it_costs` in `tests/particles` measures them, the other effects doing nothing):

| | Low (1536x864) | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Nothing in the air | 0 | 0 | 0 | 0 |
| An engine and a chimney | 0.07 | 0.19 | 0.33 | 0.70 |
| 30 engines and 30 chimneys | 0.13 | 0.57 | 0.80 to 1.4 | 1.9 |
| Snow, leaves and an arc of a train of 8 coaches | 0.12 | 0.41 | 0.43 to 0.63 | 0.90 |
| The hardest rain | 0.01 | 0.04 | 0.05 to 0.09 | 0.12 |

The picture from above comes to it in every sixth frame while something falls: below 0.02 ms in the empty scene of the test, 0.4 (Medium) to 0.6 ms
(High, Ultra) among the 17.8 M triangles of `examples/frame-time.rs`. Soft edges need the depth of the opaque things, for which the scene is
drawn in two passes; the README of the crate tells what that costs.

Looking at it: `RSZ_RENDER_PICTURES=<folder> cargo test -p rsz-render --test particles -- --ignored pictures_to_look_at`.

## Differences from the original

- Sources are not given places of their own: all share one store.
- The share of the wind a puff takes up ends at the whole wind. In the original it grows without an end.
- `opacity_change` does not depend on the fidelity: a finer smoke lives as long as a coarse one, as it does there too.
- The haze of the snow behind a train is made of large faint puffs, not of fog.
- Trains push the smoke; there nothing does.

## Missing

- `data/traction_arcing.txt`, the file with other numbers for the arcs. No installation seen has it.
- Smoke casts no shadow, neither on the ground nor on itself.
- The shadows of lamps beyond those of the renderer (`WITH_LAMP_SHADOWS`) don't reach the puffs, and what is behind the glass of a cab is
  drawn after the glass, like all other transparent things.
- Rings on puddles and lakes, and drops on glass: they belong to `ground` and `windscreen`.
- Puffs don't bump against walls and bridges.
