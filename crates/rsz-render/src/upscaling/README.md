# Upscaling

How the picture gets from the size the scene is drawn at to the size it is shown at, and which size that is.

```rust
let settings = Settings {
    anti_aliasing: AntiAliasing::Temporal,          // without it the picture is only stretched
    render_scale: 0.67,                             // 1: anti-aliasing at the full size
    upscaling: UpscalingSettings {
        method: Method::Fsr,                        // Blend, Fsr, Dlss, MetalFx
        sharpness: 0.3,                             // 0 to 1
        frame_time: Some(16.0),                     // the size follows the load; None: it stays at render_scale
        least_scale: 0.5,                           // but not below this
    },
    ..Settings::default()
};
let offered = Method::Dlss.available(&gpu);         // for the menu; what isn't there is replaced by itself
```

| File | What it is |
| --- | --- |
| `mod.rs` | the settings, the choice of the upscaler |
| `fsr.rs`, `shaders/upscaling/fsr*.wgsl` | the upscaler of FSR 3.1 |
| `../upscale.rs`, `shaders/temporal.wgsl` | `Upscaler`, the plain scale, our own temporal anti-aliasing |
| `finish.rs`, `shaders/upscaling/sharpen.wgsl` | the sharpening after all of them (RCAS) |
| `resolution.rs` | the size that follows the load |
| `dlss.rs` | DLSS and DLAA, only with the feature `dlss` |
| `metalfx.rs` | the temporal scaler of MetalFX, only on a Mac |
| `compute.rs` | short ways to write compute programs |

## FSR

It is the upscaler of AMD's FSR 3.1.4, ported to WGSL from the sources of the FidelityFX SDK 1.1.4, which are under the MIT licence
(the notice is in `fsr.wgsl`). It is a port, not AMD's library, and AMD has nothing to do with it. The sources came with the crate
`sp-fidelity` 0.3.8 (MIT), an own port for wgpu 30, too old for us; it is not a dependency.

Where it differs from the original:

- One kind of input only: light without an upper end, a reversed depth without a far end, movement at the size of the scene, an
  exposure from outside. So there is no exposure of its own and no reactive mask made by itself: ours comes from the scene.
- The original makes two pyramids down to a pixel and reads three levels of one and one of the other. Those four are made in one step.
- The farthest depth around a pixel comes out of the original's loop as the pixel's own depth, so it is not looked for.
- New thin things are written to a picture of the size of the output there. Here the last step looks where they came from.
- Only formats every card can write; no half precision; the filter of the history is always the exact one.
- The outermost row and column of the history are used.

The bias of the textures is `log2(ratio)`, not AMD's `log2(ratio) - 1`, for all methods. With the latter Fsr was 0.4 to 4 dB worse in
every scene below and flickered more; with Blend that was not tried.

## The size that follows the load

`frame_time` is the time the **card** may work on a frame; a slow processor does not make the picture smaller. The scale goes in steps of
0.05 between `least_scale` and `render_scale`, by the middle one of 20 times. It shrinks after 6 frames when all are 30 % too long, and
grows a step after 90 frames which leave room for it. It needs the clock of the card (`TIMESTAMP_QUERY`); without one it stays at
`render_scale`. The size it has is in `Stats::drawn`. The first frame of another size takes 0.1 ms longer at 1920x1080.

## DLSS

```text
DLSS_SDK=<SDK 310.9.16>  VULKAN_SDK=<Vulkan SDK>  cargo build --features rsz-render/dlss     (clang is needed, too)
```

and `GpuOptions { dlss: true, .. }`, which makes the device with the extensions DLSS asks for, on Vulkan. NVIDIA's SDK has a licence which
whoever builds has to accept. It is not in the repository, and without the feature nothing of it gets into the build.

**It has never run.** It was compiled only against stand-ins for the bindings, written for that and not kept: that says that the types fit
the crate `dlss_wgpu` 7.0.0 and nothing more. To be looked at first when somebody has the SDK and a GeForce RTX:

- the sign of the jitter (the picture trembles or gets soft if it is wrong);
- DLSS records into a command buffer of its own, so the frame is cut in two before it: whether the times of the passes survive that, and
  what is drawn before it;
- `dlss_wgpu` lets NVIDIA's library look for updates of itself in the net when it starts, and write its log to the folder for temporary
  files. The player has to be told, or the crate changed;
- sizes which follow the load within a mode of DLSS.

## MetalFX

The temporal scaler of Apple's MetalFX (`MTLFXTemporalScaler`), which is a part of macOS from 13 on. It is used only where it is chosen, and FSR takes
its place where the system or the card lacks it, or once it has failed. It gets what it gets in the C++ program (`vulkan14metalfx.mm`): the jitter
in pixels of the scene, `y` down; the movement in shares of the picture, times the size of the scene; a reversed depth; the exposure. The mask
of what moves by itself is ours (macOS 14.4): wires and fences come 0.2 to 2 dB nearer with it. With the jitter turned round or left out every scene
gets 1 to 7 dB worse but for the fence at the full size, so its sign is right.

- The library is loaded while the game runs, so the game still starts on macOS 12.
- It records into a list of commands of its own (`Upscaler::apart`), which goes between two parts of the frame: `wgpu` allows nothing else.
- A scaler is made for a pair of sizes, in 70 ms, and forgets the last frames. With `frame_time` there is one for all sizes, which another size
  costs nothing. It is 0.4 to 1 dB less near.
