# Frame generation

Makes a picture between two drawn ones, so that a screen gets two for each frame (`Settings::frame_generation`). It is the frame interpolation of AMD's
FSR 3.1 (FidelityFX SDK 1.1.4, MIT), written anew in WGSL from the published HLSL. It is a port and not AMD's library.

## The way of a frame

1. The frame is drawn as always, but the last step (tone, sharpening) goes into a picture of our own, **without the interface**.
2. `widen`: the movement and the depth of the nearest thing around each pixel, and where that thing was in the last frame.
3. `spread`: each pixel goes half of its way back. That gives the depth half a frame ago and the field of the movements there. Where a moving thing
   uncovers what is behind it, the field gets entries of a lower rank.
4. `coarser`: smaller levels of the field, out of what is known. Gaps are filled from them.
5. `look`: whether what is at a pixel was hidden in the last picture or is hidden in the new one.
6. `make`: both pictures moved half of the way towards each other, each only where it is free.
7. `coarser` again for the picture, and `lay` fills what neither picture knows while it lays the made picture on its page.
8. The interface is drawn on both pages, as it is. It is never interpolated.

`Renderer::pair` gives both pages for the next frame; `Renderer::show_page` lays one on the picture of a window. When they are shown is the
application's task (`pace/pairing.rs` in `rsz-app`).

Nothing is made after a cut, for the first frame, and when the size changed: the drawn page is there alone then.

## What differs from AMD's

- **No optical flow.** AMD searches the two pictures for movements which the game doesn't tell. It was tried on real pictures of 960x540 with AMD's
  pyramid, search and filter: where only shadows move, which nobody tells, it gains 1.8 dB (38.4 to 40.2); its colours alone are 4.5 to 14 dB worse than
  those by the movements told in the other scenes. The search of its finest level alone took 2.7 ms at 3840x2160 on a Radeon RX 9070 XT
  (1.0 to 1.4 ms at 1920x1080), as much as all the rest together.
- Instead, a place is taken as standing still on the screen where both pictures agree about that better than about the movement told: dirt on a
  pane with a train behind it. AMD does the same with its flow, but compares the directions of the colours of one pixel; here it is the distance of
  five around it. That gave 39.2 instead of 38.0 dB behind a dirty pane, and the distance of one pixel alone cost 3.8 dB at a fence.
- No swap chain and no thread of its own, no picture of the interface to take apart, no black bars and no field of a distorting lens.
- One pass of the card for each level of the smaller pictures instead of AMD's single pass for all. Every card of the lowest level can run it.
- The field is a buffer of two numbers for each pixel instead of two textures, as WGSL has atomic numbers only in buffers.
- The movement is that of the scene, as the rest of the renderer has it: in shares of the picture, from the new place to the old one.

## Apple's way

With `Settings::metalfx_frames` the frame interpolator of MetalFX (`MTLFXFrameInterpolator`, macOS 26) makes the pictures on a Mac: `metalfx.rs`. It takes
the place of the steps 2 to 7 and gets what they get, and what the C++ program gives it (`vulkan14metalfx.mm`): both pictures without the interface, the depth and
the movement of the new one, the jitter, the field of view. It is used only where it is chosen. The library is looked up while the game runs, so nothing
of it is needed to start.

Ours takes its place where the system or the card lacks it, once it has failed, and for the first three pictures after a cut, for another size and after frames
before which none was wanted: Apple's gives back the drawn picture then, until it knows enough. That was measured, its documents don't tell.

Apple M4, macOS 27.3, decibels against the picture truly drawn for that moment (480x270, 30 frames a second, four samples; `tests/between.rs`), and what
it costs the card in milliseconds:

| | Wires | Fence | Train | Rain | Glass | Cab | Shadow | 1920x1080 | 3840x2160 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Ours | 38.8 | 40.6 | 33.5 | 34.1 | 39.8 | 38.7 | 38.6 | 1.4 to 1.5 | 4.9 to 5.2 |
| MetalFX | 38.8 | 35.9 | 33.1 | 32.4 | 39.4 | 38.5 | 38.6 | 1.0 | 2.8 to 3.1 |

So it is a third to two fifths cheaper and nowhere better. In the fence and between the windows of the train it leaves small wrong spots. With temporal
anti-aliasing it is the same but for the train and the rain, where it is 3 dB worse. The jitter, the time between the frames and the far end of the
world made no difference in these scenes.

Seen with a window on the screen it was not: the Mac was locked. Both parts of MetalFX together went through 28 runs of a test without a failure, up to eight
renderers at a time, with cuts and other sizes all the time. What is told of failures of the scaler in the README of `upscaling` may hold for this, too.

Without the setting there is no program, no picture, no buffer and no pass, and the frame goes straight to its target as before.

## Missing

- Movements which the renderer doesn't tell: shadows, reflections, rain drops, textures which move. They stand still or go with what is behind them.
- NVIDIA's frame generation: the crate `dlss_wgpu` 7.0.0 offers super resolution and ray reconstruction only. Its bindings lack the helpers of the
  frame generation (`nvsdk_ngx_helpers_dlssg_vk.h`), it asks for no extensions of that feature, and the presents and Reflex markers it needs
  would have to go through Streamline or `VK_NV_low_latency2`, which `wgpu` 31 doesn't reach.
