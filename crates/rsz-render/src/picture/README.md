# Clean picture

What is worked out from the picture itself. Everything is a field of `Settings::picture`; `PictureSettings::nothing()` has all of it off.

```rust
let settings = Settings {
    picture: PictureSettings {
        motion_blur: 0.01,                      // the shutter is open for a hundredth of a second
        white: WhiteBalance::WARM,
        ..PictureSettings::of(Quality::High)
    },
    ..Settings::of(Quality::High)
};
let carried = [Carried { id: 7, transform: vehicle, centre: Vec3::Y * 2.0, half: Vec3::new(1.5, 2.1, 8.0) }];
let frame = Frame { picture: PictureInput { carried: &carried }, ..frame };
```

| | Low | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Hidden things left out (`hide_covered`) | on | on | on | on |
| Occlusion: directions x steps to each side | off | 2 x 3 | 3 x 4 | 4 x 6 |
| Reflections of the scene: steps of a ray | off | off | 96 | 160 |
| Motion blur, fringes, white balance | off | off | off | off |

## How

- **Occlusion** (`occlusion.rs`, `occlusion.wgsl`): the ground truth ambient occlusion of the original at half of the size, from the early
  depth. It goes into the light of all sides only, never over the sun, the lamps or the fog, with the light which comes back from
  bright walls. What is not in the early depth, like glass, gets none. A cab takes half of it (`occlusion_inside`).
- **Reflections** (`surfaces.rs`, `surface.wgsl`): a ray through the pyramid of the depth, from the shaders of the surfaces. Wet ground,
  paint, polished floors and the varnish of physical materials mirror the picture of the last frame, brought to where things were
  then; glass and water, which are drawn later, mirror that of this frame. What the picture does not hold comes from the sky, softly at the edges.
  Rough surfaces look into softer levels. The original goes in even steps of 16 to 64 with noise, which temporal anti-aliasing has to hide; ours
  finds the same without noise, so it is right with many samples a pixel too.
- **Hidden things** (`occluders.rs`, `occluders.wgsl`): the card makes a small map of the farthest depth, the processor gets it one to three
  frames later and leaves out what is behind it, before anything is worked out for it. How nothing comes into view late is told
  at the top of the file. Each hidden thing is drawn all the same once in 61 frames, so that its textures are there when it is seen.
  Shadows and lamps of hidden things stay. Where fewer than one of 20 things is hidden, as in open country, it rests and looks again once a
  second.
- **Motion blur** (`lens.rs`, `blur.wgsl`): along the fastest movement around a pixel, with regard to what is before what; a cab stays sharp.
- **Fringes and white balance** (`lens.rs`, `lens.wgsl`): one pass. `WhiteBalance::WARM` is what the original has by default.
- **Exposure**: it was a histogram already (`exposure.wgsl`), with the numbers of the original. The only difference is that ours is
  held within its limits before the eye gets used to it, not after, so it does not wait at a limit. Nothing was changed.

A card which takes too few textures for the effects (`Gpu::takes_effects`) has no occlusion and no reflections of the scene; the rest works.

## What it costs

Milliseconds of the card at 1920x1080 on a Radeon RX 9070 XT under Vulkan, medians of `what_it_costs`: a wet street in which the
ground and every wall mirror, which is the worst case for reflections. Other programs were running.

| | Low | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| The frame without any of it | 0.51 | 1.64 | 1.93 | 2.54 |
| Hidden things left out | +0.15 | +0.18 | +0.17 | +0.17 |
| Occlusion, with the early depth | off (+0.18) | +0.21 | +0.29 | +0.42 |
| Reflections, with the early depth | off (+0.96) | off (+1.46) | +1.73 | +1.68 |
| Motion blur, if chosen | +0.49 | +1.60 | +1.65 | +1.66 |
| Fringes and white balance, if chosen | +0.10 | +0.10 | +0.10 | +0.10 |
| **As the level has it** | **+0.15** | **+0.36** | **+2.13** | **+2.16** |

In brackets is what the smallest useful setting would cost there. The early depth is cheap in that street but costs 1.5 to 1.9 ms with the
17 million triangles of `examples/frame-time.rs`; the passes of the occlusion alone take 0.09 to 0.19 ms there.

Leaving out hidden things takes the processor 0.3 to 0.5 ms for 3000 things. With 7.9 million triangles hidden behind houses it saves the
card 0.8 to 0.9 of 4 to 5 ms (`what_hiding_saves`). So it pays where the card is the limit and much is hidden; where the processor is the
limit, `hide_covered: false` is faster. It was not measured on a weak card, on which triangles weigh more.

```text
cargo test --release -p rsz-render --test picture -- --ignored --nocapture
```

## Missing

- What moves by itself and is mirrored is a frame behind unless it is told in `carried` (at most eight boxes, the nearest ones).
- Reflections show only what is in the picture. Ray tracing, which fills the rest in the original, comes with step G5 of the plan.
- With a render size that changes from frame to frame the picture of the last frame is lost at each change, and so are the
  reflections on opaque things for that frame.
- Transparent things, wires and particles are not mirrored.
- The surfaces have one number for the occlusion of the light and of the reflection; the original works out two.
- Cab screens take the white balance like everything else; the original gives them their colours back.
- A thing which stood still and is taken away hides what is behind it for one to three frames more.
- Hidden things are looked for on the processor alone: nothing is culled on the card, and shadow maps draw what they always drew.
- No contact shadows of the sun, no depth of field.
