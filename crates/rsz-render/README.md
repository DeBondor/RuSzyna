# rsz-render

The renderer of RuSzyna on `wgpu` 31 (Vulkan, Direct3D 12, Metal). It draws a world the application describes anew for every frame
and knows nothing of the simulation. The looks of materials, sky, light, fog and wires are ported from the shaders and
`rendering/` of MaSzyna; the structure is new.

```rust
let (gpu, surface) = Gpu::for_window(window, &GpuOptions::default())?;   // or Gpu::headless(), for pictures without a window
let mut renderer = Renderer::new(&gpu, Settings::of(Quality::High));

// names become numbers at once; the files behind them are asked for when they are first seen
let materials = ModelMaterials { named };                                 // from MaterialDesc::from_file and Resources::material
let loco = renderer.resources.model("dynamic/x/body");

loop {
    for request in renderer.resources.take_requests() {                   // the nearest first; to be read on other threads
        jobs.push(request);
    }
    for done in jobs.finished() {                                         // PreparedModel::new, PreparedTexture::new
        renderer.resources.supply_model(done.id, done.model);
    }
    let instances = [Instance { pose: Some(pose), skins, states, ..Instance::new(7, loco, transform) }];
    let frame = Frame { camera, time, elapsed, sky, weather, instances: &instances, lamps: &lamps, ..Frame::default() };
    renderer.render(&frame, &target);
}
```

The documentation of the crate begins with a whole example which runs.

## What there is

- **Places.** Metres, `x` west, `y` up, `z` north, `f64`. On the card everything is relative to the camera, the depth is reversed and
  has no far end. A test draws the same scene at the origin and 100 km away and compares the pictures.
- **Resources.** Textures (compressed ones as they are), meshes, materials: sent over several frames within `upload_bytes`, small
  levels first; what was not seen for the longest leaves when `memory_budget` is full, and is asked for again when it is seen.
- **Models.** Levels of detail, hidden submodels, poses, billboards, stars, lights and self-illumination of `rsz-model`. Submodels
  which can't move are joined by material (`PrepareOptions::join`): an EP09 takes 207 draws in place of 1213.
- **Materials.** Every shader of the `.mat` files of an installation but three, which draw the sky and errors of the original.
  Normal, gloss, detail, height, reflection and roughness maps, leaves, water, cab glass with drops, corners moved by textures
  (`vat`: animals, people on platforms).
- **Light.** Sun or moon with up to four cascades of shadows that do not swim, light of the sky by direction, up to 512 lamps in
  clusters, of which up to 8 cast shadows, beams in fog and rain.
- **Sky.** Scattering in the air, sun, moon with its phase and 9000 stars by time and place, clouds, haze, fog on the ground. The
  tables for a time are worked out on another thread; only a frame with `cut` waits for them.
- **Weather.** Rain and snow in the air, wet and snowy surfaces, dry boxes (`Shelter`) for cabs and halls.
- **Wires and points of light** are never thinner than a pixel; they fade instead, so they don't flicker.
- **People.** 17 bones, blending of idle, walk, run, sit and wave, one person made in code in several dresses.
- **Interface.** `Overlay`: rectangles, lines, discs, pictures, an own vector font with Polish letters. The same draws on canvases,
  which are the screens in cabs (`Renderer::draw_canvas`, or `Resources::paint` for ready pixels).
- **Terrain.** `terrain::cut` cuts triangles into chunks with origins of their own; `Scenery` keeps still things and wires by sections.
- **Pictures.** HDR, exposure by the picture, bloom, AgX, MSAA or temporal anti-aliasing, a smaller scene (`render_scale`). Four levels
  of quality.

The shaders are in `src/shaders`; the tests check them with naga, also without a card.

## Differences from the original

- Shade on a clear day is less blue (`SHADE_GREYNESS` in `sky/light.rs`).
- Fog takes its colour from the near part of the way, so that land and sky meet without a stripe.
- The exposure, the clusters, the cascades and the font are our own.
- Parts of a thing moved by textures share its moment, which goes by the place of the instance, not of the submodel.

## The frame as upscalers need it

DLSS, FSR, temporal anti-aliasing, ray reconstruction and frame generation come later (steps G2 to G6 in `docs/PLAN.md`,
section 7.1), but they shape the frame, so the core is built for them from the first day:

- **Two sizes.** The scene is drawn at a render size which may be smaller than the output and may change from frame to
  frame. Post-processing after the upscaler, the interface and text are drawn at the output size.
