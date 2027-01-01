// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp, openvrconfig/openvr_actions.json, openvrconfig/bindings_knuckles.json
//! OpenXR runtime backend using dynamic loader discovery (`openxr` `loaded` feature) and
//! Vulkan / Direct3D 12 swapchain interop through `wgpu::hal`.
//!
//! Nothing of OpenXR is linked at build time: the loader shared library is opened at run time
//! only when VR is requested, so the simulator builds and starts on computers without OpenXR.
//! On Apple's systems `wgpu` has no Vulkan and no runtime knows Metal: a headset is refused there.

#![cfg_attr(target_vendor = "apple", allow(dead_code, unused_imports, unused_variables))]

#[cfg(windows)]
mod direct3d;
mod formats;
mod rig;
mod system;
#[cfg_attr(target_vendor = "apple", path = "openxr_backend/no_vulkan.rs")]
mod vulkan;

use std::path::Path;

use glam::{DQuat, DVec3};
use openxr as xr;
use rsz_core::Pose;
use rsz_input::xr::{ControllerState, Hand};
use rsz_render::Gpu;

use self::rig::ActionRig;
pub use self::system::HeadsetSystem;
use crate::Headset;
use crate::hidden::HiddenAreas;
use crate::lifecycle::{Lifecycle, RuntimeState, SessionCall, SessionEvent};
use crate::seat::SeatFrame;
use crate::types::{
    Eye, EyeInfo, EyeTargets, EyeView, Fov, FrameInfo, HapticPulse, HeadsetInfo, HiddenAreaMesh,
    SessionState, UnavailableReason, XrError,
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

/// Swapchain image wrapper for one eye.
struct EyeSwapchain<G: xr::Graphics> {
    swapchain: xr::Swapchain<G>,
    textures: Vec<wgpu::Texture>,
    size: (u32, u32),
    acquired: Option<u32>,
}

/// A frame between `begin_frame` and `end_frame`.
enum ActiveFrame {
    /// The session isn't running: nothing is handed in.
    Resting,
    Running(RunningFrame),
}

impl ActiveFrame {
    fn drawn(&mut self) -> Option<&mut RunningFrame> {
        match self {
            ActiveFrame::Running(frame) if frame.should_render => Some(frame),
            _ => None,
        }
    }
}

struct RunningFrame {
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
    hidden_areas: HiddenAreas,
    seat: SeatFrame,
    life: Lifecycle,
    events: xr::EventDataBuffer,
    active_frame: Option<ActiveFrame>,
    /// The session draws with handles of this device. The last field: fields go in order, and the device must go after all of OpenXR,
    /// also when the game lets go of its own [`Gpu`] first.
    _device: (wgpu::Instance, wgpu::Device, wgpu::Queue),
}

impl<G: xr::Graphics> OpenXrSession<G> {
    #[allow(clippy::too_many_arguments)]
    fn finish_setup(
        system: &HeadsetSystem,
        session: xr::Session<G>,
        waiter: xr::FrameWaiter,
        stream: xr::FrameStream<G>,
        swapchains: [EyeSwapchain<G>; 2],
        format: wgpu::TextureFormat,
        info: HeadsetInfo,
        gpu: &Gpu,
    ) -> Result<Self, UnavailableReason> {
        let map = |err: xr::sys::Result| UnavailableReason::RuntimeNotFound(err.to_string());
        let instance = system.instance.clone();
        // LOCAL space matches OpenVR TrackingUniverseSeated.
        let local_space = session
            .create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
            .map_err(map)?;
        let view_space = session
            .create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY)
            .map_err(map)?;
        let blend_mode = instance
            .enumerate_environment_blend_modes(system.id, xr::ViewConfigurationType::PRIMARY_STEREO)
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
            hidden_areas: HiddenAreas::default(),
            seat: SeatFrame::new(),
            life: Lifecycle::default(),
            events: xr::EventDataBuffer::new(),
            active_frame: None,
            _device: (gpu.instance.clone(), gpu.device.clone(), gpu.queue.clone()),
        };
        xr_session.ask_masks();
        Ok(xr_session)
    }

    /// Gets the hidden areas of both eyes. Where they lie in the pictures comes out with the next frame.
    fn ask_masks(&mut self) {
        if !self.info.has_visibility_mask {
            return;
        }
        for eye in Eye::BOTH {
            match self.session.get_visibility_mask_khr(
                xr::ViewConfigurationType::PRIMARY_STEREO,
                eye.index() as u32,
                xr::VisibilityMaskTypeKHR::HIDDEN_TRIANGLE_MESH,
            ) {
                Ok(mask) => {
                    let vertices = mask.vertices.iter().map(|v| [v.x, v.y]).collect();
                    self.hidden_areas.set_mask(eye, vertices, mask.indices);
                }
                Err(err) => tracing::debug!(?eye, %err, "OpenXR visibility mask unavailable"),
            }
        }
    }

    fn poll_events(&mut self) -> Result<(), XrError> {
        let mut mask_changed = false;
        while let Some(event) = self.instance.poll_event(&mut self.events).map_err(map_xr_error)? {
            let event = match event {
                xr::Event::SessionStateChanged(changed) => match runtime_state(changed.state()) {
                    Some(state) => SessionEvent::State(state),
                    None => continue,
                },
                xr::Event::InstanceLossPending(_) => SessionEvent::InstanceLoss,
                xr::Event::UserPresenceChangedEXT(presence) => {
                    SessionEvent::Presence(presence.is_user_present())
                }
                xr::Event::VisibilityMaskChangedKHR(_) => {
                    mask_changed = true;
                    continue;
                }
                xr::Event::ReferenceSpaceChangePending(_) => {
                    // Reset our software recentering offset when the runtime itself recenters.
                    self.seat.reset_recenter();
                    continue;
                }
                _ => continue,
            };
            match self.life.happen(event) {
                Some(SessionCall::Begin) => {
                    self.session
                        .begin(xr::ViewConfigurationType::PRIMARY_STEREO)
                        .map_err(map_xr_error)?;
                }
                Some(SessionCall::End) => {
                    if let Err(err) = self.session.end() {
                        tracing::debug!(%err, "the OpenXR session doesn't end");
                    }
                }
                None => {}
            }
        }
        if mask_changed {
            self.ask_masks();
        }
        Ok(())
    }

    fn read_controllers(&self, display_time: xr::Time) -> [ControllerState; 2] {
        let mut out = [ControllerState::default(); 2];
        if !self.life.state().is_focused() {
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
        if self.life.state().is_lost() {
            return Err(XrError::SessionLost("OpenXR session lost".into()));
        }
        if !self.life.is_running() {
            // the runtime takes no frames now, but the order of the calls stays the same for whoever draws
            self.active_frame = Some(ActiveFrame::Resting);
            let eye = EyeView {
                pose: Pose::IDENTITY,
                fov: Fov::default(),
            };
            return Ok(FrameInfo {
                predicted_display_time_ns: 0,
                predicted_display_period_ns: 0,
                should_render: false,
                state: self.life.state(),
                head: Pose::IDENTITY,
                eyes: [eye; 2],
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

        let state = self.life.state();
        // a layer with a pose which is none would be refused
        let should_render = frame_state.should_render
            && state.is_worn()
            && view_flags.contains(xr::ViewStateFlags::ORIENTATION_VALID);
        self.hidden_areas
            .look([xr_fov_to_rsz(views[0].fov), xr_fov_to_rsz(views[1].fov)]);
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

        self.active_frame = Some(ActiveFrame::Running(RunningFrame {
            display_time,
            should_render,
            raw_views: [views[0], views[1]],
            acquired: false,
        }));

        Ok(FrameInfo {
            predicted_display_time_ns: display_time.as_nanos(),
            predicted_display_period_ns: frame_state.predicted_display_period.as_nanos(),
            should_render,
            state,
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
        let Some(active) = active.drawn() else {
            return Ok(None);
        };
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
        if let Some(active) = active.drawn() {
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
            // the runtime takes the pictures back as something which was drawn into
            let handed = self.swapchains.iter().filter_map(|sc| {
                let texture = sc.textures.get(sc.acquired? as usize)?;
                Some(wgpu::TextureTransition {
                    texture,
                    selector: None,
                    state: wgpu::TextureUses::COLOR_TARGET,
                })
            });
            encoder.transition_resources(std::iter::empty(), handed);
            gpu.queue.submit([encoder.finish()]);
            active.acquired = true;
        }
        self.end_frame()
    }

    fn end_frame(&mut self) -> Result<(), XrError> {
        let Some(active) = self.active_frame.take() else {
            return Err(XrError::InvalidFrameOrder("end_frame called without begin_frame"));
        };
        let ActiveFrame::Running(active) = active else {
            return Ok(());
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
        if self.life.state().is_lost() {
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
        if self.life.state().is_lost() {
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

/// Real OpenXR headset connected over Vulkan or Direct3D 12 via `wgpu::hal`.
pub struct OpenXrHeadset {
    backend: Backend,
}

impl OpenXrHeadset {
    /// Begins a session of `system` which draws with `gpu`. The device has to be made through the same `system`, see
    /// [`GpuOptions::maker`](rsz_render::GpuOptions::maker); if it wasn't, or the card the runtime wants isn't there, the reason says so.
    pub fn open(system: &HeadsetSystem, gpu: &Gpu) -> Result<Self, UnavailableReason> {
        let backend = gpu.adapter.get_info().backend;
        match backend {
            #[cfg(not(target_vendor = "apple"))]
            wgpu::Backend::Vulkan => vulkan::open(system, gpu).map(|s| Self {
                backend: Backend::Vulkan(Box::new(s)),
            }),
            #[cfg(windows)]
            wgpu::Backend::Dx12 => direct3d::open(system, gpu).map(|s| Self {
                backend: Backend::D3D12(Box::new(s)),
            }),
            other => Err(UnavailableReason::UnsupportedGraphics {
                backend: format!("{other:?}"),
                detail: "OpenXR interop supports Vulkan and (on Windows) Direct3D 12".into(),
            }),
        }
    }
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

/// The states the game knows of. Others may come with a later OpenXR, and mean nothing here.
fn runtime_state(state: xr::SessionState) -> Option<RuntimeState> {
    Some(match state {
        xr::SessionState::IDLE => RuntimeState::Idle,
        xr::SessionState::READY => RuntimeState::Ready,
        xr::SessionState::SYNCHRONIZED => RuntimeState::Synchronized,
        xr::SessionState::VISIBLE => RuntimeState::Visible,
        xr::SessionState::FOCUSED => RuntimeState::Focused,
        xr::SessionState::STOPPING => RuntimeState::Stopping,
        xr::SessionState::LOSS_PENDING => RuntimeState::LossPending,
        xr::SessionState::EXITING => RuntimeState::Exiting,
        _ => return None,
    })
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
        dispatch_ref!(self, s => s.life.state())
    }

    fn eye_info(&self, eye: Eye) -> EyeInfo {
        dispatch_ref!(self, s => s.info.eyes[eye.index()])
    }

    fn hidden_area_mesh(&self, eye: Eye) -> Option<&HiddenAreaMesh> {
        dispatch_ref!(self, s => s.hidden_areas.mesh(eye))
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
        assert!(matches!(
            HeadsetSystem::find_in_dir(dir.path()),
            Err(UnavailableReason::LoaderNotFound { .. })
        ));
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
