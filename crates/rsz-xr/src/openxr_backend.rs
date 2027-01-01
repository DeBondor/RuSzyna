// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp, openvrconfig/openvr_actions.json, openvrconfig/bindings_knuckles.json
//! OpenXR runtime backend using dynamic loader discovery (`openxr` `loaded` feature) and
//! Vulkan / Direct3D 12 swapchain interop through `wgpu::hal`.
//!
//! Nothing of OpenXR is linked at build time: the loader shared library is opened at run time
//! only when VR is requested, so the simulator builds and starts on computers without OpenXR.
//! On Apple's systems `wgpu` has no Vulkan and no runtime knows Metal: a headset is refused there.

#![cfg_attr(target_vendor = "apple", allow(dead_code, unused_imports))]

use std::path::Path;

use ash::vk::Handle as _;
use glam::{DQuat, DVec3};
use openxr as xr;
use rsz_core::Pose;
use rsz_input::xr::{ControllerState, Hand};
use rsz_render::Gpu;

use crate::Headset;
use crate::seat::SeatFrame;
use crate::types::{
    Availability, Eye, EyeInfo, EyeTargets, EyeView, Fov, FrameInfo, GraphicsApi, HapticPulse, HeadsetInfo,
    HiddenAreaMesh, SessionState, UnavailableReason, XrError,
};

/// Platform filename of the Khronos OpenXR dynamic loader library.
pub fn loader_library_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "openxr_loader.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libopenxr_loader.dylib"
    }
    #[cfg(target_os = "linux")]
    {
        "libopenxr_loader.so.1"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        "libopenxr_loader.so"
    }
}

/// Loads the OpenXR dynamic loader from an explicit directory (never consulting system paths).
///
/// Used both for bundled/custom loaders and for tests verifying the "no loader found" path
/// against an empty directory without ever starting a system VR runtime.
#[allow(
    unsafe_code,
    reason = "openxr::Entry::load_from opens the dynamic loader shared library at run time"
)]
fn load_entry_from_dir(dir: &Path) -> Result<xr::Entry, UnavailableReason> {
    let path = dir.join(loader_library_name());
    if !path.is_file() {
        return Err(UnavailableReason::LoaderNotFound {
            searched: path.display().to_string(),
            detail: "library file does not exist".into(),
        });
    }
    // SAFETY: `path` points to a user-provided or bundled OpenXR loader shared library.
    unsafe { xr::Entry::load_from(&path, &()) }.map_err(|err| UnavailableReason::LoaderNotFound {
        searched: path.display().to_string(),
        detail: err.to_string(),
    })
}

/// Loads the system OpenXR loader from the operating system's standard library search path.
#[allow(
    unsafe_code,
    reason = "openxr::Entry::load opens the system OpenXR loader shared library at run time"
)]
fn load_system_entry() -> Result<xr::Entry, UnavailableReason> {
    // SAFETY: standard Khronos OpenXR loader library in OS search path.
    unsafe { xr::Entry::load(&()) }.map_err(|err| UnavailableReason::LoaderNotFound {
        searched: loader_library_name().into(),
        detail: err.to_string(),
    })
}

/// Checks whether an OpenXR loader and headset are available using ONLY a loader inside `dir`.
///
/// Never searches system paths and never starts any runtime if `dir` does not contain the loader.
pub fn probe_in_dir(dir: &Path) -> Availability {
    match load_entry_from_dir(dir) {
        Ok(entry) => probe_entry(&entry),
        Err(reason) => Availability::Unavailable(reason),
    }
}

/// Checks whether a system OpenXR runtime and connected headset are available.
///
/// Note: calling this on a machine with an installed OpenXR runtime may wake that runtime. Only
/// call when the player has explicitly enabled VR.
pub fn probe_system() -> Availability {
    match load_system_entry() {
        Ok(entry) => probe_entry(&entry),
        Err(reason) => Availability::Unavailable(reason),
    }
}

fn probe_entry(entry: &xr::Entry) -> Availability {
    let supported = match entry.enumerate_extensions() {
        Ok(exts) => exts,
        Err(err) => return Availability::Unavailable(UnavailableReason::RuntimeNotFound(err.to_string())),
    };
    let mut enabled = xr::ExtensionSet::default();
    let graphics = if supported.khr_vulkan_enable2 {
        enabled.khr_vulkan_enable2 = true;
        GraphicsApi::Vulkan
    } else if supported.khr_vulkan_enable {
        enabled.khr_vulkan_enable = true;
        GraphicsApi::Vulkan
    } else if enable_d3d12(&supported, &mut enabled) {
        GraphicsApi::D3D12
    } else {
        return Availability::Unavailable(UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan/D3D12".into(),
            detail: "runtime exposes neither XR_KHR_vulkan_enable(2) nor XR_KHR_d3d12_enable".into(),
        });
    };
    if supported.khr_visibility_mask {
        enabled.khr_visibility_mask = true;
    }
    if supported.ext_user_presence {
        enabled.ext_user_presence = true;
    }

    let instance = match create_xr_instance(entry, &enabled) {
        Ok(inst) => inst,
        Err(reason) => return Availability::Unavailable(reason),
    };
    let system = match instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY) {
        Ok(sys) => sys,
        Err(err) => return Availability::Unavailable(UnavailableReason::NoHeadset(err.to_string())),
    };
    match build_headset_info(&instance, system, graphics, &enabled) {
        Ok(info) => Availability::Available(info),
        Err(reason) => Availability::Unavailable(reason),
    }
}

fn create_xr_instance(
    entry: &xr::Entry,
    extensions: &xr::ExtensionSet,
) -> Result<xr::Instance, UnavailableReason> {
    let app = xr::ApplicationInfo {
        application_name: "RuSzyna",
        application_version: 1,
        engine_name: "RuSzyna",
        engine_version: 1,
        api_version: xr::Version::new(1, 0, 0),
    };
    entry
        .create_instance(&app, extensions, &[], &())
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))
}

