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
- **Resources.** Textures (compressed ones as they are), meshes, materials: sent over several frames within `upload_bytes` and `upload_time`,
  small levels first, and something in every frame; what was not seen for the longest leaves when `memory_budget` is full, and is asked for
  again when it is seen. A small model made in code, which nobody could give again, stays with `Resources::keep_model`.
- **Things which stand for now.** `Scenery::add` is for what stays as it is: from it the renderer works out where it is dark, and where no snow
  lies. Lamps and clocks which haven't changed for a while go to `Scenery::add_changing`: they are sent once, too, and look as among the
  instances of a frame (`tests/changing.rs`).
- **A full card.** A texture or model the card has no room for ends nothing: what nobody sees leaves at once, less is kept from then on
  (`Resources::limit`), and the texture comes in half its size (`Resources::take_full` tells of it). Everything else wgpu finds wrong ends the
  program, as it does in the tests, unless a game takes it with `CardFaults`: then it goes to the log, and `CardFaults::take_full` says when
  the renderer has to be made anew. `Gpu::memory` is what the card has, where the system tells. `GpuOptions::room` makes any card a small
  one, as `tests/full.rs` does.
- **Frames nobody sees.** `Renderer::pass` in the place of a picture: what was given still goes to the card. `Frame::stands` is a pause:
  nothing falls, blows or melts, though there are pictures.
- **Models.** Levels of detail, hidden submodels, poses, billboards, stars, lights and self-illumination of `rsz-model`. Submodels
  which can't move are joined by material (`PrepareOptions::join`): an EP09 takes 207 draws in place of 1213. With
  `Settings::model_simplify` over 0 (`gfx.models.simplify`, off by default) a model loaded with simplified levels is drawn, in the shadows too, with
  the coarsest one at most that many pixels from the full mesh. Trees and meshes with bones have none. The levels the author made change where they did.
- **Materials.** Every shader of the `.mat` files of an installation but three, which draw the sky and errors of the original.
  Normal, gloss, detail, height, reflection and roughness maps, leaves, water, cab glass with drops, corners moved by textures
  (`vat`: animals, people on platforms), with the moment by the place, by the turn, or by `Instance::moment`. The physical ones (`mat_pbr*`) have
  occlusion, roughness and metal, light of their own, a second pattern, a height map, or varnish; what a file leaves out is rough and no metal.
  A material may have several looks (`Resources::vary`): each thing has one by `Instance::variant` and the group of the submodel. One with
  a higher `shadow_rank` than `Settings::shadow_rank` casts no shadow.
- **Light.** Sun or moon with up to four cascades of shadows that do not swim, light of the sky by direction, up to 512 lamps in
  clusters, of which up to 8 cast shadows, beams in fog and rain.
- **Sky.** Scattering in the air, sun, moon with its phase and 9000 stars by time and place, clouds, haze, fog on the ground. The
  tables for a time are worked out on another thread; only a frame with `cut` waits for them.
- **Weather.** Rain and snow in the air, wet and snowy surfaces, dry boxes (`Shelter`) for cabs and halls.
- **Wires and points of light** are never thinner than a pixel; they fade instead, so they don't flicker. `Wire::casts` and `wire_shadows`:
  near wires cast a line a texel wide into the two nearest maps of the sun.
- **People.** 19 bones, with walking and running after measured angles of the joints, stairs, turning on the spot, sitting, crouching, ladders,
  climbing, falling and waving. `avatar::Figure` finds the bones of a person who is there as two still models, one standing and one sitting,
  as the people of MaSzyna are, and gives the skin its weights; `examples/view-person.rs` draws them. One simple person made in code in several
  dresses stands in for those there is no model of.
- **Bones and clips.** `PreparedModel::rigged` takes a model of the format EU07M, or any other with a rig of `rsz-model`: its meshes bend by the
  places of their bones in `Instance::pose`, in all passes, with movement. `PreparedModel::light` switches corners which belong to a lamp.
