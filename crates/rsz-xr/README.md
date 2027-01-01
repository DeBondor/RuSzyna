# rsz-xr

Headsets for virtual reality and their controllers over OpenXR, in the place of MaSzyna's OpenVR (`vr/vr_interface.*`, `vr/openvr_imp.*`,
`openvrconfig/*`). The game plays with it since `rsz_app::xr`.

**None of this was ever tried with a headset or with a real runtime of OpenXR.** There was none. All of it was played with the stand-in
below; the calls into the runtime were only compiled.

## What there is

- **No OpenXR is needed to build or to start the game.** The loader (`openxr_loader.dll`, `libopenxr_loader.so.1`, `.dylib`) is looked for
  when the player wants a headset (`openxr` with the feature `loaded`). A missing loader, runtime or headset is an `UnavailableReason`.
- **`HeadsetSystem`**: a runtime with a headset, before there is a graphics device. It is the `rsz_render::DeviceMaker` of
  `GpuOptions::maker`, because the runtime has a say in it: with Vulkan it makes the instance and the device itself
  (`XR_KHR_vulkan_enable2`), with Direct3D 12 it names the card by its LUID (`XR_KHR_d3d12_enable`). When the card it wants isn't there the
  device is made as without a headset, and the session is refused with a reason.
- **`Headset`**, what the game needs of one: poses and uneven fields of view of both eyes, controllers, targets to draw into or textures to
  copy from, hidden areas (`XR_KHR_visibility_mask`), the middle of the view, the height of the seat, haptics. `OpenXrHeadset` is a real one.
- **`Lifecycle`**: what becomes of a session, apart from the calls into the runtime. Taken off and put on again (`XR_EXT_user_presence`, or the
  state of the session where the runtime lacks it), stopped and begun again, lost for good.
- **`HiddenAreas`**: what the lenses hide, by the field of view each eye really has. It is made anew when the runtime has another mask or angle.
- **`MockHeadset`**, the stand-in: poses and buttons of a `PoseScript` (JSON), or one after another by `show_frame`, things that happen to the
  session by `happen`, and real textures for both eyes.
- **The table of the controllers** is `rsz_input::xr` (`m_buttonbindings` of `vr/openvr_imp.cpp`).

## Unsafe code

`src/openxr_backend.rs` and its folder allow `unsafe_code` to load the library of the loader and to hand Vulkan and Direct3D 12 handles between
the runtime and `wgpu::hal`. No other module has any.

## Tests

They load no loader and start no runtime: "nothing found" is an empty folder. `Lifecycle`, `HiddenAreas` and the choice of the card (by a LUID, in
a made-up list) are tested without OpenXR. A device of Vulkan which somebody else made is wrapped and drawn with on the card of the computer, with a
stand-in for the runtime in `vulkan.rs`. The whole game is played with the stand-in in `crates/rsz-app/tests/headset`.

## Missing

- **A try with a real headset**: the session, the swapchains, the actions and their bindings, the masks and the haptics of `OpenXrHeadset`.
- On Windows `openxr_loader.dll` of Khronos should lie beside the game, for a runtime need not install it: a release has it only when it is made
  with `cargo xtask dist --openxr-loader <file>`.
- On macOS there is no headset: no runtime takes Metal.
- DLSS and a headset with Vulkan exclude each other, since each wants to make the device.
- Models of the controllers (`XR_FB_render_model`): they are a beam with a dot.
