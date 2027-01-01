// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/vr_interface.h, vr/openvr_imp.cpp
//! Core types shared by the OpenXR backend, the test stand-in headset, and callers.

use glam::{DMat4, DVec3, Vec4};
use rsz_core::Pose;
use rsz_input::xr::{ControllerState, HapticCue};
use rsz_render::{Camera, ExtraView, Target, ViewTarget};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Left or right eye of a stereo headset (`vr_interface::eye_e` in the C++).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Eye {
    /// Left eye (index 0).
    Left,
    /// Right eye (index 1).
    Right,
}

impl Eye {
    /// Both eyes, left then right.
    pub const BOTH: [Eye; 2] = [Eye::Left, Eye::Right];

    /// Index into a two-eye array: 0 for left, 1 for right.
    pub fn index(self) -> usize {
        match self {
            Eye::Left => 0,
            Eye::Right => 1,
        }
    }
}

/// Asymmetric field of view of one eye, in radians from the view axis (`XrFovf`).
///
/// Negative `left` and `down` extend to the left and downward; positive `right` and `up` extend
/// to the right and upward.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fov {
    /// Angle to the left edge, radians (typically negative).
    pub left: f32,
    /// Angle to the right edge, radians (typically positive).
    pub right: f32,
    /// Angle to the bottom edge, radians (typically negative).
    pub down: f32,
    /// Angle to the top edge, radians (typically positive).
    pub up: f32,
}

impl Default for Fov {
    fn default() -> Self {
        let half = 45_f32.to_radians();
        Self {
            left: -half,
            right: half,
            down: -half,
            up: half,
        }
    }
}

impl Fov {
    /// Builds a field of view from the four slopes (tangents of half-angles) at `z = -1`.
    pub fn from_slopes(left: f32, right: f32, down: f32, up: f32) -> Self {
        Self {
            left: left.atan(),
            right: right.atan(),
            down: down.atan(),
            up: up.atan(),
        }
    }

    /// Whether the angles are finite, strictly ordered, and strictly inside `(-pi/2, pi/2)`.
    pub fn is_valid(self) -> bool {
        let limit = std::f32::consts::FRAC_PI_2 - 1e-4;
        [self.left, self.right, self.down, self.up]
            .iter()
            .all(|angle| angle.is_finite() && angle.abs() < limit)
            && self.left < self.right
            && self.down < self.up
    }

    /// Tangents `[left, right, down, up]` for [`Camera::of_slopes`].
    pub fn slopes(self) -> [f32; 4] {
        [self.left.tan(), self.right.tan(), self.down.tan(), self.up.tan()]
    }

    /// Applies this asymmetric field of view to a `rsz-render` camera.
    pub fn apply(self, camera: Camera) -> Camera {
        if !self.is_valid() {
            return camera;
        }
        let [left, right, down, up] = self.slopes();
        camera.of_slopes(left, right, down, up)
    }

    /// Generalized perspective corners `[pe, pa, pb, pc]` as in `vr_openvr::get_proj_config`.
    ///
    /// `pe` is the eye origin; `pa` (left, up), `pb` (right, up), `pc` (left, down) lie on the
    /// `z = -1` plane transformed by `eye_to_head`.
    pub fn projection_corners(self, eye_to_head: DMat4) -> [DVec3; 4] {
        let [left, right, down, up] = self.slopes().map(f64::from);
        let at = |x, y, z| eye_to_head.transform_point3(DVec3::new(x, y, z));
        [
            at(0.0, 0.0, 0.0),
            at(left, up, -1.0),
            at(right, up, -1.0),
            at(left, down, -1.0),
        ]
    }
}

/// Render target recommendations for one eye (`GetRecommendedRenderTargetSize` / OpenXR views).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EyeInfo {
    /// Recommended render target width and height, pixels.
    pub size: (u32, u32),
    /// Maximum supported render target width and height, pixels.
    pub max_size: (u32, u32),
    /// Recommended swapchain sample count (1 when the renderer resolves MSAA itself).
    pub sample_count: u32,
}

/// Tracked pose and field of view of one eye for the predicted display time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EyeView {
    /// Eye pose in the recentered, seat-adjusted headset frame (`+X` right, `+Y` up, `-Z` forward).
    pub pose: Pose,
    /// Asymmetric field of view for this eye.
    pub fov: Fov,
}

