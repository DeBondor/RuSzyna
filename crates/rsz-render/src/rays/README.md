# Reflections by rays

Shiny trains, water, wet ground and glass show also what the picture hasn't: what is behind the camera, beside the picture or hidden in it.
Ported from `rendering/vulkan14/vulkan14raytracing.cpp` and `shaders/vk14/rt_reflections.glsl` of MaSzyna.

```rust
let (gpu, surface) = Gpu::for_window(window, &GpuOptions { rays: true, ..GpuOptions::default() })?;
if let Some(reason) = gpu.rays().reason() {
    println!("no rays: {reason}");              // the reflections of `picture` and the map of the sky stay
}
let settings = Settings { rays: RaySettings { on: true, ..RaySettings::nothing() }, ..Settings::of(Quality::High) };
let frame = Frame { rays: RayInput { vehicles: Some(vehicles), left_out: Some(own_train) }, ..frame };
```

**Off at every level.** Without `GpuOptions::rays` the device isn't asked for rays, and no layout, buffer or program has a word of them; with a device
which has them, `RaySettings::on` switches the effect as any other.

## Which cards

`Gpu::rays` tells: `There`, or why not. It takes ray queries, and 4096 textures in a list out of which each pixel may take another one. What wgpu
31.0.1 says for a Radeon RX 9070 XT:

| | Ray queries | List of textures |
| --- | --- | --- |
| Vulkan (driver 26.12.1) | yes | yes |
| Direct3D 12 | **no** | yes |

Under Direct3D 12 wgpu gives ray queries only with shader model 6.5, for which it needs the compiler DXC (`dxcompiler.dll`); what it uses without
further files, FXC, ends at 5.1. It was not tried with DXC.

## How

- **From the picture first.** What `picture` finds in the picture is as sharp and as well lit as the picture. Rays give the share it lacks, the
  map of the sky what the rays lack. With `PictureSettings::reflections` at 0 all comes from the rays. They begin at surfaces which are no rougher than
  `PictureSettings::reflection_roughness`, in the same program as the surface, at the full size.
- **What is mirrored** (`reach.rs`): all that touches a box of `range` metres around the camera, hidden or not, and nothing of it is
  farther than `scenery_range`, for vehicles `vehicle_range`. Each is as coarse as if it were 250 m farther away, no vehicle finer than at 100 m. Not: the vehicle the camera
  sits in, what is transparent, and what is lit as the inside of a cab.
- **Structures** (`structures.rs`): one for each part of a model, whatever the number of its things, made when the first is met: up to 96 and two million triangles
  a frame, the rest in the next ones. What follows bones has one of its own, made again in each frame within 100 m, up to 64 of them.
  What was out of reach for 1800 frames goes. Their bytes count in `Settings::memory_budget`.
- **The world** (`world.rs`): one structure over all of it, made anew in each frame.
- **What a ray meets** gets its texture with the tint, its own light, the light of the sky (where it is dark, less), the sun with the clouds, and
  shadows: from the maps of the shadows where they reach, else by a ray of 100 m towards the sun. Holes of leaves and fences are holes. Lamps don't light
  it and there is no fog over it, as in the original.

## What it costs

Milliseconds at 1920x1080 with the quality High on a Radeon RX 9070 XT under Vulkan, in drives of an installation. Rough: the smallest of two or
three short runs in turn, while other programs were at work.

| | Off | On |
| --- | --- | --- |
| A station in the rain, all ground wet (calkowo_osobowy, 1440 parts to meet): card | 5.1 | 7.5 |
| of that: opaque and transparent things; structures | 2.1; 0 | 3.6; 0.6 |
| the same: processor, the thread that draws | 2.5 | 3.1 |
| Open country on a dry day (baltyk_km): card | 2.8 | 3.1 |

On the card the structures take some 120 bytes a triangle and what is known of it 36 more; they come out of the same budget as textures and models.
The group of the rays comes before that of the material (`layouts.rs`): after it, wgpu went through all structures for each change of a material,
which took 14 ms of the processor at the station.

## Missing

- People made in code (`avatar`), the ground of heights, grass, wires and particles are in no reflection by rays.
- Trees don't sway there, and what is moved by textures (`vat`) stands as it is in the file.
- One reflection: a mirror in a mirror shows the texture of the second one.
- Reflections in the other pictures of a frame (`Renderer::render_views`) come from the picture and the sky alone, as in the original.
- wgpu 31 can't change a structure, so what bends is made anew, which takes longer. It can make structures smaller after they are made; that isn't used.