- **Animals.** `animals::Animals` turns what `rsz-wildlife` gives into instances: deer, boars, birds and insects, each in its moment. Its
  figures are worked out once into textures on another thread; models of an installation take their place where there are any.
- **Interface.** `Overlay`: rectangles, lines, discs, pictures, an own vector font with Polish letters. The same draws on canvases,
  which are the screens in cabs (`Renderer::draw_canvas`, or `Resources::paint` for ready pixels).
- **Terrain.** `terrain::cut` cuts triangles into chunks with origins of their own; `Scenery` keeps still things and wires by sections.
- **Screens** in cabs keep their colours in any light, exposure and white balance, and small letters keep their edges.
  `SubmodelState::emission` dims the picture, and at 0 it is lit as all else.
  `Resources::brush` gives a `CanvasBrush`, with which another thread fills a canvas.
- **Several views in a frame.** `Renderer::render_views` draws the same world from other places too: `Camera::in_mirror`, `Camera::of_slopes` for
  the eyes of a headset, `Camera::through_window` for a monitor beside the first or an eye which moves before the screen. They share the
  resources, the maps of the shadows, smoke, rain and the exposure; each keeps its own history. A mirror is drawn on a canvas and seen there
  a frame later.
- **A texture in a window of its own**: `Renderer::show_texture` draws a part of one into any target, and `Renderer::after` does something once the card has
  all that was handed in, also when a thread does that.
- **Eyes of a headset.** `EyeInput` in `Frame::eye` and `ExtraView::eye`: what the lens hides is filled before the scene, so that nothing is
  drawn there, and is black at the end; panels (the interface, the beam of a controller) stand in the room over all of it. The glow
  belongs to each eye. `Renderer::show_in` puts a picture into the window, `show_panels` draws the panels alone. `GpuOptions::maker` lets the
  runtime of a headset make the device. Without a headset none of it is made, and the pictures are the same to the bit.
- **Pace.** With `UpscalingSettings::frame_time` the scene is drawn smaller when the card is slow, and things less far
  (`least_range`) when that is not enough or the processor is slow, by a step a second as in the original.
- **Protection from drivers.** `GpuOptions::guard` is told what the driver is about to compile. What it crashed on the last time is left
  out, effect by effect, and `Renderer::left_out` says so (including windscreen water); `Renderer::retry_effects` tries them again once the
  guard's records are cleared.
- **Pictures.** HDR, exposure by the picture, bloom, AgX, MSAA or temporal anti-aliasing, a smaller scene (`render_scale`). Four levels
  of quality.
- **Times.** `Renderer::measure(true)` puts the clock of the card around every pass; `Renderer::times` gives the milliseconds some
  frames later, by the names of the passes. Nothing waits for them, and it costs nothing while it is off. While it is on, a frame takes
  0.2 to 0.5 ms longer, because passes overlap less. An effect with `Needs::times` gets the time of the whole frame, which is cheaper.

The shaders are in `src/shaders`; the tests check them with naga, also without a card, and write each in the language of Metal.

## Effects: who owns what, and where they hang in the frame

Each effect has a folder with its settings, its input and one type which implements `effects::Effect`; its shaders are in a folder of
the same name in `src/shaders`; its pictures are checked in a test file of the same name. Whoever works on one touches nothing else.