- Only the first picture of a frame has it. Mirrors and windows beside it use FSR.
- On macOS 27 with an M4 a part of the work is done by the Neural Engine, and the library ends the program if that fails, or nothing is drawn
  any more. That was seen four times in some forty runs of the tests, which had eight renderers at a time and made a scaler anew while others
  worked. It was not seen again: not in sixteen runs of the tests as they are now, nor in some ninety which tried to bring it about with one
  to eight scalers, with other sizes all the time, and under load. The cause isn't known.

## Measured

Radeon RX 9070 XT, Vulkan. `cargo test -p rsz-render --test upscaling -- --ignored --nocapture` prints all of it.

Likeness to pictures with 16 samples in decibels (more is better) over six frames of moving scenes at 960x540, without sharpening:

| | Wires | Fence | Train | Rain | Text |
| --- | --- | --- | --- | --- | --- |
| nothing | 36.3 | 33.1 | 34.7 | 36.2 | 35.1 |
| 4 samples | 43.1 | 39.3 | 37.2 | 38.1 | 37.6 |
| Blend, full size | 33.1 | 32.8 | 35.1 | 35.2 | 37.8 |
| **Fsr, full size** | 38.0 | 34.6 | 36.7 | 36.9 | 38.3 |
| stretched, 0.67 | 34.2 | 30.0 | 26.2 | 27.3 | 28.9 |
| Blend, 0.67 | 32.1 | 30.0 | 31.1 | 31.4 | 35.5 |
| **Fsr, 0.67** | 34.3 | 30.6 | 31.1 | 31.8 | 36.6 |
| stretched, 0.5 | 32.5 | 27.1 | 24.1 | 25.2 | 27.1 |
| Blend, 0.5 | 29.9 | 27.8 | 29.8 | 30.4 | 34.0 |
| **Fsr, 0.5** | 32.8 | 28.4 | 29.1 | 30.1 | 34.0 |

- At the full size Fsr is better than Blend everywhere, by 0.6 to 5 dB. Smaller, it wins with wires, which Blend makes paler, by 2
  to 3 dB; elsewhere the two are within about 1 dB, and at half the size Blend is 0.7 dB nearer with a passing train.
- On a real locomotive at half the size Fsr kept gaps of doors and a ladder which Blend nearly lost, but drew the thin things on the roof and
  the edge of the shadow rougher than Blend. That was looked at, not measured.
- Four samples stay the best for edges, wires and fences when the card has the time. Flickering highlights,
  which samples don't help against, are not in these scenes.
- For the wires alone a smaller scene with Fsr is hardly better than plain stretching (it flickers less), and Blend is worse: the scene draws
  wires soft and a pixel wide already, and gives them no reactive mask. `out.reactive = alpha` in `shaders/lines.wgsl` gains 0.3 to
  0.7 dB there without more flicker; that file belongs to the core.
- Blend is better than it was before by up to 4 dB, with text by 0.3 to 0.4 (its range goes by the samples near the pixel now).

What it costs the card at 1920x1080, milliseconds, with a sharpness of 0.3, while other programs used the card (Vulkan, three
runs / DirectX 12, one run):

| | full size | 0.67 | 0.5 |
| --- | --- | --- | --- |
| stretched | 0 | 0.04 / 0.04 | 0.04 to 0.05 / 0.04 |
| Blend | 0.15 to 0.24 / 0.26 | 0.25 to 0.27 / 0.17 | 0.25 to 0.27 / 0.30 |
| Fsr | 0.41 to 0.52 / 0.75 | 0.47 to 0.57 / 0.54 | 0.41 to 0.51 / 0.56 |

On a Mac mini with an M4, macOS 27.3, without sharpening, decibels as above:

| | Wires | Fence | Train | Rain | Text |
| --- | --- | --- | --- | --- | --- |
| Fsr, full size | 38.4 | 34.7 | 36.7 | 37.5 | 38.3 |
| **MetalFx, full size** | 39.5 | 34.2 | 36.8 | 37.2 | 38.0 |
| Fsr, 0.67 | 34.9 | 30.6 | 31.1 | 32.3 | 36.8 |
| **MetalFx, 0.67** | 37.0 | 30.7 | 32.6 | 33.3 | 36.6 |
| Fsr, 0.5 | 33.3 | 28.4 | 29.2 | 30.5 | 34.4 |
| **MetalFx, 0.5** | 35.3 | 28.3 | 32.0 | 32.8 | 36.8 |

What a whole picture of the train takes the card there at 1920x1080 (the time of a single pass says little on a Mac), milliseconds:

| | full size | 0.67 | 0.5 |
| --- | --- | --- | --- |
| stretched | | 1.2 | 1.2 |
| Blend | 2.8 | 2.5 | 2.4 |
| Fsr | 9.0 | 6.3 | 5.5 |
| MetalFx | 4.1 | 3.2 | 2.7 |

The levels of quality set the method: Blend at Low, Fsr above. As all four levels take `AntiAliasing::None` or `Samples`, none of this
works or costs anything until the temporal anti-aliasing is chosen.

## Missing

- DLSS on a real card, see above; DLSS ray reconstruction; NVIDIA's frame generation (AMD's is in `../between`); XeSS.
- Integrated graphics but that of Apple, and cards of other makers, were not there to measure on.
- Shadows which move over still ground leave short trails: their movement is not known, and the search for changed light finds them late.
- Rain is not in the movement, only in the reactive mask, so it is a little softer than with samples.
- The history is kept in light before the exposure; a sudden jump of the exposure is not told to the upscalers.