impl EyeView {
    /// Builds a world-space `rsz-render` [`Camera`] from the player's cab seat pose and near plane.
    ///
    /// `seat` is the player's base eye position and horizontal yaw in the world (with pitch and
    /// roll zeroed, as in `rendering/opengl46/opengl46renderer.cpp:2712-2713`).
    pub fn camera(&self, seat: &Pose, near: f32) -> Camera {
        let rotation = (seat.rotation * self.pose.rotation).normalize();
        let position = seat.to_parent(self.pose.position);
        self.fov.apply(Camera {
            position,
            rotation,
            near,
            ..Camera::default()
        })
    }
}

/// Graphics API backing the headset swapchain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphicsApi {
    /// Vulkan (`XR_KHR_vulkan_enable2` / `XR_KHR_vulkan_enable`).
    Vulkan,
    /// Direct3D 12 (`XR_KHR_d3d12_enable`, Windows only).
    D3D12,
    /// Stand-in headset for automated tests.
    Mock,
}

/// Static description of an open or discovered headset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadsetInfo {
    /// Name of the OpenXR runtime (e.g. `"SteamVR/OpenXR"`, `"MockXR"`).
    pub runtime_name: String,
    /// Version of the runtime as `(major, minor, patch)`.
    pub runtime_version: (u16, u16, u32),
    /// Name of the connected headset system.
    pub system_name: String,
    /// Graphics backend used for swapchain interop.
    pub graphics: GraphicsApi,
    /// Recommended render target size per eye `[left, right]`.
    pub eyes: [EyeInfo; 2],
    /// Whether the runtime exposes per-eye hidden area meshes (`XR_KHR_visibility_mask`).
    pub has_visibility_mask: bool,
    /// Whether the runtime reports explicit headset proximity (`XR_EXT_user_presence`).
    pub has_user_presence: bool,
}

/// Whether a headset is ready to use, or the concrete reason it is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Availability {
    /// A runtime and headset system were found.
    Available(HeadsetInfo),
    /// No headset can be opened right now.
    Unavailable(UnavailableReason),
}

impl Availability {
    /// Whether a headset is available.
    pub fn is_available(&self) -> bool {
        matches!(self, Availability::Available(_))
    }
}

/// Why a headset could not be found or opened.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum UnavailableReason {
    /// The OpenXR dynamic loader library (`openxr_loader.dll` / `libopenxr_loader.so.1`) was not found.
    #[error("OpenXR loader not found in {searched}: {detail}")]
    LoaderNotFound {
        /// Path or search location that was probed.
        searched: String,
        /// Underlying dynamic library error.
        detail: String,
    },
    /// The loader was present, but no active OpenXR runtime could be started.
    #[error("no active OpenXR runtime: {0}")]
    RuntimeNotFound(String),
    /// The runtime started, but no head-mounted display is connected or active.
    #[error("no VR headset connected: {0}")]
    NoHeadset(String),
    /// The graphics backend of `rsz-render` is not supported by the runtime or this platform.
    #[error("graphics backend {backend} cannot be used with OpenXR: {detail}")]
    UnsupportedGraphics {
        /// Backend name (e.g. `"Metal"`, `"Vulkan"`, `"Dx12"`).
        backend: String,
        /// Concrete reason.
        detail: String,
    },
    /// VR is switched off in settings.
    #[error("VR headset support is disabled")]
    Disabled,
}

/// Lifecycle state of an active headset session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    /// Session created, waiting for runtime readiness.
    Idle,
    /// Runtime is ready to start the stereo frame loop.
    Ready,
    /// Active frame loop, but the headset is not showing our frames (e.g. dashboard or not yet worn).
    Synchronized,
    /// Headset is worn and showing our frames, but another overlay owns controller focus.
    Visible,
    /// Headset is worn, showing our frames, and delivering controller input.
    Focused,
    /// Headset was taken off (proximity off or returned to synchronized after being worn).
    TakenOff,
    /// Runtime asked the session to stop.
    Stopping,
    /// Runtime or graphics connection was lost; the session cannot recover without recreating.
    Lost,
    /// User or runtime asked to exit VR (`VREvent_Quit` / `SessionState::EXITING`).
    Exiting,
}

