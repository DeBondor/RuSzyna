# rsz-xr

Virtual reality headsets and hand controllers for RuSzyna over OpenXR, replacing MaSzyna's
OpenVR/OpenGL backend (`vr/vr_interface.*`, `vr/openvr_imp.*`, `openvrconfig/*`).

## What there is

- **Dynamic OpenXR loading (`openxr` 0.23.0, feature `loaded`):** the loader shared library
  (`openxr_loader.dll` / `libopenxr_loader.so.1` / `libopenxr_loader.dylib`) is searched at run
  time without any OpenXR SDK or C compiler during the build. Missing loaders return
  `Availability::Unavailable(UnavailableReason::LoaderNotFound { .. })` cleanly.
- **`Headset` trait:** availability and reason, per-eye render target sizes and asymmetric
  fields of view (`Fov::apply` feeds `rsz_render::Camera::of_slopes`), predicted-time stereo eye
  poses, swapchain submission (`acquire_targets` / `submit_textures` / `end_frame`), hidden-area
  visibility meshes (`XR_KHR_visibility_mask`), seated recentering (cancelling position and
  horizontal yaw while keeping pitch/roll level), vertical seat-height offset, controller rays
  and button states, haptics, lost-session detection, and headset taken-off detection
  (`XR_EXT_user_presence` and `SYNCHRONIZED` fallback).
- **Graphics interop (`wgpu::hal`):** wraps OpenXR swapchain images into `wgpu::Texture` /
  `rsz_render::Target` on Vulkan (`XR_KHR_vulkan_enable2` / `XR_KHR_vulkan_enable`) and Direct3D
  12 on Windows (`XR_KHR_d3d12_enable`).
- **Stand-in headset (`MockHeadset`):** plays back poses, controller inputs, hidden-area masks,
  taken-off states, and lost-session events from a JSON [`PoseScript`] file, with optional
  offscreen `wgpu` eye textures for two-eye `rsz-render` integration tests.
- **Controller button mapping (`rsz_input::xr`):** re-exported cab control table ported from
  `vr/openvr_imp.cpp` (`m_buttonbindings`) plus RuSzyna controls, ray picking request flow,
  touchscreen taps, repeat handling, and haptic cues.

## Unsafe code

`src/openxr_backend.rs` uses `#[allow(unsafe_code)]` solely to load the dynamic OpenXR loader
library (`openxr::Entry::load` / `load_from`) and to bridge raw Vulkan (`VkInstance`,
`VkPhysicalDevice`, `VkDevice`, `VkImage`) and Direct3D 12 (`ID3D12Device`,
`ID3D12CommandQueue`, `ID3D12Resource`) handles with `wgpu::hal`. Every other module forbids
`unsafe`.

## Tests

Tests never start a real headset runtime or load a system OpenXR loader:
- "No loader found" is verified by calling `probe_in_dir` on an empty temporary folder.
- Poses, recentering, seat height, controller cab commands, haptics, taken-off, lost session,
  and two-eye `rsz-render::Renderer::render_views` rendering are verified with `MockHeadset`.

## Missing

- **Never tried with a real VR headset or OpenXR runtime.** Neither Vulkan nor Direct3D 12
  OpenXR session creation has been run against real hardware; only compilation, format/error
  logic, and the no-loader path have been exercised on this machine.
- **OpenXR device creation hook in `rsz-render::Gpu`:** real Vulkan OpenXR runtimes may require
  instance/device extensions via `XR_KHR_vulkan_enable2` (`xrCreateVulkanInstanceKHR` /
  `xrCreateVulkanDeviceKHR`), and D3D12 runtimes require selecting the DXGI adapter matching
  `GraphicsRequirementsD3D12KHR::adapter_luid`. `rsz-render::Gpu` does not expose a hook for
  either yet.
- **Hidden-area mesh pre-pass in `rsz-render`:** `rsz-xr` exposes `HiddenAreaMesh` in NDC, but
  `rsz-render` does not yet draw a depth-prepass mask before the scene.
- **Per-view bloom in `rsz-render`:** `Post::blooms` is keyed by image size only, so two eyes
  of equal resolution share one bloom buffer on frames where bloom is spared.
- **Not yet wired into `rsz-app`:** camera eye loop, controller ray picking/drawing, desktop
  mirror blit, and 3D world-space VR UI quad remain to be connected in `rsz-app`.
- **Vendor controller 3D meshes (`XR_FB_render_model`):** only the procedural 2 m pointer beam
  from `vr/openvr_imp.cpp` (`pointer_ray_mesh`) is provided.