fn build_headset_info(
    instance: &xr::Instance,
    system: xr::SystemId,
    graphics: GraphicsApi,
    enabled: &xr::ExtensionSet,
) -> Result<HeadsetInfo, UnavailableReason> {
    let inst_props = instance
        .properties()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let sys_props = instance
        .system_properties(system)
        .map_err(|err| UnavailableReason::NoHeadset(err.to_string()))?;
    let views = instance
        .enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(|err| UnavailableReason::NoHeadset(err.to_string()))?;
    if views.len() < 2 {
        return Err(UnavailableReason::NoHeadset(format!(
            "stereo view configuration returned only {} views",
            views.len()
        )));
    }
    let eye = |v: &xr::ViewConfigurationView| EyeInfo {
        size: (
            v.recommended_image_rect_width.max(1),
            v.recommended_image_rect_height.max(1),
        ),
        max_size: (v.max_image_rect_width.max(1), v.max_image_rect_height.max(1)),
        sample_count: v.recommended_swapchain_sample_count.max(1),
    };
    Ok(HeadsetInfo {
        runtime_name: inst_props.runtime_name,
        runtime_version: (
            inst_props.runtime_version.major(),
            inst_props.runtime_version.minor(),
            inst_props.runtime_version.patch(),
        ),
        system_name: sys_props.system_name,
        graphics,
        eyes: [eye(&views[0]), eye(&views[1])],
        has_visibility_mask: enabled.khr_visibility_mask,
        has_user_presence: enabled.ext_user_presence,
    })
}

/// Swapchain image wrapper for one eye.
struct EyeSwapchain<G: xr::Graphics> {
    swapchain: xr::Swapchain<G>,
    textures: Vec<wgpu::Texture>,
    size: (u32, u32),
    acquired: Option<u32>,
}

/// OpenXR actions and hand spaces, replacing `openvrconfig/openvr_actions.json` and
/// `bindings_knuckles.json` with standard OpenXR interaction profiles.
struct ActionRig {
    set: xr::ActionSet,
    hand_paths: [xr::Path; 2],
    aim_pose: xr::Action<xr::Posef>,
    aim_spaces: [xr::Space; 2],
    primary: xr::Action<bool>,
    secondary: xr::Action<bool>,
    recenter: xr::Action<bool>,
    squeeze: xr::Action<f32>,
    thumbstick: xr::Action<xr::Vector2f>,
    haptic: xr::Action<xr::Haptic>,
}