| | Folder `src/`, `src/shaders/` | What it does; more in its README | In `Settings` and `Frame` | Tests |
| --- | --- | --- | --- | --- |
| A | [`picture`](src/picture/README.md) | ambient occlusion, reflections of the scene, hidden things left out, motion blur, fringes, white balance | `picture` | `tests/picture.rs` |
| B | [`upscaling`](src/upscaling/README.md), and `src/upscale.rs`, `src/gpu.rs` | FSR 3.1, a size that follows the load, DLSS as a feature of the crate which never ran | `upscaling` | `tests/upscaling.rs` |
| C | [`sky_volume`](src/sky_volume/README.md) | clouds and fog in depth, shafts of light | `sky_volume` | `tests/sky_volume.rs` |
| D | [`particles`](src/particles/README.md) | smoke, steam, dust, sparks, arcs, rain and snow which don't fall through roofs | `particles` | `tests/particles.rs` |
| E | [`nature`](src/nature/README.md), and `src/terrain.rs`, `src/mesh.rs`, `src/material.rs` | grass, crops, ground of heights, trees which sway, blending of tracks | `nature` | `tests/nature.rs` |
| F | [`ground`](src/ground/README.md) | lying snow with marks, puddles, ice, lakes | `ground` | `tests/ground.rs` |
| G | [`lamps`](src/lamps/README.md), [`windscreen`](src/windscreen/README.md) | shadows of all lamps, glare which fades, dark places, light in a cab; water, snow and wipers on the glass | `lamp_effects`, `windscreen` | `tests/lamps.rs`, `tests/windscreen.rs` |
| H | `contact` | small shadows where things touch, by a ray through the depth of the picture | `contact` | `tests/contact.rs` |
| | `dust` | dust on the parts of the overhead lines and snow on them in winter, by `Instance::rail` for models, and on any model with `param_dust`; off unless asked for | `line_dust` | `src/dust/tests.rs`, `tests/dust.rs`, `rsz-app/tests/along` |
| I | [`rays`](src/rays/README.md) | reflections by ray tracing: what is behind the camera and beside the picture, on cards which can; off at every level | `rays` | `tests/rays.rs` |
| | `fireworks` | the shells of fireworks in the air; nothing is made before the first one | none: an empty `Frame::fireworks` is off | `tests/fireworks.rs` |

`tests/together.rs` draws one yard in six weathers with all of them at each level and with each kind of anti-aliasing, and looks for light
taken or given twice.

Everything else in `src` is the core. A change there which only one effect needs is a sign that a place is missing: ask for it.

### The places

A frame goes through this list. At each place the effects are visited in the order picture, ground, nature, lamps, sky volume,
particles, windscreen, upscaling, contact, dust, rays, fireworks; one whose `on` says no is not visited at all.

| Step of the frame | Function of `Effect` | What is there for it |
| --- | --- | --- |
| Settings change | `needs`, `set` | makes and throws away pipelines and pictures |
| Another picture of the same frame | `again` in the place of `views` | no lists of its own; no time goes by (`Look::elapsed` is 0, `Look::pace` is not) |
| What is seen is collected | `views` | asks for lists of what casts shadows into maps of its own |
| Buffers are sent | `prepare` | all lists; nothing of this frame is drawn yet. Uploads, simulations |
| Map of the sky (every 8th frame) | | the pictures of the effects in the group `EFFECTS` |
| Maps of the shadows | `cast` (in each pass) | the group `VIEW` with the view of the map |
| Early depth, if somebody needs it | `depth` (in the pass) | |
| | `before_opaque` | the shadows; the early depth with its pyramid. Compute passes for the opaque things |
| Opaque things, then the sky | `opaque` (in the pass) | the group `EFFECTS` with `scene_depth` (if it is early), `scene_pyramid`, `scene_copy` of the last frame |
| Copies of the depth and the picture, pyramid | `after_opaque` | depth, normals and the picture with one sample a pixel, to read, each if it was asked for |
| Wires and transparent things | `over_opaque` (before them), `transparent` (after them), both in the pass | the group `EFFECTS` with everything of this frame |
| One sample a pixel | `before_upscaler` | all pictures, the movement too; `Steps` to draw on the picture or to make the next one |
| Upscaler | `Upscaling::upscale` | |
| Size of the output | `after_upscaler` | the same, the picture being larger |
| Exposure, glow, tone, interface | | |

`Needs` says what an effect wants by its settings: the early depth, the normals, the albedo, the two passes of opaque and transparent
things, the copies, the pyramid, the times, and `Switches`. As long as nobody wants anything between them, both kinds of things go in
one pass. Everything is there with one sample, with MSAA and with temporal anti-aliasing: with several samples a pixel, `after_opaque`
finds resolved pictures, which can be read but not changed. Compare `Renderer::pictures`. To read many samples in a program takes the card
long however few of them are read, so it happens once, at the end, for the colour. Before that:

- the depth is the early one, or the nearest sample if there is none;
- the colour and the movement are the means the card makes itself, and only in frames in which somebody reads them;
- the reactive mask isn't drawn, for nothing blends frames together then, and it is empty;
- `Needs::all_moves` asks for the movement and the depth with the transparent things in them, which costs a pass over all samples.

What changes slowly asks `Look::spares` and `Look::frames_between`, and comes some sixty times a second, however fast the frames are.

What the needs cost on the card, measured in the busy scene of `examples/frame-time.rs` (17.8 M triangles, 1920x1080, Radeon RX
9070 XT), so that nobody takes one by habit:

| Need | Low (one sample, 1536x864) | High (four samples) |
| --- | --- | --- |
| Early depth | 1.0 ms, of which the scene gives 0.3 back | 1.0 ms, of which the scene gives 0.6 back |
| Normals, albedo | below 0.1 ms each | 0.1 to 0.2 ms each |
| Two passes of opaque and transparent things | not measurable | 0.15 to 0.3 ms, for a second resolve |
| Copy of the depth, copy of the picture | 0.01 to 0.02 ms each | 0.01 to 0.03 ms each |
| Softer levels of the copy | 0.1 ms | 0.2 to 0.3 ms |
| Pyramid of the depth | 0.03 ms | 0.03 ms |
| All switches on, with the functions of now | not measurable | not measurable |

### Effects on surfaces, in the air and in the sky

The programs of the scene are put together from files (`src/shaders.rs`). With the base `Air` a program gets the frame, the fog and the
clouds, with `Lit` the lights and `shade` as well, so grass, terrain or smoke are lit just like models. Where effects act in them
there is a function in a file of the effect, called behind a switch. A switch is a constant of the pipeline: what is off is not in
the program of the card.

| Switch | Function | File | Slots of the group `EFFECTS` |
| --- | --- | --- | --- |
| `OCCLUSION`, `REFLECTIONS` | `scene_occlusion`, `scene_reflection` | `picture/surface.wgsl` | uniform 0, `occlusion_map`, `reflection_map` |
| `AIR`, `CLOUD_SHADE`, `CLOUDS` | `volume_fog`, `volume_cloud_shade`, `volume_clouds` | `sky_volume/volume.wgsl` | uniform 1, `air_map`, `cloud_shade_map`, `cloud_map` |
| `SWAY`, `TRACK` | `sway`, `track_blend` | `nature/surface.wgsl` | uniform 2, `track_maps` |
| `PLANTS` | `plant_shade` | `surface.wgsl` | |
| `GROUND`, `LAKE` | `ground_cover`; `lake`, `lake_light` | `ground/surface.wgsl`, `ground/lake.wgsl` | uniform 3, `ground_cells`, `ground_maps` |
| `LAMP_SHADOWS`, `DARKNESS`, `CAB_LIGHT` | `lamp_shade`, `darkness`, `cab_ambient`, `cab_reflection`, `cab_share` | `lamps/surface.wgsl` | uniform 4, `lamp_shadow_maps`, `dark_maps`, `cab_map` |
| `GLASS` | `glass` | `windscreen/surface.wgsl` | uniform 5, `glass_maps` |
| `CONTACT` | `contact_of_sun`, `contact_of_lamp` | `contact/surface.wgsl` | `scene_depth`, `Frame::contact` |
| `GLOBE` | `on_globe`, `off_globe` | `common.wgsl` | `Frame::lens` |
| `LINE_DUST` | `dusty` | `dust/amount.wgsl`, `dust/surface.wgsl` | `Uniform::LineDust`, `Frame::line_dust` |
| `RAYS` | `ray_roughest`, `ray_reflection` | `rays/surface.wgsl` | none; the group `RAYS` |

The fog function serves transparent things too. A buffer of zeros must mean "nothing": it is
what the shaders see while an effect is not on. An effect declares its own uniform buffer in its file:
`@group(1) @binding(3) var<uniform> ground_data: GroundData;`.

