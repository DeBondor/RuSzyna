// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/vr_interface.h, vr/openvr_imp.cpp
//! Virtual reality headsets and stereo rendering over OpenXR.
//!
//! `rsz-xr` replaces MaSzyna's OpenVR/OpenGL backend with OpenXR loaded dynamically at run time
//! (`openxr` `loaded` feature, no OpenXR SDK or C compiler required to build or start the game).
//! Graphics interop connects to `rsz-render`'s `wgpu` device through `wgpu::hal` on Vulkan and
//! (on Windows) Direct3D 12.
//!
//! Everything outside the OpenXR driver works through the [`Headset`] trait so tests and
//! machines without VR hardware use [`MockHeadset`], driven by poses from a [`PoseScript`] file.
//!
//! The order of the start: [`HeadsetSystem::find`] asks the runtime, [`rsz_render::GpuOptions::maker`] makes the graphics device as the
//! runtime wants it, and [`OpenXrHeadset::open`] begins the session.
//!
//! **Unsafe code:** `openxr_backend.rs` with its folder allows `unsafe_code` strictly for loading the dynamic
//! OpenXR loader library and bridging raw Vulkan / Direct3D 12 swapchain handles with
//! `wgpu::hal`. All other modules forbid `unsafe`.

pub mod hidden;
pub mod lifecycle;
pub mod mock;
pub mod openxr_backend;
pub mod script;
pub mod seat;
pub mod types;

pub use lifecycle::{Lifecycle, RuntimeState, SessionCall, SessionEvent};
pub use mock::{MockHeadset, SubmittedFrame};
pub use openxr_backend::{HeadsetSystem, OpenXrHeadset, loader_library_name};
pub use rsz_input::xr::{
    ControllerRay, ControllerState, Hand, HapticCue, POINTER_LENGTH, XrButton, XrInput, XrPickRequest,
    xr_control, xr_control_names,
};
pub use script::{
    ControllerSpec, DEFAULT_IPD, DEFAULT_PERIOD_NS, FovSpec, MAX_MASK_VERTICES, MAX_SCRIPT_BYTES,
    MAX_SCRIPT_FRAMES, PoseScript, PoseSpec, ScriptError, ScriptFrame,
};
pub use seat::{SEAT_HEIGHT_LIMIT, SeatFrame};
pub use types::{
    Eye, EyeInfo, EyeTargets, EyeView, Fov, FrameInfo, GraphicsApi, HapticPulse, HeadsetInfo, HiddenAreaMesh,
    PointerMesh, SessionState, UnavailableReason, XrError, pointer_ray_mesh,
};

use rsz_render::Gpu;

/// A stereo VR headset: real OpenXR hardware ([`OpenXrHeadset`]) or a scripted test stand-in
/// ([`MockHeadset`]).
///
/// Frame loop order:
/// 1. [`Headset::begin_frame`] waits for the display timing, polls session events, and returns
///    eye poses, asymmetric FOVs, session state (including taken-off and lost-session), and
///    controller rays/buttons.
/// 2. If `frame.should_render`, either call [`Headset::acquire_targets`] and draw both eyes with
///    `rsz_render::Renderer::render_views` followed by `renderer.settle()` and
///    [`Headset::end_frame`], OR draw to offscreen textures and call [`Headset::submit_textures`].
/// 3. If `!frame.should_render`, skip 3D rendering and still call [`Headset::end_frame`] so the
///    OpenXR frame loop stays alive. The order of the calls is the same while the runtime takes no frames at all.
///
/// It is [`Any`](std::any::Any), so that a test gets at the [`MockHeadset`] it gave to the game.
pub trait Headset: std::any::Any {
    /// Static runtime, device, and eye metadata.
    fn info(&self) -> &HeadsetInfo;

    /// Most recently observed lifecycle state of the session.
    fn state(&self) -> SessionState;

    /// Recommended render target size and sample count for one eye.
    fn eye_info(&self, eye: Eye) -> EyeInfo;

    /// Peripheral occluded area mesh in NDC `[-1, 1]` for one eye, if exposed by the runtime.
    fn hidden_area_mesh(&self, eye: Eye) -> Option<&HiddenAreaMesh>;

    /// Vertical seat-height adjustment in metres (`+Y` up).
    fn seat_height(&self) -> f64;

    /// Sets the vertical seat-height adjustment in metres (clamped to `[-0.6, 0.6]`).
    fn set_seat_height(&mut self, metres: f64);

    /// Adjusts seat height by `delta_metres` (`+` up, `-` down).
    fn adjust_seat_height(&mut self, delta_metres: f64);

    /// Recenters the seated origin to the current head position and horizontal yaw (keeping pitch
    /// and roll level with gravity).
    fn recenter(&mut self);

    /// Synchronizes with the headset display clock, polls runtime events, and returns poses and
    /// controller states for the predicted display time.
    fn begin_frame(&mut self) -> Result<FrameInfo, XrError>;

    /// Acquires swapchain texture views for both eyes so `rsz-render` can draw directly into them.
    /// Returns `Ok(None)` when the frame should not be rendered or the headset has no GPU targets.
    fn acquire_targets(&mut self) -> Result<Option<EyeTargets>, XrError>;

    /// Copies two externally rendered eye textures into the headset swapchains and ends the frame.
    fn submit_textures(&mut self, gpu: &Gpu, textures: [&wgpu::Texture; 2]) -> Result<(), XrError>;

    /// Releases any acquired swapchain images and submits the current frame to the compositor.
    fn end_frame(&mut self) -> Result<(), XrError>;

    /// Triggers haptic vibration on a controller.
    fn vibrate(&mut self, hand: Hand, pulse: HapticPulse) -> Result<(), XrError>;

    /// Stops any active haptic vibration on a controller.
    fn stop_haptics(&mut self, hand: Hand) -> Result<(), XrError>;
}