impl ActionRig {
    fn new<G>(instance: &xr::Instance, session: &xr::Session<G>) -> Result<Self, UnavailableReason> {
        let map = |err: xr::sys::Result| UnavailableReason::RuntimeNotFound(err.to_string());
        let set = instance.create_action_set("main", "Main", 0).map_err(map)?;
        let left = instance.string_to_path(Hand::Left.openxr_path()).map_err(map)?;
        let right = instance.string_to_path(Hand::Right.openxr_path()).map_err(map)?;
        let hand_paths = [left, right];

        let aim_pose = set
            .create_action::<xr::Posef>("aim_pose", "Controller Aim", &hand_paths)
            .map_err(map)?;
        let primary = set
            .create_action::<bool>("primary_action", "Primary Action", &hand_paths)
            .map_err(map)?;
        let secondary = set
            .create_action::<bool>("secondary_action", "Secondary Action", &hand_paths)
            .map_err(map)?;
        let recenter = set
            .create_action::<bool>("recenter", "Recenter Seat", &hand_paths)
            .map_err(map)?;
        let squeeze = set
            .create_action::<f32>("squeeze", "Squeeze", &hand_paths)
            .map_err(map)?;
        let thumbstick = set
            .create_action::<xr::Vector2f>("thumbstick", "Thumbstick", &hand_paths)
            .map_err(map)?;
        let haptic = set
            .create_action::<xr::Haptic>("haptic", "Haptic Feedback", &hand_paths)
            .map_err(map)?;

        suggest_profiles(
            instance,
            &aim_pose,
            &primary,
            &secondary,
            &recenter,
            &squeeze,
            &thumbstick,
            &haptic,
        );

        session.attach_action_sets(&[&set]).map_err(map)?;
        let aim_spaces = [
            aim_pose
                .create_space(session, left, xr::Posef::IDENTITY)
                .map_err(map)?,
            aim_pose
                .create_space(session, right, xr::Posef::IDENTITY)
                .map_err(map)?,
        ];

        Ok(Self {
            set,
            hand_paths,
            aim_pose,
            aim_spaces,
            primary,
            secondary,
            recenter,
            squeeze,
            thumbstick,
            haptic,
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn suggest_profiles(
    instance: &xr::Instance,
    aim_pose: &xr::Action<xr::Posef>,
    primary: &xr::Action<bool>,
    secondary: &xr::Action<bool>,
    recenter: &xr::Action<bool>,
    squeeze: &xr::Action<f32>,
    thumbstick: &xr::Action<xr::Vector2f>,
    haptic: &xr::Action<xr::Haptic>,
) {
    let suggest = |profile: &str, entries: &[(&str, BindingKind<'_>)]| {
        let Ok(profile_path) = instance.string_to_path(profile) else {
            return;
        };
        let mut bindings = Vec::with_capacity(entries.len());
        for &(path_str, kind) in entries {
            let Ok(path) = instance.string_to_path(path_str) else {
                continue;
            };
            let binding = match kind {
                BindingKind::Pose(a) => xr::Binding::new(a, path),
                BindingKind::Bool(a) => xr::Binding::new(a, path),
                BindingKind::Float(a) => xr::Binding::new(a, path),
                BindingKind::Vec2(a) => xr::Binding::new(a, path),
                BindingKind::Haptic(a) => xr::Binding::new(a, path),
            };
            bindings.push(binding);
        }
        if let Err(err) = instance.suggest_interaction_profile_bindings(profile_path, &bindings) {
            tracing::debug!(profile, %err, "OpenXR interaction profile suggestion ignored");
        }
    };

    use BindingKind::{Bool, Float, Haptic, Pose as PoseB, Vec2};

    // Khronos Simple Controller fallback.
    suggest(
        "/interaction_profiles/khr/simple_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/select/click", Bool(primary)),
            ("/user/hand/right/input/select/click", Bool(primary)),
            ("/user/hand/left/input/menu/click", Bool(secondary)),
            ("/user/hand/right/input/menu/click", Bool(secondary)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // Valve Index / Knuckles (matches openvrconfig/bindings_knuckles.json A/B + trigger).
    suggest(
        "/interaction_profiles/valve/index_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/trigger/click", Bool(primary)),
            ("/user/hand/right/input/trigger/click", Bool(primary)),
            ("/user/hand/left/input/a/click", Bool(primary)),
            ("/user/hand/right/input/a/click", Bool(primary)),
            ("/user/hand/left/input/b/click", Bool(secondary)),
            ("/user/hand/right/input/b/click", Bool(secondary)),
            ("/user/hand/left/input/thumbstick/click", Bool(recenter)),
            ("/user/hand/right/input/thumbstick/click", Bool(recenter)),
            ("/user/hand/left/input/squeeze/value", Float(squeeze)),
            ("/user/hand/right/input/squeeze/value", Float(squeeze)),
            ("/user/hand/left/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/right/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // Oculus / Meta Touch.
    suggest(
        "/interaction_profiles/oculus/touch_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/x/click", Bool(primary)),
            ("/user/hand/right/input/a/click", Bool(primary)),
            ("/user/hand/left/input/y/click", Bool(secondary)),
            ("/user/hand/right/input/b/click", Bool(secondary)),
            ("/user/hand/left/input/menu/click", Bool(recenter)),
            ("/user/hand/right/input/thumbstick/click", Bool(recenter)),
            ("/user/hand/left/input/squeeze/value", Float(squeeze)),
            ("/user/hand/right/input/squeeze/value", Float(squeeze)),
            ("/user/hand/left/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/right/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // HTC Vive.
    suggest(
        "/interaction_profiles/htc/vive_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/trigger/click", Bool(primary)),
            ("/user/hand/right/input/trigger/click", Bool(primary)),
            ("/user/hand/left/input/squeeze/click", Bool(secondary)),
            ("/user/hand/right/input/squeeze/click", Bool(secondary)),
            ("/user/hand/left/input/menu/click", Bool(recenter)),
            ("/user/hand/right/input/menu/click", Bool(recenter)),
            ("/user/hand/left/input/trackpad", Vec2(thumbstick)),
            ("/user/hand/right/input/trackpad", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );

    // Windows Mixed Reality.
    suggest(
        "/interaction_profiles/microsoft/motion_controller",
        &[
            ("/user/hand/left/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/right/input/aim/pose", PoseB(aim_pose)),
            ("/user/hand/left/input/trigger/value", Float(squeeze)),
            ("/user/hand/right/input/trigger/value", Float(squeeze)),
            ("/user/hand/left/input/squeeze/click", Bool(secondary)),
            ("/user/hand/right/input/squeeze/click", Bool(secondary)),
            ("/user/hand/left/input/menu/click", Bool(recenter)),
            ("/user/hand/right/input/menu/click", Bool(recenter)),
            ("/user/hand/left/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/right/input/thumbstick", Vec2(thumbstick)),
            ("/user/hand/left/output/haptic", Haptic(haptic)),
            ("/user/hand/right/output/haptic", Haptic(haptic)),
        ],
    );
}

#[derive(Clone, Copy)]
enum BindingKind<'a> {
    Pose(&'a xr::Action<xr::Posef>),
    Bool(&'a xr::Action<bool>),
    Float(&'a xr::Action<f32>),
    Vec2(&'a xr::Action<xr::Vector2f>),
    Haptic(&'a xr::Action<xr::Haptic>),
}

/// Active frame state between `begin_frame` and `end_frame`.
struct ActiveFrame {
    display_time: xr::Time,
    should_render: bool,
    raw_views: [xr::View; 2],
    acquired: bool,
}

/// API-generic OpenXR session wrapping Vulkan or D3D12 swapchains.
struct OpenXrSession<G: xr::Graphics> {
    instance: xr::Instance,
    session: xr::Session<G>,
    waiter: xr::FrameWaiter,
    stream: xr::FrameStream<G>,
    local_space: xr::Space,
    view_space: xr::Space,
    swapchains: [EyeSwapchain<G>; 2],
    format: wgpu::TextureFormat,
    blend_mode: xr::EnvironmentBlendMode,
    actions: ActionRig,
    info: HeadsetInfo,
    hidden_area: [Option<HiddenAreaMesh>; 2],
    seat: SeatFrame,
    state: SessionState,
    session_running: bool,
    was_worn: bool,
    user_present: Option<bool>,
    events: xr::EventDataBuffer,
    active_frame: Option<ActiveFrame>,
    /// The session draws with handles of this device. The last field: fields go in order, and the device must go after all of OpenXR,
    /// also when the game lets go of its own [`Gpu`] first.
    _device: (wgpu::Instance, wgpu::Device, wgpu::Queue),
}

impl<G: xr::Graphics> OpenXrSession<G> {
    #[allow(clippy::too_many_arguments)]
    fn finish_setup(
        instance: xr::Instance,
        system: xr::SystemId,
        session: xr::Session<G>,
        waiter: xr::FrameWaiter,
        stream: xr::FrameStream<G>,
        swapchains: [EyeSwapchain<G>; 2],
        format: wgpu::TextureFormat,
        info: HeadsetInfo,
        gpu: &Gpu,
    ) -> Result<Self, UnavailableReason> {
        let map = |err: xr::sys::Result| UnavailableReason::RuntimeNotFound(err.to_string());
        // LOCAL space matches OpenVR TrackingUniverseSeated.
        let local_space = session
            .create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
            .map_err(map)?;
        let view_space = session
            .create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY)
            .map_err(map)?;
        let blend_mode = instance
            .enumerate_environment_blend_modes(system, xr::ViewConfigurationType::PRIMARY_STEREO)
            .map_err(map)?
            .into_iter()
            .next()
            .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);
        let actions = ActionRig::new(&instance, &session)?;

        let mut xr_session = Self {
            instance,
            session,
            waiter,
            stream,
            local_space,
            view_space,
            swapchains,
            format,
            blend_mode,
            actions,
            info,
            hidden_area: [None, None],
            seat: SeatFrame::new(),
            state: SessionState::Idle,
            session_running: false,
            was_worn: false,
            user_present: None,
            events: xr::EventDataBuffer::new(),
            active_frame: None,
            _device: (gpu.instance.clone(), gpu.device.clone(), gpu.queue.clone()),
        };
        xr_session.refresh_hidden_area([Fov::default(); 2]);
        Ok(xr_session)
    }

    fn refresh_hidden_area(&mut self, fovs: [Fov; 2]) {
        if !self.info.has_visibility_mask {
            return;
        }
        for eye in Eye::BOTH {
            let idx = eye.index();
            match self.session.get_visibility_mask_khr(
                xr::ViewConfigurationType::PRIMARY_STEREO,
                idx as u32,
                xr::VisibilityMaskTypeKHR::HIDDEN_TRIANGLE_MESH,
            ) {
                Ok(mask) if !mask.vertices.is_empty() && mask.indices.len() >= 3 => {
                    let verts: Vec<[f32; 2]> = mask.vertices.iter().map(|v| [v.x, v.y]).collect();
                    let mesh = HiddenAreaMesh::from_openxr_mask(&verts, &mask.indices, fovs[idx]);
                    self.hidden_area[idx] = (!mesh.is_empty()).then_some(mesh);
                }
                Ok(_) => self.hidden_area[idx] = None,
                Err(err) => {
                    tracing::debug!(?eye, %err, "OpenXR visibility mask unavailable");
                }
            }
        }
    }

    fn poll_events(&mut self) -> Result<(), XrError> {
        let mut mask_changed = false;
        while let Some(event) = self.instance.poll_event(&mut self.events).map_err(map_xr_error)? {
            match event {
                xr::Event::SessionStateChanged(changed) => match changed.state() {
                    xr::SessionState::IDLE => self.state = SessionState::Idle,
                    xr::SessionState::READY => {
                        self.session
                            .begin(xr::ViewConfigurationType::PRIMARY_STEREO)
                            .map_err(map_xr_error)?;
                        self.session_running = true;
                        self.state = SessionState::Ready;
                    }
                    xr::SessionState::SYNCHRONIZED => {
                        self.state = if self.was_worn || self.user_present == Some(false) {
                            SessionState::TakenOff
                        } else {
                            SessionState::Synchronized
                        };
                    }
                    xr::SessionState::VISIBLE => {
                        self.was_worn = true;
                        self.state = if self.user_present == Some(false) {
                            SessionState::TakenOff
                        } else {
                            SessionState::Visible
                        };
                    }
                    xr::SessionState::FOCUSED => {
                        self.was_worn = true;
                        self.state = if self.user_present == Some(false) {
                            SessionState::TakenOff
                        } else {
                            SessionState::Focused
                        };
                    }
                    xr::SessionState::STOPPING => {
                        if self.session_running {
                            let _ = self.session.end();
                            self.session_running = false;
                        }
                        self.state = SessionState::Stopping;
                    }
                    xr::SessionState::LOSS_PENDING => {
                        self.state = SessionState::Lost;
                    }
                    xr::SessionState::EXITING => {
                        self.state = SessionState::Exiting;
                    }
                    _ => {}
                },
                xr::Event::InstanceLossPending(_) => {
                    self.state = SessionState::Lost;
                }
                xr::Event::UserPresenceChangedEXT(presence) => {
                    let present = presence.is_user_present();
                    self.user_present = Some(present);
                    if !present && self.state.is_worn() {
                        self.state = SessionState::TakenOff;
                    }
                }
                xr::Event::VisibilityMaskChangedKHR(_) => {
                    mask_changed = true;
                }
                xr::Event::ReferenceSpaceChangePending(_) => {
                    // Reset our software recentering offset when the runtime itself recenters.
                    self.seat.reset_recenter();
                }
                _ => {}
            }
        }
        if mask_changed {
            self.refresh_hidden_area([Fov::default(); 2]);
        }
        Ok(())
    }

    fn read_controllers(&self, display_time: xr::Time) -> [ControllerState; 2] {
        let mut out = [ControllerState::default(); 2];
        if !self.state.is_focused() {
            return out;
        }
        if let Err(err) = self
            .session
            .sync_actions(&[xr::ActiveActionSet::new(&self.actions.set)])
        {
            tracing::debug!(%err, "OpenXR sync_actions failed");
            return out;
        }
        for hand in Hand::BOTH {
            let i = hand.index();
            let path = self.actions.hand_paths[i];
            let active = self
                .actions
                .aim_pose
                .is_active(&self.session, path)
                .unwrap_or(false);
            if !active {
                continue;
            }
            let aim = match self.actions.aim_spaces[i].locate(&self.local_space, display_time) {
                Ok(loc)
                    if loc.location_flags.contains(
                        xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID,
                    ) =>
                {
                    self.seat.apply(xr_pose_to_rsz(loc.pose))
                }
                _ => continue,
            };
            let primary = self
                .actions
                .primary
                .state(&self.session, path)
                .map(|s| s.is_active && s.current_state)
                .unwrap_or(false);
            let secondary = self
                .actions
                .secondary
                .state(&self.session, path)
                .map(|s| s.is_active && s.current_state)
                .unwrap_or(false);
            let recenter = self
                .actions
                .recenter
                .state(&self.session, path)
                .map(|s| s.is_active && s.current_state)
                .unwrap_or(false);
            let squeeze = self
                .actions
                .squeeze
                .state(&self.session, path)
                .map(|s| if s.is_active { s.current_state } else { 0.0 })
                .unwrap_or(0.0);
            let thumbstick = self
                .actions
                .thumbstick
                .state(&self.session, path)
                .map(|s| {
                    if s.is_active {
                        [s.current_state.x, s.current_state.y]
                    } else {
                        [0.0, 0.0]
                    }
                })
                .unwrap_or([0.0, 0.0]);
            out[i] = ControllerState {
                connected: true,
                aim,
                primary,
                secondary,
                recenter,
                squeeze,
                thumbstick,
            };
        }
        out
    }

    fn begin_frame(&mut self) -> Result<FrameInfo, XrError> {
        if self.active_frame.is_some() {
            return Err(XrError::InvalidFrameOrder("begin_frame called before end_frame"));
        }
        self.poll_events()?;
        if self.state.is_lost() {
            return Err(XrError::SessionLost("OpenXR session lost".into()));
        }
        if !self.session_running {
            return Ok(FrameInfo {
                predicted_display_time_ns: 0,
                predicted_display_period_ns: 0,
                should_render: false,
                state: self.state,
                head: Pose::IDENTITY,
                eyes: [
                    EyeView {
                        pose: Pose::IDENTITY,
                        fov: Fov::default(),
                    },
                    EyeView {
                        pose: Pose::IDENTITY,
                        fov: Fov::default(),
                    },
                ],
                pose_valid: false,
                controllers: [ControllerState::default(); 2],
            });
        }

        let frame_state = self.waiter.wait().map_err(map_xr_error)?;
        self.stream.begin().map_err(map_xr_error)?;

        let display_time = frame_state.predicted_display_time;
        let (view_flags, views) = self
            .session
            .locate_views(
                xr::ViewConfigurationType::PRIMARY_STEREO,
                display_time,
                &self.local_space,
            )
            .map_err(map_xr_error)?;
        if views.len() < 2 {
            return Err(XrError::Runtime(format!(
                "locate_views returned {} views, expected 2",
                views.len()
            )));
        }
        let pose_valid =
            view_flags.contains(xr::ViewStateFlags::ORIENTATION_VALID | xr::ViewStateFlags::POSITION_VALID);

        let raw_head = self
            .view_space
            .locate(&self.local_space, display_time)
            .ok()
            .filter(|loc| {
                loc.location_flags.contains(
                    xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID,
                )
            })
            .map(|loc| xr_pose_to_rsz(loc.pose))
            .unwrap_or_else(|| {
                let left = xr_pose_to_rsz(views[0].pose);
                let right = xr_pose_to_rsz(views[1].pose);
                Pose {
                    position: (left.position + right.position) * 0.5,
                    rotation: left.rotation,
                }
            });
        if pose_valid {
            self.seat.observe_head(raw_head);
        }

        let should_render = frame_state.should_render && self.state.is_worn();
        let eyes = [
            EyeView {
                pose: self.seat.apply(xr_pose_to_rsz(views[0].pose)),
                fov: xr_fov_to_rsz(views[0].fov),
            },
            EyeView {
                pose: self.seat.apply(xr_pose_to_rsz(views[1].pose)),
                fov: xr_fov_to_rsz(views[1].fov),
            },
        ];
        let controllers = self.read_controllers(display_time);

        self.active_frame = Some(ActiveFrame {
            display_time,
            should_render,
            raw_views: [views[0], views[1]],
            acquired: false,
        });

        Ok(FrameInfo {
            predicted_display_time_ns: display_time.as_nanos(),
            predicted_display_period_ns: frame_state.predicted_display_period.as_nanos(),
            should_render,
            state: self.state,
            head: self.seat.apply(raw_head),
            eyes,
            pose_valid,
            controllers,
        })
    }

    fn acquire_targets(&mut self) -> Result<Option<EyeTargets>, XrError> {
        let Some(active) = self.active_frame.as_mut() else {
            return Err(XrError::InvalidFrameOrder(
                "acquire_targets called outside begin_frame/end_frame",
            ));
        };
        if !active.should_render {
            return Ok(None);
        }
        let mut views = Vec::with_capacity(2);
        for sc in &mut self.swapchains {
            let index = sc
                .swapchain
                .acquire_image()
                .map_err(|e| XrError::Swapchain(e.to_string()))?;
            sc.swapchain
                .wait_image(xr::Duration::INFINITE)
                .map_err(|e| XrError::Swapchain(e.to_string()))?;
            sc.acquired = Some(index);
            let tex = sc
                .textures
                .get(index as usize)
                .ok_or_else(|| XrError::Swapchain(format!("swapchain image index {index} out of range")))?;
            views.push(tex.create_view(&wgpu::TextureViewDescriptor::default()));
        }
        active.acquired = true;
        let mut iter = views.into_iter();
        let left = iter.next().expect("two swapchain views");
        let right = iter.next().expect("two swapchain views");
        Ok(Some(EyeTargets {
            views: [left, right],
            format: self.format,
            sizes: [self.swapchains[0].size, self.swapchains[1].size],
        }))
    }

    fn submit_textures(&mut self, gpu: &Gpu, textures: [&wgpu::Texture; 2]) -> Result<(), XrError> {
        let Some(active) = self.active_frame.as_mut() else {
            return Err(XrError::InvalidFrameOrder(
                "submit_textures called outside begin_frame/end_frame",
            ));
        };
        if active.should_render {
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("openxr_submit_copy"),
                });
            for (src, sc) in textures.iter().zip(self.swapchains.iter_mut()) {
                let index = sc
                    .swapchain
                    .acquire_image()
                    .map_err(|e| XrError::Swapchain(e.to_string()))?;
                sc.swapchain
                    .wait_image(xr::Duration::INFINITE)
                    .map_err(|e| XrError::Swapchain(e.to_string()))?;
                sc.acquired = Some(index);
                let dst = sc.textures.get(index as usize).ok_or_else(|| {
                    XrError::Swapchain(format!("swapchain image index {index} out of range"))
                })?;
                let width = src.width().min(dst.width());
                let height = src.height().min(dst.height());
                encoder.copy_texture_to_texture(
                    src.as_image_copy(),
                    dst.as_image_copy(),
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
            gpu.queue.submit([encoder.finish()]);
            active.acquired = true;
        }
        self.end_frame()
    }

    fn end_frame(&mut self) -> Result<(), XrError> {
        let Some(active) = self.active_frame.take() else {
            return Err(XrError::InvalidFrameOrder("end_frame called without begin_frame"));
        };
        for sc in &mut self.swapchains {
            if sc.acquired.take().is_some() {
                sc.swapchain
                    .release_image()
                    .map_err(|e| XrError::Swapchain(e.to_string()))?;
            }
        }
        if active.should_render && active.acquired {
            let proj_views = [
                xr::CompositionLayerProjectionView::new()
                    .pose(active.raw_views[0].pose)
                    .fov(active.raw_views[0].fov)
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&self.swapchains[0].swapchain)
                            .image_array_index(0)
                            .image_rect(xr::Rect2Di {
                                offset: xr::Offset2Di { x: 0, y: 0 },
                                extent: xr::Extent2Di {
                                    width: self.swapchains[0].size.0 as i32,
                                    height: self.swapchains[0].size.1 as i32,
                                },
                            }),
                    ),
                xr::CompositionLayerProjectionView::new()
                    .pose(active.raw_views[1].pose)
                    .fov(active.raw_views[1].fov)
                    .sub_image(
                        xr::SwapchainSubImage::new()
                            .swapchain(&self.swapchains[1].swapchain)
                            .image_array_index(0)
                            .image_rect(xr::Rect2Di {
                                offset: xr::Offset2Di { x: 0, y: 0 },
                                extent: xr::Extent2Di {
                                    width: self.swapchains[1].size.0 as i32,
                                    height: self.swapchains[1].size.1 as i32,
                                },
                            }),
                    ),
            ];
            let layer = xr::CompositionLayerProjection::new()
                .space(&self.local_space)
                .views(&proj_views);
            self.stream
                .end(active.display_time, self.blend_mode, &[&layer])
                .map_err(map_xr_error)?;
        } else {
            self.stream
                .end(active.display_time, self.blend_mode, &[])
                .map_err(map_xr_error)?;
        }
        Ok(())
    }

    fn vibrate(&mut self, hand: Hand, pulse: HapticPulse) -> Result<(), XrError> {
        if self.state.is_lost() {
            return Err(XrError::SessionLost("OpenXR session lost".into()));
        }
        let duration_ns = (f64::from(pulse.duration_seconds.clamp(0.0, 10.0)) * 1e9) as i64;
        let event = xr::HapticVibration::new()
            .duration(xr::Duration::from_nanos(duration_ns.max(1)))
            .amplitude(pulse.amplitude.clamp(0.0, 1.0))
            .frequency(if pulse.frequency_hz > 0.0 {
                pulse.frequency_hz
            } else {
                xr::FREQUENCY_UNSPECIFIED
            });
        self.actions
            .haptic
            .apply_feedback(&self.session, self.actions.hand_paths[hand.index()], &event)
            .map_err(map_xr_error)
    }

    fn stop_haptics(&mut self, hand: Hand) -> Result<(), XrError> {
        if self.state.is_lost() {
            return Err(XrError::SessionLost("OpenXR session lost".into()));
        }
        self.actions
            .haptic
            .stop_feedback(&self.session, self.actions.hand_paths[hand.index()])
            .map_err(map_xr_error)
    }
}

enum Backend {
    Vulkan(Box<OpenXrSession<xr::Vulkan>>),
    #[cfg(windows)]
    D3D12(Box<OpenXrSession<xr::D3D12>>),
}

/// Asks for Direct3D 12 where the runtime has it. The extension exists on Windows only.
#[cfg(windows)]
fn enable_d3d12(supported: &xr::ExtensionSet, enabled: &mut xr::ExtensionSet) -> bool {
    enabled.khr_d3d12_enable = supported.khr_d3d12_enable;
    enabled.khr_d3d12_enable
}

#[cfg(not(windows))]
fn enable_d3d12(_: &xr::ExtensionSet, _: &mut xr::ExtensionSet) -> bool {
    false
}

/// Real OpenXR headset connected over Vulkan or Direct3D 12 via `wgpu::hal`.
pub struct OpenXrHeadset {
    backend: Backend,
}

impl OpenXrHeadset {
    /// Opens an OpenXR headset session bound to `gpu` using the system OpenXR loader.
    ///
    /// Only call when the player has enabled VR; never call in automated tests.
    pub fn open(gpu: &Gpu) -> Result<Self, UnavailableReason> {
        let entry = load_system_entry()?;
        Self::open_with_entry(entry, gpu)
    }

    /// Opens an OpenXR headset session bound to `gpu` using ONLY a loader inside `dir`.
    pub fn open_from_dir(gpu: &Gpu, dir: &Path) -> Result<Self, UnavailableReason> {
        let entry = load_entry_from_dir(dir)?;
        Self::open_with_entry(entry, gpu)
    }

    fn open_with_entry(entry: xr::Entry, gpu: &Gpu) -> Result<Self, UnavailableReason> {
        let backend = gpu.adapter.get_info().backend;
        match backend {
            wgpu::Backend::Vulkan => open_vulkan(entry, gpu).map(|s| Self {
                backend: Backend::Vulkan(Box::new(s)),
            }),
            #[cfg(windows)]
            wgpu::Backend::Dx12 => open_d3d12(entry, gpu).map(|s| Self {
                backend: Backend::D3D12(Box::new(s)),
            }),
            other => Err(UnavailableReason::UnsupportedGraphics {
                backend: format!("{other:?}"),
                detail: "OpenXR interop supports Vulkan and (on Windows) Direct3D 12".into(),
            }),
        }
    }
}

#[cfg(target_vendor = "apple")]
fn open_vulkan(_: xr::Entry, _: &Gpu) -> Result<OpenXrSession<xr::Vulkan>, UnavailableReason> {
    Err(UnavailableReason::UnsupportedGraphics {
        backend: "Vulkan".into(),
        detail: "headsets are not supported on this system".into(),
    })
}

#[cfg(not(target_vendor = "apple"))]
#[allow(
    unsafe_code,
    reason = "Extracts Vulkan handles from wgpu::hal and wraps OpenXR VkImage swapchain handles"
)]
fn open_vulkan(entry: xr::Entry, gpu: &Gpu) -> Result<OpenXrSession<xr::Vulkan>, UnavailableReason> {
    let supported = entry
        .enumerate_extensions()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let mut enabled = xr::ExtensionSet::default();
    if supported.khr_vulkan_enable2 {
        enabled.khr_vulkan_enable2 = true;
    } else if supported.khr_vulkan_enable {
        enabled.khr_vulkan_enable = true;
    } else {
        return Err(UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: "OpenXR runtime does not support XR_KHR_vulkan_enable or XR_KHR_vulkan_enable2".into(),
        });
    }
    if supported.khr_visibility_mask {
        enabled.khr_visibility_mask = true;
    }
    if supported.ext_user_presence {
        enabled.ext_user_presence = true;
    }

    let instance = create_xr_instance(&entry, &enabled)?;
    let system = instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .map_err(|err| UnavailableReason::NoHeadset(err.to_string()))?;
    let _reqs = instance
        .graphics_requirements::<xr::Vulkan>(system)
        .map_err(|err| UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: err.to_string(),
        })?;
    let info = build_headset_info(&instance, system, GraphicsApi::Vulkan, &enabled)?;

    // SAFETY: `gpu.device` was verified to use the Vulkan backend.
    let hal_device = unsafe { gpu.device.as_hal::<wgpu::hal::api::Vulkan>() }.ok_or_else(|| {
        UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: "wgpu device did not expose a Vulkan HAL handle".into(),
        }
    })?;

    let create_info = xr::vulkan::SessionCreateInfo {
        instance: hal_device.shared_instance().raw_instance().handle().as_raw() as usize
            as xr::sys::platform::VkInstance,
        physical_device: hal_device.raw_physical_device().as_raw() as usize
            as xr::sys::platform::VkPhysicalDevice,
        device: hal_device.raw_device().handle().as_raw() as usize as xr::sys::platform::VkDevice,
        queue_family_index: hal_device.queue_family_index(),
        queue_index: hal_device.queue_index(),
    };

    // SAFETY: Handles come directly from the live `wgpu` Vulkan device; `OpenXrSession::_device` keeps it until the session is gone.
    let (session, waiter, stream) = unsafe { instance.create_session::<xr::Vulkan>(system, &create_info) }
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

    let formats = session
        .enumerate_swapchain_formats()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let (vk_format, wgpu_format) =
        choose_vulkan_format(&formats).ok_or_else(|| UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: "runtime offered no RGBA8/BGRA8/RGBA16F swapchain format".into(),
        })?;

    let make_eye = |eye: Eye| -> Result<EyeSwapchain<xr::Vulkan>, UnavailableReason> {
        let size = info.eyes[eye.index()].size;
        let swapchain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::TRANSFER_DST,
                format: vk_format,
                sample_count: 1,
                width: size.0,
                height: size.1,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
        let raw_images = swapchain
            .enumerate_images()
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let label = match eye {
            Eye::Left => "openxr_vk_left",
            Eye::Right => "openxr_vk_right",
        };
        let hal_desc = wgpu::hal::TextureDescriptor {
            label: Some(label),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::COPY_DST,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: Vec::new(),
            texture_binding_view_dimension: None,
        };
        let wgpu_desc = wgpu::TextureDescriptor {
            label: Some(label),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        let mut textures = Vec::with_capacity(raw_images.len());
        for raw_image in raw_images {
            let vk_image = ash::vk::Image::from_raw(raw_image);
            // SAFETY: OpenXR owns the VkImage and its memory; External + no-op drop callback ensure
            // wgpu never destroys the swapchain image.
            let hal_tex = unsafe {
                hal_device.texture_from_raw(
                    vk_image,
                    &hal_desc,
                    Some(Box::new(|| ())),
                    wgpu::hal::vulkan::TextureMemory::External,
                )
            };
            let tex = unsafe {
                gpu.device.create_texture_from_hal::<wgpu::hal::api::Vulkan>(
                    hal_tex,
                    &wgpu_desc,
                    wgpu::TextureUses::COLOR_TARGET,
                    false,
                )
            };
            textures.push(tex);
        }
        Ok(EyeSwapchain {
            swapchain,
            textures,
            size,
            acquired: None,
        })
    };

    let swapchains = [make_eye(Eye::Left)?, make_eye(Eye::Right)?];
    drop(hal_device);
    OpenXrSession::finish_setup(
        instance,
        system,
        session,
        waiter,
        stream,
        swapchains,
        wgpu_format,
        info,
        gpu,
    )
}

#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "Extracts D3D12 COM handles from wgpu::hal and wraps OpenXR ID3D12Resource swapchain handles"
)]
fn open_d3d12(entry: xr::Entry, gpu: &Gpu) -> Result<OpenXrSession<xr::D3D12>, UnavailableReason> {
    use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
    use windows_core::Interface;

    let supported = entry
        .enumerate_extensions()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    if !supported.khr_d3d12_enable {
        return Err(UnavailableReason::UnsupportedGraphics {
            backend: "D3D12".into(),
            detail: "OpenXR runtime does not support XR_KHR_d3d12_enable".into(),
        });
    }
    let mut enabled = xr::ExtensionSet::default();
    enabled.khr_d3d12_enable = true;
    if supported.khr_visibility_mask {
        enabled.khr_visibility_mask = true;
    }
    if supported.ext_user_presence {
        enabled.ext_user_presence = true;
    }

    let instance = create_xr_instance(&entry, &enabled)?;
    let system = instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .map_err(|err| UnavailableReason::NoHeadset(err.to_string()))?;
    let _reqs = instance
        .graphics_requirements::<xr::D3D12>(system)
        .map_err(|err| UnavailableReason::UnsupportedGraphics {
            backend: "D3D12".into(),
            detail: err.to_string(),
        })?;
    let info = build_headset_info(&instance, system, GraphicsApi::D3D12, &enabled)?;

    // SAFETY: `gpu.device` was verified to use the Direct3D 12 backend.
    let hal_device = unsafe { gpu.device.as_hal::<wgpu::hal::api::Dx12>() }.ok_or_else(|| {
        UnavailableReason::UnsupportedGraphics {
            backend: "D3D12".into(),
            detail: "wgpu device did not expose a D3D12 HAL handle".into(),
        }
    })?;

    let create_info = xr::d3d::SessionCreateInfoD3D12 {
        device: hal_device.raw_device().as_raw().cast(),
        queue: hal_device.raw_queue().as_raw().cast(),
    };

    // SAFETY: Device and queue pointers come directly from the live `wgpu` D3D12 device; `OpenXrSession::_device` keeps it until the
    // session is gone.
    let (session, waiter, stream) = unsafe { instance.create_session::<xr::D3D12>(system, &create_info) }
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

    let formats = session
        .enumerate_swapchain_formats()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let (dxgi_format, wgpu_format) =
        choose_dxgi_format(&formats).ok_or_else(|| UnavailableReason::UnsupportedGraphics {
            backend: "D3D12".into(),
            detail: "runtime offered no RGBA8/BGRA8/RGBA16F swapchain format".into(),
        })?;

    let make_eye = |eye: Eye| -> Result<EyeSwapchain<xr::D3D12>, UnavailableReason> {
        let size = info.eyes[eye.index()].size;
        let swapchain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::TRANSFER_DST,
                format: dxgi_format,
                sample_count: 1,
                width: size.0,
                height: size.1,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
        let raw_images = swapchain
            .enumerate_images()
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let label = match eye {
            Eye::Left => "openxr_d3d12_left",
            Eye::Right => "openxr_d3d12_right",
        };
        let wgpu_desc = wgpu::TextureDescriptor {
            label: Some(label),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        let mut textures = Vec::with_capacity(raw_images.len());
        for raw_res in raw_images {
            let ptr = raw_res.cast::<std::ffi::c_void>();
            // SAFETY: Borrow OpenXR's COM pointer and AddRef via `.clone()` so wgpu's Drop only
            // releases its own reference and never destroys OpenXR's swapchain image.
            let resource = unsafe { ID3D12Resource::from_raw_borrowed(&ptr) }
                .ok_or_else(|| {
                    UnavailableReason::RuntimeNotFound("null ID3D12Resource from OpenXR swapchain".into())
                })?
                .clone();
            let hal_tex = unsafe {
                wgpu::hal::dx12::Device::texture_from_raw(
                    resource,
                    wgpu_format,
                    wgpu::TextureDimension::D2,
                    extent,
                    1,
                    1,
                    None,
                )
            };
            let tex = unsafe {
                gpu.device.create_texture_from_hal::<wgpu::hal::api::Dx12>(
                    hal_tex,
                    &wgpu_desc,
                    wgpu::TextureUses::COLOR_TARGET,
                    false,
                )
            };
            textures.push(tex);
        }
        Ok(EyeSwapchain {
            swapchain,
            textures,
            size,
            acquired: None,
        })
    };

    let swapchains = [make_eye(Eye::Left)?, make_eye(Eye::Right)?];
    drop(hal_device);
    OpenXrSession::finish_setup(
        instance,
        system,
        session,
        waiter,
        stream,
        swapchains,
        wgpu_format,
        info,
        gpu,
    )
}

/// Preferred Vulkan swapchain formats mapped to `wgpu::TextureFormat`.
pub(crate) fn choose_vulkan_format(offered: &[u32]) -> Option<(u32, wgpu::TextureFormat)> {
    const PREFERRED: &[(u32, wgpu::TextureFormat)] = &[
        (43, wgpu::TextureFormat::Rgba8UnormSrgb), // VK_FORMAT_R8G8B8A8_SRGB
        (50, wgpu::TextureFormat::Bgra8UnormSrgb), // VK_FORMAT_B8G8R8A8_SRGB
        (37, wgpu::TextureFormat::Rgba8Unorm),     // VK_FORMAT_R8G8B8A8_UNORM
        (44, wgpu::TextureFormat::Bgra8Unorm),     // VK_FORMAT_B8G8R8A8_UNORM
        (97, wgpu::TextureFormat::Rgba16Float),    // VK_FORMAT_R16G16B16A16_SFLOAT
    ];
    PREFERRED.iter().copied().find(|&(vk, _)| offered.contains(&vk))
}

/// Preferred DXGI swapchain formats mapped to `wgpu::TextureFormat`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn choose_dxgi_format(offered: &[u32]) -> Option<(u32, wgpu::TextureFormat)> {
    const PREFERRED: &[(u32, wgpu::TextureFormat)] = &[
        (29, wgpu::TextureFormat::Rgba8UnormSrgb), // DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        (91, wgpu::TextureFormat::Bgra8UnormSrgb), // DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        (28, wgpu::TextureFormat::Rgba8Unorm),     // DXGI_FORMAT_R8G8B8A8_UNORM
        (87, wgpu::TextureFormat::Bgra8Unorm),     // DXGI_FORMAT_B8G8R8A8_UNORM
        (10, wgpu::TextureFormat::Rgba16Float),    // DXGI_FORMAT_R16G16B16A16_FLOAT
    ];
    PREFERRED
        .iter()
        .copied()
        .find(|&(dxgi, _)| offered.contains(&dxgi))
}

fn xr_pose_to_rsz(pose: xr::Posef) -> Pose {
    let q = DQuat::from_xyzw(
        f64::from(pose.orientation.x),
        f64::from(pose.orientation.y),
        f64::from(pose.orientation.z),
        f64::from(pose.orientation.w),
    );
    Pose {
        position: DVec3::new(
            f64::from(pose.position.x),
            f64::from(pose.position.y),
            f64::from(pose.position.z),
        ),
        rotation: if q.length_squared() > 1e-8 {
            q.normalize()
        } else {
            DQuat::IDENTITY
        },
    }
}

fn xr_fov_to_rsz(fov: xr::Fovf) -> Fov {
    Fov {
        left: fov.angle_left,
        right: fov.angle_right,
        down: fov.angle_down,
        up: fov.angle_up,
    }
}

fn map_xr_error(err: xr::sys::Result) -> XrError {
    if err == xr::sys::Result::ERROR_SESSION_LOST || err == xr::sys::Result::ERROR_INSTANCE_LOST {
        XrError::SessionLost(err.to_string())
    } else {
        XrError::Runtime(err.to_string())
    }
}

macro_rules! dispatch {
    ($self:expr, $s:ident => $body:expr) => {
        match &mut $self.backend {
            Backend::Vulkan($s) => $body,
            #[cfg(windows)]
            Backend::D3D12($s) => $body,
        }
    };
}

macro_rules! dispatch_ref {
    ($self:expr, $s:ident => $body:expr) => {
        match &$self.backend {
            Backend::Vulkan($s) => $body,
            #[cfg(windows)]
            Backend::D3D12($s) => $body,
        }
    };
}

impl Headset for OpenXrHeadset {
    fn info(&self) -> &HeadsetInfo {
        dispatch_ref!(self, s => &s.info)
    }