Groups of every program of the scene (`src/layouts.rs`): 0 `FRAME`, 1 `EFFECTS`, 2 `VIEW` (of a map of shadows, or the place of a
section), 3 `OWN` (the material for models). On a device made with `GpuOptions::rays` the third one is `RAYS` in all programs which don't ask for
`VIEW`; without it no program and no layout has a word of rays. They go from the one which changes the least to the one which changes the most: `wgpu`
binds all groups after a changed one again, and with the material before the effects a frame took up to 4 % longer. It also looks at
each buffer whose size the layout does not name again for every draw, so all are named; the buffer of an effect has 16 KB
(`slots::uniform_buffer`). A material has three free numbers for effects, `MaterialDesc::effects`.

The fragment stage reads 5 + 15 + 6 = 26 textures, 7 samplers, 9 uniform and 2 storage buffers, the vertex stage 6 storage buffers
of the 8 every card has; a test counts them. More than 16 textures are not promised by WebGPU, though every card for DirectX 12,
Vulkan on a computer or Metal takes them. A card which does not (`Gpu::takes_effects`) gets the files of `shaders/nothing`, whose
functions must have the same heads as the real ones: a test compares them. `GpuOptions::modest` makes any card such a one.

### A scenery on a globe

With `Settings::globe` and a radius in `Frame::globe` the vertex programs of ground, rails, models, people, wires and lamps lay each corner on a
globe around the camera (`src/globe.rs`): under the camera nothing changes, and a place `d` away lies `d² / 2r` lower. The application goes on giving
places on the plane, and things which lie on each other stay so. Culling and the pyramid of the depth count with the same places.
`Sky::north` turns the sun, the moon and the stars to the north of the globe. Blades of grass, particles, the maps of what is over the ground near
the camera and the normals stay as on the plane, where the difference is less than a centimetre or half of a degree. `tests/far.rs`.

### Adding an effect

1. Fields in `<Name>Settings` with a value for each level in `of`, brought into range in `checked`; fields in `<Name>Input` for what the
   application says. Both are parts of `Settings` and `Frame` already, and empty input means that nothing happens.
2. `needs` gives the needs when the settings switch the effect on. `set` makes the pipelines (`pipelines::make` with
   `Kind::opaque` or `Kind::sprite` for the passes of the scene, anew when `Setup::anew` says so) and drops everything when it is off.
3. The places, as many as it needs. Pictures for the surfaces go into `Slots` in `bind`, with a buffer from `slots::uniform_buffer`.
4. A `Program` for each shader, listed in `PROGRAMS`, so that the tests check it; the switched functions in the prepared files. Uses of
   new pictures are guarded by the switch.
5. Its passes are timed under its name; `Work::timers` gives parts names of their own. `examples/frame-time.rs` prints them.
6. Tests of pictures by numbers in its test file; in-crate ones can use the scenes too (`src/effects/tests.rs` does).

## Differences from the original

- Shade on a clear day is less blue (`SHADE_GREYNESS` in `sky/light.rs`).
- Fog takes its colour from the near part of the way, so that land and sky meet without a stripe.
- The exposure, the clusters, the cascades and the font are our own.
- Parts of a thing moved by textures share its moment, which goes by the place of the instance, not of the submodel.

## The frame as upscalers need it

DLSS, FSR, temporal anti-aliasing, ray reconstruction and frame generation (`src/between`) are steps G2 to G6 of `docs/PLAN.md`,
section 7.1. They shape the frame, so the core is built for them from the first day:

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
  screen-space effects need them), also with several samples a pixel.

The C++ does the same: `rendering/vulkan14/vulkan14dlss.h`, `vulkan14fsr.h` and `rendering/common/temporalaa.h` list the exact inputs.

What of it is there: all of the above but the two libraries. `upscale::Upscaler` is the trait, `PlainScale` and `TemporalAa` the first
two; `Settings::surface_targets` switches the normals, the albedo and the roughness on; `Renderer::pictures` gives the pictures of
the last frame. `Gpu` is the only place a device is made in.

