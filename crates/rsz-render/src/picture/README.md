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
| Reflections of the scene: steps of a ray | off | off | 64 | 128 |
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
  Shadows and lamps of hidden things stay.
- **Motion blur** (`lens.rs`, `blur.wgsl`): along the fastest movement around a pixel, with regard to what is before what; a cab stays sharp.
- **Fringes and white balance** (`lens.rs`, `lens.wgsl`): one pass. `WhiteBalance::WARM` is what the original has by default.
- **Exposure**: it was a histogram already (`exposure.wgsl`), with the numbers of the original. The only difference is that ours is
  held within its limits before the eye gets used to it, not after, so it does not wait at a limit. Nothing was changed.

A card which takes too few textures for the effects (`Gpu::takes_effects`) has no occlusion and no reflections of the scene; the rest works.

## What it costs

COSTS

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