impl SessionState {
    /// Whether the headset is currently worn and displaying frames.
    pub fn is_worn(self) -> bool {
        matches!(self, SessionState::Visible | SessionState::Focused)
    }

    /// Whether controller input should be delivered to the cab.
    pub fn is_focused(self) -> bool {
        self == SessionState::Focused
    }

    /// Whether the headset was explicitly taken off.
    pub fn is_taken_off(self) -> bool {
        self == SessionState::TakenOff
    }

    /// Whether the session or runtime has been lost.
    pub fn is_lost(self) -> bool {
        self == SessionState::Lost
    }

    /// Whether the application should end the VR session.
    pub fn should_exit(self) -> bool {
        matches!(
            self,
            SessionState::Stopping | SessionState::Lost | SessionState::Exiting
        )
    }
}

/// Everything the application needs to draw and interact with one stereo VR frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInfo {
    /// Predicted display time in nanoseconds (OpenXR `XrTime`).
    pub predicted_display_time_ns: i64,
    /// Predicted display period in nanoseconds (inverse of headset refresh rate).
    pub predicted_display_period_ns: i64,
    /// Whether the application should render 3D views for this frame (`false` when taken off or hidden).
    pub should_render: bool,
    /// Current session lifecycle state.
    pub state: SessionState,
    /// Head pose in the recentered, seat-adjusted headset frame.
    pub head: Pose,
    /// Left and right eye poses and fields of view for this display time.
    pub eyes: [EyeView; 2],
    /// Whether eye orientation and position are currently tracked by the headset.
    pub pose_valid: bool,
    /// Left and right hand controller states in the same recentered, seat-adjusted frame.
    pub controllers: [ControllerState; 2],
}

impl FrameInfo {
    /// Builds world-space `rsz-render` cameras `[left, right]` from the player's cab seat pose.
    pub fn eye_cameras(&self, seat: &Pose, near: f32) -> [Camera; 2] {
        [self.eyes[0].camera(seat, near), self.eyes[1].camera(seat, near)]
    }
}

/// Acquired swapchain render targets for both eyes of the current frame.
#[derive(Debug)]
pub struct EyeTargets {
    /// Swapchain texture views `[left, right]`.
    pub views: [wgpu::TextureView; 2],
    /// Texture format shared by both swapchains.
    pub format: wgpu::TextureFormat,
    /// Pixel dimensions `[left, right]`.
    pub sizes: [(u32, u32); 2],
}

impl EyeTargets {
    /// Builds a `rsz-render` [`Target`] for one eye.
    pub fn target(&self, eye: Eye) -> Target<'_> {
        let i = eye.index();
        Target {
            view: &self.views[i],
            format: self.format,
            size: self.sizes[i],
        }
    }

    /// Builds a `rsz-render` [`ExtraView`] for the right eye so both eyes render in one
    /// [`Renderer::render_views`](rsz_render::Renderer::render_views) call with shared exposure.
    pub fn right_extra_view(&self, id: u64, camera: Camera, cut: bool) -> ExtraView<'_> {
        let mut view = ExtraView::new(id, camera, ViewTarget::Picture(self.target(Eye::Right)));
        view.own_exposure = false;
        view.cut = cut;
        view
    }
}

/// Haptic vibration request for a controller.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HapticPulse {
    /// Duration in seconds (clamped to `[0.0, 10.0]`).
    pub duration_seconds: f32,
    /// Vibration amplitude in `[0.0, 1.0]`.
    pub amplitude: f32,
    /// Frequency in Hz, or `0.0` for runtime default (`FREQUENCY_UNSPECIFIED`).
    pub frequency_hz: f32,
}

impl From<HapticCue> for HapticPulse {
    fn from(cue: HapticCue) -> Self {
        Self {
            duration_seconds: cue.duration_seconds(),
            amplitude: cue.amplitude(),
            frequency_hz: cue.frequency_hz(),
        }
    }
}

