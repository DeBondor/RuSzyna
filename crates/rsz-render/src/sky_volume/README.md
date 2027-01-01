# Clouds, fog and shafts of light

The sky as layers of clouds with a height, a depth and a cover, and the air before the camera as a grid of cells which light falls
into. Ported from the Vulkan renderer of MaSzyna (`shaders/vk14/clouds_*`, `fog_*`, `weather_common.glsl`,
`rendering/vulkan14/vulkan14weather.cpp`, `rendering/common/weatherstate.cpp`), all MPL-2.0. The noises are made in code on the card.

```rust
let layers = [CloudLayer { cover: 0.4, base: 1200.0, top: 2600.0, density: 1.0, shape: CloudShape::CUMULUS }];
let frame = Frame {
    sky: Sky { overcast: 0.4, ..sky },          // the light of the scene goes by this number: it should fit the layers
    fog: Fog { visibility: 8000.0, ground: Some(GroundFog { visibility: 80.0, thickness: 5.0 }), level: ground },
    weather: Weather { dry: &boxes, ..weather }, // the air in these is clear: lamps in them light no fog
    sky_volume: SkyVolumeInput { clouds: &layers, wind, carried, seed: 7, patchiness: 0.3, dust: 0.005, snow: Some(&haze), snow_clear: None },
    ..frame
};
```

Who knows only one number takes `layers_of(overcast)`. From `rsz_weather::World::view()`: `cover`, `base`, `top` and `density` of each
of `conditions.clouds`; `CloudShape` has the numbers of `genus.look()` (`top` is `fall`, `top_variation` is `variation`); `wind` is
`cloud_velocity`, `carried` is `cloud_offset`, `patchiness` is `fog_noise`, `Fog::level` is `ground`. Without layers the sky keeps its
flat clouds, and what is switched off costs nothing.

## What happens in a frame

| Place | Name in the times | What |
| --- | --- | --- |
| `prepare` | `clouds: shade and map` | an eighth of the map of the shade on the land, an eighth of a map around the camera for reflections |
| `before_opaque` | `clouds: view` | the rays through the layers, one pixel in four, blended with the last frames |
| | `fog in depth` | the light and the density of each cell, blended with the last frame, then summed up along the view |
| in the scene | | `volume.wgsl`: whatever is seen through air, transparent things too, looks up the way to itself; surfaces ask for the shade |
| `before_upscaler` | | beams of headlights drawn over the picture, only when there is no fog in depth |

The fog in tunnels, in halls and under bridges gets as little light of the sky and of the sun as the things there (`fog_dark`), by the pictures
of the dark places of `lamps`.

`SnowHaze` is the snow trains leave in the air over the track: the application calls `step` with what each vehicle throws up, and the cells read
it from a map of 768 m around the camera (`snow_haze` texels wide, 0: none), which is filled on the processor while snow hangs there.

If some effect asks for the pyramid of the depth, clouds and cells behind the scene are left out.

| Level | Clouds | Fog | Cost at 1920x1080, few to many clouds, Radeon RX 9070 XT |
| --- | --- | --- | --- |
| Low | flat | formula | nothing |
| Medium | quarter size, 32 samples | 112 x 63 x 48 | 0.15 to 0.55 ms |
| High | half size, 64 samples | 160 x 90 x 64 | 0.3 to 1.3 ms |
| Ultra | half size, 96 samples | 240 x 135 x 128 | 0.7 to 3.1 ms |

The first number is a sky with few clouds on a calm card; the second is that of `what_it_costs` (three layers, 60 lamps, patchy fog)
in its slowest run, with other programs on the card. The same run in a calmer moment took 0.33, 0.63 and 1.0 ms.

At Low both are off, with the flat clouds and the formula for the fog of before.

## Differences from the original

- A cloud layer closes up with its cover: at 1 there are no gaps, at 0.7 the sky is covered by about two thirds. There the heaps left
  half of a covered sky open.
- The light of the cells is summed up by the share of the way they take, not by the metre. Else the thin air on top of a thick fog shone.
- The air glows against the sun, in fog and haze, and shadows cut shafts into that glow. `dust` shows the sun in halls and cabs.
- The map of the shade is made over eight frames and moved with the wind; the original makes all of it in each.
- A quarter of the pixels in a frame has the samples along a ray spread evenly over the turns, which took stripes off the edges.

## Tests

`tests/sky_volume.rs` checks by numbers: cover, thickness, the shade and its way with the wind, shafts through a window and past a wall,
halos, fog on glass, the same brightness as the formula in the open, that a still picture rests, cuts, and cards with few textures.
`cargo test -p rsz-render --test sky_volume -- --ignored --nocapture` measures the cost.

## Missing

- Smoke as a part of the fog.
- The snow of trains is not in views without the fog in depth (the formula, low quality): there are only its puffs.
- Lightning: there is none in the original either.
- Lamps with shadows of other effects (`lamp_shade`) cast none into the fog; the maps of the renderer itself do.
- Clouds give the upscaler the movement of the sky, not of the wind.
- The camera can fly into a cloud, but the cloud is then drawn by the cells, coarser than from outside.