- **Jitter.** The projection takes a sub-pixel offset for each frame (Halton sequence), known to every pass, zero when nothing
  uses it.
- **Motion vectors.** A pass writes the movement of every pixel since the last frame, without the jitter, for everything that
  moves: the camera, vehicles, animated submodels, skinned characters. So the previous transforms of instances, submodels
  and bones are kept. The camera-relative origin changes between frames: the difference is taken in `f64`.
- **Depth** is reversed and can be sampled; colour before the upscaler is linear HDR; the exposure is in a texture of its own.
- **Transparent things, particles and screens** mark a reactive mask, so that they do not smear.
- **Texture detail** gets a mip bias from the ratio of the two sizes.
- **History reset** is part of the frame description: a cut of the camera, a change of vehicle, loading.
- **The upscaler is a trait** with the inputs above: the first two implementations are "none" (a plain scale) and our own temporal
  anti-aliasing. `dlss_wgpu` 7.0.0 fits `wgpu` 31 on Vulkan only, so the device is created in one place which can ask for
  extra extensions and fall back.
- **Normals, albedo and roughness** can be written to textures for the opaque pass, off by default (ray reconstruction and
  screen-space effects need them).

The C++ does the same: `rendering/vulkan14/vulkan14dlss.h`, `vulkan14fsr.h` and `rendering/common/temporalaa.h` list the exact inputs.

What of it is there: all of the above but the two libraries. `upscale::Upscaler` is the trait, `PlainScale` and `TemporalAa` the first
two; `Settings::surface_targets` switches the normals, the albedo and the roughness on; `Renderer::pictures` gives the pictures of
the last frame. `Gpu` is the only place a device is made in.

## Looking at it

```text
cargo run -p rsz-render --example gallery -- <folder>                       scenes made in code
cargo run -p rsz-render --example view-model -- <model.e3d> <picture.png>   any model of the installation in RSZ_MASZYNA_DIR
cargo run --release -p rsz-render --example frame-time -- 2000 1920x1080    frame times of all levels of quality
```

None opens a window. Pictures of models show the work of others: they never go into the repository. With `RSZ_RENDER_PICTURES` set to a
folder the tests leave theirs there. Without a graphics card the tests which draw pass with a message; `WGPU_BACKEND=dx12` tries the
other interface. Tests on an installation are ignored by default: `cargo test -p rsz-render -- --ignored`.

Frame times at 1920x1080 on a Radeon RX 9070 XT under Vulkan, milliseconds of the processor / with waiting for the card, medians. Other
programs were running, so they vary from run to run:

| Quality | 2000 instances of code-made models, 17.8 M triangles, 200 lamps, rain | 2000 real vehicles, 22 to 40 M triangles |
| --- | --- | --- |
| Low | 1.6 to 2.7 / 5.3 to 7.1 | 2.4 to 7.0 / 6.9 to 13.0 |
| Medium | 2.1 to 3.8 / 6.8 to 12.0 | |
| High | 2.5 to 3.7 / 8.6 to 10.4 | 5.4 to 13.2 / 15.7 to 29.6 |
| Ultra | 2.6 to 4.1 / 9.5 to 12.2 | |

## Missing

- **Never measured on integrated graphics**: there was none. The software adapter of Windows draws 20 instances at 320x180 in 38 ms at
  Low, which only shows that it works there.
- DLSS, FSR, frame generation, ray reconstruction; a render size that follows the load by itself.
- Ambient occlusion, reflections of the scene itself (only the sky is reflected), motion blur, light of a cab gathered in a probe.
- Occlusion culling; culling is by the frustum, the size and the distance, on the processor.
- Shadows of lamps without a cone, and of more than 8 lamps.
- Grass and trees as `scenery` makes them (grass fields, far grass, swaying), blending of track and ground (`trackblend`), terrain
  with several layers of materials.
- Smoke, steam, dust, sparks and other particles; insects.
- Windscreens: drops follow the rain, but nothing runs down, the wipers wipe nothing, and there is no snow or dirt.
- Snow which piles up, drifts and is pushed away; ripples and splashes in puddles; ice on wires, and wires that sway.
- Clouds in depth: they are flat layers with light and shade.
- Glare of lamps is cut pixel by pixel by what stands before it; it does not fade by how much of the lamp is hidden.
- Levels of detail change at once unless the application fades with `Instance::presence`.
- Finding the thing under the mouse: the application does it with the geometry of `rsz-model`.
- Several views in one frame (mirrors, VR).