/// Occluded peripheral area of an eye's lens that does not need shading.
///
/// Vertices are in normalized device coordinates `[-1, 1]` (`x` right, `y` up). Drawing this
/// triangle list into the depth buffer at the near plane (`1.0` in `rsz-render`'s reversed depth)
/// lets early-Z reject unseen pixels, matching `hiddenarea.vert`/`hiddenarea.frag` in MaSzyna.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HiddenAreaMesh {
    /// 2D vertex positions in NDC `[-1, 1]`.
    pub vertices: Vec<[f32; 2]>,
    /// Triangle list indices into `vertices` (length is a multiple of 3).
    pub indices: Vec<u32>,
}

impl HiddenAreaMesh {
    /// Whether the mesh contains at least one triangle.
    pub fn is_empty(&self) -> bool {
        self.indices.len() < 3 || self.vertices.is_empty()
    }

    /// Number of triangles in the mask.
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Converts OpenXR `XR_KHR_visibility_mask` vertices (tangent space on `z = -1`) into NDC
    /// using the eye's [`Fov`].
    pub fn from_openxr_mask(vertices: &[[f32; 2]], indices: &[u32], fov: Fov) -> Self {
        if !fov.is_valid() || vertices.is_empty() || indices.len() < 3 {
            return Self::default();
        }
        let [left, right, down, up] = fov.slopes();
        let inv_w = 2.0 / (right - left);
        let inv_h = 2.0 / (up - down);
        let ndc = vertices
            .iter()
            .map(|&[x, y]| [(x - left) * inv_w - 1.0, (y - down) * inv_h - 1.0])
            .collect();
        let tri_len = indices.len() - (indices.len() % 3);
        let valid_indices = indices[..tri_len]
            .iter()
            .copied()
            .filter(|&idx| (idx as usize) < vertices.len())
            .collect::<Vec<_>>();
        let valid_len = valid_indices.len() - (valid_indices.len() % 3);
        Self {
            vertices: ndc,
            indices: valid_indices[..valid_len].to_vec(),
        }
    }

    /// Converts OpenVR-style unindexed `[0, 1]` UV triangles into NDC (`xy * 2 - 1`, matching
    /// `shaders/ogl46/hiddenarea.vert`).
    pub fn from_uv_triangles(vertices: &[[f32; 2]]) -> Self {
        let tri_len = vertices.len() - (vertices.len() % 3);
        let ndc: Vec<[f32; 2]> = vertices[..tri_len]
            .iter()
            .map(|&[u, v]| [u * 2.0 - 1.0, v * 2.0 - 1.0])
            .collect();
        let indices = (0..ndc.len() as u32).collect();
        Self {
            vertices: ndc,
            indices,
        }
    }
}

/// Plain triangle geometry for the controller pointer beam (`vr/openvr_imp.cpp:139-149`).
#[derive(Clone, Debug, PartialEq)]
pub struct PointerMesh {
    /// Vertex positions in controller aim space, metres.
    pub positions: [[f32; 3]; 6],
    /// Triangle list indices.
    pub indices: [u32; 6],
}

/// Double-sided 2 m pointer beam from `vr/openvr_imp.cpp:139-149`, ready to upload as a
/// `rsz_render::PreparedModel` via `Resources::keep_model`.
pub fn pointer_ray_mesh() -> PointerMesh {
    PointerMesh {
        positions: [
            [0.005, 0.0, 0.0],
            [-0.005, 0.0, 0.0],
            [0.0, 0.0, -2.0],
            [0.0, 0.0, -2.0],
            [-0.005, 0.0, 0.0],
            [0.005, 0.0, 0.0],
        ],
        indices: [0, 1, 2, 3, 4, 5],
    }
}

/// Errors returned during an active VR headset session.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum XrError {
    /// The OpenXR session or runtime was lost and must be closed or recreated.
    #[error("VR session was lost: {0}")]
    SessionLost(String),
    /// Frame lifecycle calls happened out of order (e.g. `end_frame` without `begin_frame`).
    #[error("invalid VR frame call order: {0}")]
    InvalidFrameOrder(&'static str),
    /// Swapchain acquisition, copy, or submission failed.
    #[error("VR swapchain error: {0}")]
    Swapchain(String),
    /// Runtime error from OpenXR.
    #[error("OpenXR runtime error: {0}")]
    Runtime(String),
}