    fn state(&self) -> SessionState {
        dispatch_ref!(self, s => s.state)
    }

    fn eye_info(&self, eye: Eye) -> EyeInfo {
        dispatch_ref!(self, s => s.info.eyes[eye.index()])
    }

    fn hidden_area_mesh(&self, eye: Eye) -> Option<&HiddenAreaMesh> {
        dispatch_ref!(self, s => s.hidden_area[eye.index()].as_ref())
    }

    fn seat_height(&self) -> f64 {
        dispatch_ref!(self, s => s.seat.seat_height())
    }

    fn set_seat_height(&mut self, metres: f64) {
        dispatch!(self, s => s.seat.set_seat_height(metres))
    }

    fn adjust_seat_height(&mut self, delta_metres: f64) {
        dispatch!(self, s => s.seat.adjust_seat_height(delta_metres))
    }

    fn recenter(&mut self) {
        dispatch!(self, s => s.seat.recenter())
    }

    fn begin_frame(&mut self) -> Result<FrameInfo, XrError> {
        dispatch!(self, s => s.begin_frame())
    }

    fn acquire_targets(&mut self) -> Result<Option<EyeTargets>, XrError> {
        dispatch!(self, s => s.acquire_targets())
    }

    fn submit_textures(&mut self, gpu: &Gpu, textures: [&wgpu::Texture; 2]) -> Result<(), XrError> {
        dispatch!(self, s => s.submit_textures(gpu, textures))
    }