What effects need besides, kept only if one asks for it (`Needs`, in the crate `kept.rs`): the depth and the colour before the
transparent things, the latter with softer levels, and a pyramid of the depth of this frame and of the last one (red the farthest,
green the nearest of a square of pixels). `Renderer::pictures` shows them too.

## Looking at it

```text
cargo run -p rsz-render --example gallery -- <folder>                       scenes made in code
cargo run -p rsz-render --example view-model -- <model.e3d> <picture.png>   any model of the installation in RSZ_MASZYNA_DIR
cargo run --release -p rsz-render --example frame-time -- 2000 1920x1080    frame times of all levels of quality and of each pass
```

None opens a window. Pictures of models show the work of others: they never go into the repository. With `RSZ_RENDER_PICTURES` set to a
folder the tests leave theirs there. Without a graphics card the tests which draw pass with a message; `WGPU_BACKEND=dx12` tries the
other interface. Tests on an installation are ignored by default: `cargo test -p rsz-render -- --ignored`.

Frame times at 1920x1080 on a Radeon RX 9070 XT under Vulkan, milliseconds of the processor / with waiting for the card, medians. Other
programs were running, and the card changes its clock, so they vary from run to run. They are of optimised builds: the tests without
`--release` check so much that the 2000 vehicles take 28 / 48 ms at Low there.

| Quality | 2000 instances of code-made models, 17.8 M triangles, 200 lamps, rain | 2000 real vehicles, 22 to 40 M triangles |
| --- | --- | --- |
| Low | 0.9 to 2.7 / 3.5 to 7.1 | 2.4 to 7.0 / 6.9 to 13.0 |
| Medium | 1.6 to 4.0 / 6.2 to 13.6 | |
| High | 2.5 to 4.7 / 8.6 to 16.3 | 5.4 to 13.2 / 15.7 to 29.6 |
| Ultra | 2.6 to 4.9 / 9.5 to 18.4 | |

### What the effects cost together

Milliseconds of the card alone at 1920x1080 (Low draws at 1536x864), without the effects / with all those of the level, and how many times as long
that is. Medians on a Radeon RX 9070 XT under Vulkan on a quiet card, both drawn in turn in one program
(`frame-time -- 300 1920x1080 --only=high --weather=rain --effects=none,all`). "Busy" is the scene of the table above, "open" the same with 300 things on bare
ground, where nearly all there is are the effects.

| Quality | Busy, clear | Open, clear | Open, rain | Open, snow |
| --- | --- | --- | --- | --- |
| Low | 2.72 / 2.72, 1.00 | 0.81 / 0.82, 1.02 | 0.82 / 0.84, 1.02 | 0.82 / 0.84, 1.02 |
| Medium | 5.22 / 5.84, 1.12 | 1.65 / 2.22, 1.35 | 1.66 / 2.43, 1.46 | 1.66 / 2.47, 1.49 |
| High | 6.73 / 8.38, 1.25 | 2.03 / 3.37, 1.66 | 2.02 / 3.65, 1.80 | 2.06 / 3.68, 1.79 |
| Ultra | 8.29 / 10.92, 1.32 | 2.38 / 4.74, 1.99 | 2.39 / 5.14, 2.15 | 2.43 / 5.15, 2.12 |

High was measured with 96 steps of the rays; it has 48 now, which spares more where much is wet.

So High keeps to 1.3 times in a full scene and not in an empty one: the clouds, the reflections, the occlusion and what they read take 1.3 to 1.6 ms
whatever stands there. At 2560x1440 the open scene takes 4.73 ms in clear weather and 5.18 in rain.

What was found to be drawn or worked out for nothing, and is not any more:

- Rays for the reflections of every dull surface. They begin where at least 1.2 % of the surroundings is mirrored. With dull paint all over that took 1.2 ms at 2560x1440.
- Half of the steps of those rays at High: 0.08 % of the pixels of a wet scenery differ visibly. In the game the rays were 2.0 of the 2.1 ms a storm
  cost in `td` at 2560x1440.
