# Snow, puddles, ice, lakes

What lies on the ground and on things. Without this effect the snow and the water are the same everywhere
(`shaders/ground/plain.wgsl`), and a lake is a mirror without a depth (`water.wgsl`).

```rust
let view = world.view();                                                   // of rsz-weather
let snow = view.snow;
let ground = GroundInput {
    snow: Some(Snow {
        depth: snow.depth, fresh: snow.fresh, wetness: snow.wetness, drift: snow.drift, drift_wind: snow.drift_wind,
        blowing: snow.blowing, plaster: snow.plaster, plaster_wind: snow.plaster_wind, brought: snow.brought,
    }),
    water: Some(SurfaceWater { film: view.surfaces.water, standing: None, ice: view.surfaces.ice }),
    ways: &ways, version,                                                  // tracks and roads near the camera, when they changed
    marks: &new_marks,                                                     // steps and wheels since the last frame
    ..GroundInput::default()
};
renderer.render(&Frame { camera, ground, ..Frame::default() }, &target);
```

- **Materials with holes keep nothing off**, for snow falls through trees and fences. A part whose own piece of such a texture has no holes
  needs `Features::WHOLE`; the renderer knows only the texture as a whole.
- **What stands still has to be in the `Scenery`.** Only that is seen from above. Vehicles and people have snow on their tops, but it
  lies under them as if they were not there.
- `Way` is a straight piece of a track or a road. A track keeps the snow 3 cm under the heads of the rails, which stay clean; with
  `Way::snow` over 0.17 m they are buried. When only that changed, another `GroundInput::way_snow_version` is enough: the map is worked out
  anew from the pictures from above which are there. Under a roof hardly any falls on a track either, unlike in the original. A road keeps 3 cm of packed snow and holds puddles better than soil.
- `Mark` is a stroke of a sole, a tyre, a wheel or a plough from where it was in the last frame to where it is. The renderer
  remembers the last 16 000 to 65 000 of them, also while the camera is elsewhere. They fill by what `Snow::brought` grows.
- `SurfaceWater::standing` is for puddles, which stay for hours after a rain; the film on the rails is gone in half of one.
- Lakes need no input: the waves go by `Weather::wind`. `Lakes::ice` freezes them from the bank on.

## How it works

| File | |
| --- | --- |
| `map.rs`, `above.wgsl`, `ways.wgsl`, `drifts.wgsl` | The scenery from above: its tops, the lowest of what faces down, the ways. From that the depth of the snow once the wind has worked it, how uneven the ground is and how steep. Made anew when the camera has gone 7 % of the map, when models arrive, when the snow changes, and every 5 s, in ten steps of one a frame; at a cut at once |
| `marks.rs`, `marks.wgsl` | Marks in a box around the camera which repeats: how high snow may lie there, and what was pushed up |
| `sheet.rs`, `snow.wgsl` | The surface of the snow, a grid over the map with fewer corners far away. The bottoms of marks are searched for along the view, with shade in them |
| `surface.wgsl` | `ground_cover`: snow, wet and ice on every surface |
| `lake.wgsl` | `lake`, `lake_light`: waves, depth, bent bottom, foam, rings of rain, ice; and snow on leaves |

The snow, the drifts, the water of lakes and the wet surfaces are ported from the shaders of MaSzyna (each file names its source). Our own:
marks, puddles, rings, drying, foam, ice on lakes, the bent bottom, and that the card draws the heights instead of the processor gathering
triangles. All patterns come from the noise the renderer makes itself and from formulas.

Different from the original on purpose: thin snow is not smoothed over kerbs and the shoulders of the ballast (there a centimetre of snow
filled a step of 25 cm); the crystals glint only where they send the sun to the eye; under a roof whose model has no lower side
it is dry from 2.5 m below it on, and not at all in the original.

## Levels and costs

| | Low | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Map | none | 256 m by 1 m | 320 m by 0.5 m | 512 m by 0.5 m |
| Marks | none | 51 m by 5 cm | 61 m by 3 cm, with a bottom | 82 m by 2 cm, with a bottom |
| Glints, bent bottom of lakes | no | no | yes | yes |

Milliseconds of the card for a whole frame at 1920x1080, four samples a pixel, without the other effects, medians of 130 frames, on a
Radeon RX 9070 XT under Vulkan, the camera going 130 km/h through the yard of the tests. Other programs were running and the card changes
its clock: between two runs the same numbers differed by up to 40 %. `cargo test -p rsz-render --test ground -- --ignored --nocapture how_long`.

| Scene | Off | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Nothing lies there, no lake | 1.1 | 1.3 | 1.3 | 1.3 |
| Drifted snow, 25 cm | 1.9 | 2.6 | 3.0 | 3.3 |
| Rain and puddles | 2.0 | 2.3 | 2.5 | 2.5 |
| A lake | 1.8 | 2.2 | 2.1 | 2.1 |

The 0.2 ms while nothing lies there are for the two passes of opaque and transparent things, which lakes need and other effects ask for
too. A step of the map takes at most 0.16, 0.22 and 0.31 ms, in the frames in which it is made.

The programs get longer: under DirectX 12 the driver took 4 s for all pipelines of the renderer without the effect, and 21 s more for those of
its parts, switched on one after another on a busy computer, when they were made for the first time. It keeps them for the next start.

## Missing

- Puddles go by the kind of way and the map alone: concrete platforms count as soil, for a material can't say that it is dense.
- Marks are seen from the light and by a search along the view; the grid itself does not sink, so at a flat angle a rut has no outline.
  A plough takes as much off a drift as lies in the open. Marks in mud, and what is thrown up by wheels.
- Snow on a vehicle does not know the speed, slides over it with the pattern of the ground, and does not fall off.
- Drifts cast no shadows, and at the edge of the map (130 m around at High) they end.
- Grass is not pressed down by snow; it is hidden as far as the surface of the snow covers it.
- Waves are in the normals only: lakes have a flat edge, no flow along a river, and no wake behind ships.
- `lamps/darkness.rs` sees the same scenery from above for the light of tunnels. One map for both would save a pass.