/// Helper used in tests to check asymmetric clip projection.
#[allow(dead_code)]
pub(crate) fn project_clip(camera: &Camera, point: DVec3) -> Vec4 {
    let view = rsz_render::camera::View::new(camera, camera.aspect.unwrap_or(1.0), glam::Vec2::ZERO);
    let rel = (point - camera.position).as_vec3();
    view.clip * rel.extend(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DQuat;

    #[test]
    fn fov_slopes_match_rsz_render_camera_edges() {
        let fov = Fov::from_slopes(-1.1, 0.9, -1.0, 0.85);
        assert!(fov.is_valid());
        let eye = EyeView {
            pose: Pose::IDENTITY,
            fov,
        };
        let cam = eye.camera(&Pose::IDENTITY, 0.05);
        let [l, r, d, u] = fov.slopes();
        let bottom_left = project_clip(&cam, DVec3::new(f64::from(l) * 4.0, f64::from(d) * 4.0, -4.0));
        let top_right = project_clip(&cam, DVec3::new(f64::from(r) * 4.0, f64::from(u) * 4.0, -4.0));
        assert!((bottom_left.x / bottom_left.w + 1.0).abs() < 1e-4);
        assert!((bottom_left.y / bottom_left.w + 1.0).abs() < 1e-4);
        assert!((top_right.x / top_right.w - 1.0).abs() < 1e-4);
        assert!((top_right.y / top_right.w - 1.0).abs() < 1e-4);
    }

    #[test]
    fn projection_corners_match_cpp_openvr_layout() {
        let fov = Fov::from_slopes(-1.0, 0.8, -0.9, 0.9);
        let ipd_left = DMat4::from_translation(DVec3::new(-0.032, 0.0, 0.0));
        let [pe, pa, pb, pc] = fov.projection_corners(ipd_left);
        assert!((pe - DVec3::new(-0.032, 0.0, 0.0)).length() < 1e-9);
        assert!((pa - DVec3::new(-1.032, 0.9, -1.0)).length() < 1e-6);
        assert!((pb - DVec3::new(0.768, 0.9, -1.0)).length() < 1e-6);
        assert!((pc - DVec3::new(-1.032, -0.9, -1.0)).length() < 1e-6);
    }

    #[test]
    fn hidden_area_conversions_map_to_ndc() {
        let fov = Fov::from_slopes(-1.0, 1.0, -1.0, 1.0);
        let xr_mask =
            HiddenAreaMesh::from_openxr_mask(&[[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0]], &[0, 1, 2], fov);
        assert_eq!(xr_mask.triangle_count(), 1);
        assert_eq!(xr_mask.vertices, [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0]]);

        let uv_mask = HiddenAreaMesh::from_uv_triangles(&[[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]);
        assert_eq!(uv_mask.triangle_count(), 1);
        assert_eq!(uv_mask.vertices, [[-1.0, -1.0], [1.0, -1.0], [0.0, 1.0]]);
    }

    #[test]
    fn eye_camera_places_left_and_right_eyes_in_world_space() {
        let seat = Pose {
            position: DVec3::new(50_000.0, 2.5, -10_000.0),
            rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
        };
        let left = EyeView {
            pose: Pose {
                position: DVec3::new(-0.032, 0.0, 0.0),
                rotation: DQuat::IDENTITY,
            },
            fov: Fov::default(),
        };
        let right = EyeView {
            pose: Pose {
                position: DVec3::new(0.032, 0.0, 0.0),
                rotation: DQuat::IDENTITY,
            },
            fov: Fov::default(),
        };
        let cam_l = left.camera(&seat, 0.05);
        let cam_r = right.camera(&seat, 0.05);
        assert!((cam_l.position.distance(cam_r.position) - 0.064).abs() < 1e-9);
    }

    #[test]
    fn pointer_mesh_keeps_cpp_dimensions() {
        let mesh = pointer_ray_mesh();
        assert_eq!(mesh.positions[0], [0.005, 0.0, 0.0]);
        assert_eq!(mesh.positions[1], [-0.005, 0.0, 0.0]);
        assert_eq!(mesh.positions[2], [0.0, 0.0, -2.0]);
        assert_eq!(mesh.indices.len(), 6);
    }
}
