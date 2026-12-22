# rsz-render

The renderer on `wgpu`, camera-relative. This file holds the requirements of the lead for whoever writes the crate; replace
it with the real README when the crate is done, and keep the section "The frame as upscalers need it".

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