    fn end_frame(&mut self) -> Result<(), XrError> {
        dispatch!(self, s => s.end_frame())
    }

    fn vibrate(&mut self, hand: Hand, pulse: HapticPulse) -> Result<(), XrError> {
        dispatch!(self, s => s.vibrate(hand, pulse))
    }

    fn stop_haptics(&mut self, hand: Hand) -> Result<(), XrError> {
        dispatch!(self, s => s.stop_haptics(hand))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_directory_reports_loader_not_found_without_starting_runtime() {
        let dir = tempfile::tempdir().unwrap();
        let availability = probe_in_dir(dir.path());
        assert!(!availability.is_available());
        assert!(matches!(
            availability,
            Availability::Unavailable(UnavailableReason::LoaderNotFound { .. })
        ));
    }

    #[test]
    fn swapchain_format_selection_prefers_srgb() {
        assert_eq!(
            choose_vulkan_format(&[37, 50, 43]),
            Some((43, wgpu::TextureFormat::Rgba8UnormSrgb))
        );
        assert_eq!(
            choose_vulkan_format(&[44, 50]),
            Some((50, wgpu::TextureFormat::Bgra8UnormSrgb))
        );
        assert_eq!(choose_vulkan_format(&[1, 2]), None);

        assert_eq!(
            choose_dxgi_format(&[28, 91, 29]),
            Some((29, wgpu::TextureFormat::Rgba8UnormSrgb))
        );
        assert_eq!(
            choose_dxgi_format(&[87, 91]),
            Some((91, wgpu::TextureFormat::Bgra8UnormSrgb))
        );
        assert_eq!(choose_dxgi_format(&[999]), None);
    }

    #[test]
    fn session_lost_error_maps_explicitly() {
        assert!(matches!(
            map_xr_error(xr::sys::Result::ERROR_SESSION_LOST),
            XrError::SessionLost(_)
        ));
        assert!(matches!(
            map_xr_error(xr::sys::Result::ERROR_INSTANCE_LOST),
            XrError::SessionLost(_)
        ));
        assert!(matches!(
            map_xr_error(xr::sys::Result::ERROR_VALIDATION_FAILURE),
            XrError::Runtime(_)
        ));
    }
}