- All pictures were brought from many samples to one before the transparent things and again after them, and the depth a third time: 0.9 ms with
  eight samples at 1920x1080. It is 0.2 ms now, and 0.15 ms more while something is seen through a wet window.
- Far shadows, the glow, the copy for reflections and drops, the search for hidden things, the light in the cab and the shadows of lamps in every
  frame or every few frames. At 250 frames a second they are as new as at 60 now.
- Maps of the shadows for the headlights of trains half a kilometre away, at noon too: 0.35 ms for two of them.
- The commands of a frame were finished on the thread which draws, 1.9 ms for 1500 draws. Three threads finish them, part by part, while the next
  part is recorded, and a scene of more than 200 batches is cut in two for them. With `Renderer::set_overlap` the last part is finished and given
  to the card while the application prepares the next frame. Whoever reads a picture then asks `Renderer::read`, or `Renderer::settle` before.
- One program for all kinds of surfaces, which asked for each feature at every pixel. `kinds.rs` makes programs for what is known of a surface, in
  the background; until one is there the general one draws. With the next three points and two smaller ones the card needs 0.2 to
  0.7 ms less for a frame.
- All 32 bytes of a corner for the early depth and the shadows, which need its place alone: the places are a stream of their own now. It takes a
  third more memory for the triangles.
- The whole picture copied for water. It is only the part in which water is seen.
- Counters which `naga` puts into every loop of a shader. A test shows that all loops of ours come to an end.
- Clouds and fog of the view in every frame. They are made some sixty times a second and moved with the camera in between: 0.2 to 0.3 ms.
- Buffers of its own for each model, bound for every thing. `geometry.rs` keeps the corners of many models in a page.
- Fog in depth in clear air, where the formula gives the same light (over about 10 km of sight without rain, ground fog, beams or dust).
- The scenery seen from above, by the dark places tile after tile and by the ground every 5 s, though nothing had changed. Both look again when
  something arrives or goes, else seldom. Their pictures stay two: they differ in size, place and what counts as open.
- Two passes for the opaque and the transparent things at Low, for the search for hidden things. It comes at the end of the scene now.
- Medium has no ambient occlusion: it needs all triangles twice, which weak cards take worst. Contact shadows are for Ultra: eight steps towards the sun alone took 0.25 ms at
  2560x1440.

What was tried and gave nothing: triangles in the order of the card's cache with equal corners put together (0.01 ms), no depth written by solid
things (0.003 ms), `multi_draw_indexed_indirect` (slower than one draw after another with few draws of each material), and leaving out things
whose shadow falls out of the view (1 %).

Two builds are compared by drawing their frames in turn in one program: single runs differ by more than what is to be found.

## Missing

- **Never measured on integrated graphics**: there was none. The software adapter of Windows draws 20 instances at 320x180 in 38 ms at
  Low, which only shows that it works there.
- What each effect lacks is in its README. Shadows and light of the surroundings by ray tracing, ray reconstruction and DLSS on a real card are for later.
- Ice on wires, and wires that sway by themselves.
- Levels of detail change at once unless the application fades with `Instance::presence`.
- Finding the thing under the mouse: the application does it with the geometry of `rsz-model`.
- Several views: all have the same settings and share the maps of the shadows when they are taken within 20 m. A view farther away draws maps
  for the sun and the strongest headlights of its own; dark places and shadows of the other lamps stay those around the first camera.
  Give a view in each frame: with pauses its moving things have a movement of one frame in a history of several. No OpenXR here: that is
  `rsz-xr`.
- The guard against crashes of drivers can't catch the fault itself, as the original does with the compiler of Microsoft: the game goes down
  once, and is told the next time. The pipelines for the format of a window are not guarded.
- Components of EU07M models but the lamps (springs, variants).
- The memory of the card under Metal is what the system recommends (`recommendedMaxWorkingSetSize`): compiled for the Mac, never asked there.
- Animals have no number of their own, so when one of several comes or goes, the others may get a wrong movement for a frame.
- Far terrain, macOS (the tests write the shaders for Metal, but there was no Apple computer to run them).
