// SPDX-License-Identifier: MPL-2.0
//! Pose script files for the stand-in headset ([`crate::MockHeadset`]).
//!
//! A script is a JSON document describing eye sizes, fields of view, optional hidden-area masks,
//! and a sequence of frames with head poses, controller rays/buttons, and session states (including
//! taken-off and lost-session transitions). All parsed files are treated as hostile input.

use std::fs;
use std::path::Path;

use glam::{DQuat, DVec3};
use rsz_core::Pose;
use rsz_input::xr::ControllerState;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::types::{EyeInfo, EyeView, Fov, HiddenAreaMesh, SessionState};

/// Maximum pose-script file size accepted from disk (4 MiB).
pub const MAX_SCRIPT_BYTES: usize = 4 * 1024 * 1024;
/// Maximum number of frames accepted in a single pose script.
pub const MAX_SCRIPT_FRAMES: usize = 100_000;
/// Maximum number of vertices in a hidden-area mask loaded from a script.
pub const MAX_MASK_VERTICES: usize = 65_536;
/// Default interpupillary distance when a frame gives a single head pose, metres.
pub const DEFAULT_IPD: f64 = 0.064;
/// Default frame display period (90 Hz), nanoseconds.
pub const DEFAULT_PERIOD_NS: i64 = 11_111_111;

/// Why a pose script file could not be loaded or validated.
#[derive(Debug, Error)]
pub enum ScriptError {
    /// Reading the file failed.
    #[error("{path}: cannot read pose script: {source}")]
    Io {
        /// File path that failed.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// File exceeded [`MAX_SCRIPT_BYTES`].
    #[error("{path}: pose script is too large ({bytes} bytes, limit {MAX_SCRIPT_BYTES})")]
    TooLarge {
        /// File path or label.
        path: String,
        /// Actual size in bytes.
        bytes: usize,
    },
    /// Invalid JSON syntax or structure.
    #[error("{path}:{line}: invalid pose script JSON: {message}")]
    Parse {
        /// File path or label.
        path: String,
        /// 1-based line number reported by the parser.
        line: usize,
        /// Error detail.
        message: String,
    },
    /// Parsed data violated physical or safety bounds.
    #[error("{path}: invalid pose script value: {message}")]
    Validation {
        /// File path or label.
        path: String,
        /// Validation error message.
        message: String,
    },
}

/// Pose description in a script file: position in metres and orientation as yaw/pitch/roll degrees
/// or an explicit `[x, y, z, w]` quaternion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseSpec {
    /// Position `[x, y, z]` in metres (`+X` right, `+Y` up, `-Z` forward).
    #[serde(default)]
    pub position: [f64; 3],
    /// Yaw around `+Y` (left positive), degrees. Ignored when `quaternion` is given.
    #[serde(default)]
    pub yaw_deg: f64,
    /// Pitch around `+X` (up positive), degrees. Ignored when `quaternion` is given.
    #[serde(default)]
    pub pitch_deg: f64,
    /// Roll around `+Z` (counter-clockwise positive), degrees. Ignored when `quaternion` is given.
    #[serde(default)]
    pub roll_deg: f64,
    /// Optional unit quaternion `[x, y, z, w]` overriding Euler degrees.
    #[serde(default)]
    pub quaternion: Option<[f64; 4]>,
}

impl Default for PoseSpec {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            roll_deg: 0.0,
            quaternion: None,
        }
    }
}

impl PoseSpec {
    /// Converts the specification into a validated [`Pose`].
    pub fn to_pose(self) -> Result<Pose, String> {
        if !self.position.iter().all(|v| v.is_finite() && v.abs() <= 100.0) {
            return Err("pose position must be finite and within 100 m".into());
        }
        let rotation = if let Some([x, y, z, w]) = self.quaternion {
            if ![x, y, z, w].iter().all(|v| v.is_finite()) {
                return Err("pose quaternion must be finite".into());
            }
            let q = DQuat::from_xyzw(x, y, z, w);
            if q.length_squared() < 1e-8 {
                return Err("pose quaternion cannot be zero".into());
            }
            q.normalize()
        } else {
            if ![self.yaw_deg, self.pitch_deg, self.roll_deg]
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 720.0)
            {
                return Err("pose angles must be finite and within 720 degrees".into());
            }
            (DQuat::from_rotation_y(self.yaw_deg.to_radians())
                * DQuat::from_rotation_x(self.pitch_deg.to_radians())
                * DQuat::from_rotation_z(self.roll_deg.to_radians()))
            .normalize()
        };
        Ok(Pose {
            position: DVec3::from_array(self.position),
            rotation,
        })
    }
}

/// Asymmetric field of view in degrees for human-readable pose files.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FovSpec {
    /// Left angle, degrees (negative).
    pub left_deg: f32,
    /// Right angle, degrees (positive).
    pub right_deg: f32,
    /// Down angle, degrees (negative).
    pub down_deg: f32,
    /// Up angle, degrees (positive).
    pub up_deg: f32,
}

impl Default for FovSpec {
    fn default() -> Self {
        Self {
            left_deg: -45.0,
            right_deg: 45.0,
            down_deg: -45.0,
            up_deg: 45.0,
        }
    }
}

impl FovSpec {
    /// Converts to radians and validates bounds.
    pub fn to_fov(self) -> Result<Fov, String> {
        let fov = Fov {
            left: self.left_deg.to_radians(),
            right: self.right_deg.to_radians(),
            down: self.down_deg.to_radians(),
            up: self.up_deg.to_radians(),
        };
        if !fov.is_valid() {
            return Err(format!("invalid FOV angles: {self:?}"));
        }
        Ok(fov)
    }
}

/// Controller pose and buttons in one script frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ControllerSpec {
    /// Whether this controller is connected and tracked.
    #[serde(default)]
    pub connected: bool,
    /// Aim pose in headset-local space.
    #[serde(default)]
    pub aim: PoseSpec,
    /// Primary button state.
    #[serde(default)]
    pub primary: bool,
    /// Secondary button state.
    #[serde(default)]
    pub secondary: bool,
    /// Recenter button state.
    #[serde(default)]
    pub recenter: bool,
    /// Analogue squeeze in `[0, 1]`.
    #[serde(default)]
    pub squeeze: f32,
    /// Thumbstick `[x, y]` in `[-1, 1]`.
    #[serde(default)]
    pub thumbstick: [f32; 2],
}

impl ControllerSpec {
    /// Validates and converts into [`ControllerState`].
    pub fn to_state(self) -> Result<ControllerState, String> {
        let aim = self.aim.to_pose()?;
        let squeeze = if self.squeeze.is_finite() {
            self.squeeze.clamp(0.0, 1.0)
        } else {
            return Err("controller squeeze must be finite".into());
        };
        if !self.thumbstick.iter().all(|v| v.is_finite()) {
            return Err("controller thumbstick must be finite".into());
        }
        Ok(ControllerState {
            connected: self.connected,
            aim,
            primary: self.primary,
            secondary: self.secondary,
            recenter: self.recenter,
            squeeze,
            thumbstick: self.thumbstick.map(|v| v.clamp(-1.0, 1.0)),
        })
    }
}

/// One frame in a [`PoseScript`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScriptFrame {
    /// Predicted display time in nanoseconds. If omitted, steps by `period_ns`.
    #[serde(default)]
    pub display_time_ns: Option<i64>,
    /// Session state for this frame (defaults to `Focused`).
    #[serde(default = "default_focused")]
    pub state: SessionState,
    /// Head pose in raw headset space.
    #[serde(default)]
    pub head: PoseSpec,
    /// Interpupillary distance in metres (used when `eyes` is omitted).
    #[serde(default = "default_ipd")]
    pub ipd: f64,
    /// Optional explicit left and right eye poses in raw headset space.
    #[serde(default)]
    pub eyes: Option<[PoseSpec; 2]>,
    /// Optional per-frame FOV override `[left, right]`.
    #[serde(default)]
    pub fov: Option<[FovSpec; 2]>,
    /// Whether the head pose is tracked (`true` by default).
    #[serde(default = "default_true")]
    pub pose_valid: bool,
    /// Left and right hand controllers `[left, right]`.
    #[serde(default)]
    pub controllers: [ControllerSpec; 2],
}

fn default_focused() -> SessionState {
    SessionState::Focused
}

fn default_ipd() -> f64 {
    DEFAULT_IPD
}

fn default_true() -> bool {
    true
}

impl Default for ScriptFrame {
    fn default() -> Self {
        Self {
            display_time_ns: None,
            state: SessionState::Focused,
            head: PoseSpec::default(),
            ipd: DEFAULT_IPD,
            eyes: None,
            fov: None,
            pose_valid: true,
            controllers: [ControllerSpec::default(); 2],
        }
    }
}

/// A complete pose-playback file for [`crate::MockHeadset`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseScript {
    /// Display name of the simulated headset.
    #[serde(default = "default_system_name")]
    pub system_name: String,
    /// Render target size `(width, height)` for each eye `[left, right]`.
    #[serde(default = "default_eye_sizes")]
    pub eye_sizes: [(u32, u32); 2],
    /// Default asymmetric FOVs `[left, right]`.
    #[serde(default)]
    pub fov: [FovSpec; 2],
    /// Optional hidden-area meshes `[left, right]` in NDC `[-1, 1]`.
    #[serde(default)]
    pub hidden_area: [Option<HiddenAreaMesh>; 2],
    /// Display period between frames in nanoseconds (default 90 Hz).
    #[serde(default = "default_period")]
    pub period_ns: i64,
    /// Whether playback repeats the last frame after the script ends (`true`) or loops (`false`).
    #[serde(default = "default_true")]
    pub hold_last: bool,
    /// Sequence of frames.
    pub frames: Vec<ScriptFrame>,
}

fn default_system_name() -> String {
    "Mock XR Headset".into()
}

fn default_eye_sizes() -> [(u32, u32); 2] {
    [(1280, 1280), (1280, 1280)]
}

fn default_period() -> i64 {
    DEFAULT_PERIOD_NS
}

impl PoseScript {
    /// Reads and validates a pose script from a JSON file on disk.
    pub fn from_file(path: &Path) -> Result<Self, ScriptError> {
        let label = path.display().to_string();
        let meta = fs::metadata(path).map_err(|source| ScriptError::Io {
            path: label.clone(),
            source,
        })?;
        let len = usize::try_from(meta.len()).unwrap_or(usize::MAX);
        if len > MAX_SCRIPT_BYTES {
            return Err(ScriptError::TooLarge {
                path: label,
                bytes: len,
            });
        }
        let text = fs::read_to_string(path).map_err(|source| ScriptError::Io {
            path: label.clone(),
            source,
        })?;
        Self::parse_labeled(&text, &label)
    }

    /// Parses and validates a pose script from a JSON string.
    pub fn parse(text: &str) -> Result<Self, ScriptError> {
        Self::parse_labeled(text, "<script>")
    }

    fn parse_labeled(text: &str, label: &str) -> Result<Self, ScriptError> {
        if text.len() > MAX_SCRIPT_BYTES {
            return Err(ScriptError::TooLarge {
                path: label.to_owned(),
                bytes: text.len(),
            });
        }
        let script: Self = serde_json::from_str(text).map_err(|err| ScriptError::Parse {
            path: label.to_owned(),
            line: err.line(),
            message: err.to_string(),
        })?;
        script.validate(label)?;
        Ok(script)
    }

    /// Validates all limits, eye sizes, FOVs, masks, and frame poses.
    pub fn validate(&self, label: &str) -> Result<(), ScriptError> {
        let err = |message: String| ScriptError::Validation {
            path: label.to_owned(),
            message,
        };
        if self.frames.is_empty() {
            return Err(err("pose script must contain at least one frame".into()));
        }
        if self.frames.len() > MAX_SCRIPT_FRAMES {
            return Err(err(format!(
                "too many frames ({}, limit {MAX_SCRIPT_FRAMES})",
                self.frames.len()
            )));
        }
        if self.period_ns <= 0 {
            return Err(err("period_ns must be positive".into()));
        }
        for (i, &(w, h)) in self.eye_sizes.iter().enumerate() {
            if !(1..=16384).contains(&w) || !(1..=16384).contains(&h) {
                return Err(err(format!("eye {i} size ({w}, {h}) out of range 1..=16384")));
            }
        }
        for (i, fov) in self.fov.iter().enumerate() {
            fov.to_fov().map_err(|m| err(format!("default eye {i}: {m}")))?;
        }
        for (i, mask) in self.hidden_area.iter().enumerate() {
            if let Some(mask) = mask {
                if mask.vertices.len() > MAX_MASK_VERTICES {
                    return Err(err(format!(
                        "eye {i} hidden-area mesh exceeds {MAX_MASK_VERTICES} vertices"
                    )));
                }
                if !mask.vertices.iter().all(|v| v[0].is_finite() && v[1].is_finite()) {
                    return Err(err(format!("eye {i} hidden-area vertices must be finite")));
                }
                if !mask.indices.len().is_multiple_of(3) {
                    return Err(err(format!("eye {i} hidden-area indices must be triangles")));
                }
                if mask
                    .indices
                    .iter()
                    .any(|&idx| (idx as usize) >= mask.vertices.len())
                {
                    return Err(err(format!("eye {i} hidden-area index out of bounds")));
                }
            }
        }
        for (idx, frame) in self.frames.iter().enumerate() {
            frame
                .head
                .to_pose()
                .map_err(|m| err(format!("frame {idx} head: {m}")))?;
            if !frame.ipd.is_finite() || !(0.0..=0.25).contains(&frame.ipd) {
                return Err(err(format!("frame {idx} ipd must be in 0..=0.25 m")));
            }
            if let Some(eyes) = frame.eyes {
                for (e, eye) in eyes.iter().enumerate() {
                    eye.to_pose()
                        .map_err(|m| err(format!("frame {idx} eye {e}: {m}")))?;
                }
            }
            if let Some(fovs) = frame.fov {
                for (e, fov) in fovs.iter().enumerate() {
                    fov.to_fov()
                        .map_err(|m| err(format!("frame {idx} fov {e}: {m}")))?;
                }
            }
            for (h, hand) in frame.controllers.iter().enumerate() {
                hand.to_state()
                    .map_err(|m| err(format!("frame {idx} controller {h}: {m}")))?;
            }
        }
        Ok(())
    }

    /// Eye info structures derived from `eye_sizes`.
    pub fn eye_infos(&self) -> [EyeInfo; 2] {
        self.eye_sizes.map(|size| EyeInfo {
            size,
            max_size: (size.0.max(4096), size.1.max(4096)),
            sample_count: 1,
        })
    }

    /// Evaluates frame `index` into raw headset-space head pose, eye views, and controllers.
    pub(crate) fn eval_frame(&self, index: usize) -> (Pose, [EyeView; 2], [ControllerState; 2]) {
        let frame = &self.frames[index];
        let head = frame.head.to_pose().unwrap_or(Pose::IDENTITY);
        let fovs = frame.fov.unwrap_or(self.fov);
        let eye_poses = if let Some([l, r]) = frame.eyes {
            [l.to_pose().unwrap_or(head), r.to_pose().unwrap_or(head)]
        } else {
            let half = frame.ipd * 0.5;
            [
                Pose {
                    position: head.to_parent(DVec3::new(-half, 0.0, 0.0)),
                    rotation: head.rotation,
                },
                Pose {
                    position: head.to_parent(DVec3::new(half, 0.0, 0.0)),
                    rotation: head.rotation,
                },
            ]
        };
        let eyes = [
            EyeView {
                pose: eye_poses[0],
                fov: fovs[0].to_fov().unwrap_or_default(),
            },
            EyeView {
                pose: eye_poses[1],
                fov: fovs[1].to_fov().unwrap_or_default(),
            },
        ];
        let controllers = [
            frame.controllers[0].to_state().unwrap_or_default(),
            frame.controllers[1].to_state().unwrap_or_default(),
        ];
        (head, eyes, controllers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parses_valid_script_and_computes_stereo_ipd() {
        let json = r#"{
            "system_name": "Test Cab HMD",
            "eye_sizes": [[1024, 1024], [1024, 1024]],
            "fov": [
                {"left_deg": -50, "right_deg": 42, "down_deg": -45, "up_deg": 45},
                {"left_deg": -42, "right_deg": 50, "down_deg": -45, "up_deg": 45}
            ],
            "frames": [
                {
                    "head": {"position": [0.0, 1.2, 0.0], "yaw_deg": 0.0},
                    "ipd": 0.066
                }
            ]
        }"#;
        let script = PoseScript::parse(json).unwrap();
        let (head, eyes, _) = script.eval_frame(0);
        assert_eq!(head.position, DVec3::new(0.0, 1.2, 0.0));
        assert!((eyes[0].pose.position.x + 0.033).abs() < 1e-9);
        assert!((eyes[1].pose.position.x - 0.033).abs() < 1e-9);
    }

    #[test]
    fn rejects_empty_frames_and_bad_bounds() {
        assert!(PoseScript::parse(r#"{"frames": []}"#).is_err());
        assert!(PoseScript::parse(r#"{"eye_sizes": [[0, 100], [100, 100]], "frames": [{}]}"#).is_err());
        assert!(PoseScript::parse(r#"{"frames": [{"ipd": -0.1}]}"#).is_err());
        assert!(PoseScript::parse(r#"{"frames": [{"head": {"position": [1000, 0, 0]}}]}"#).is_err());
    }

    proptest! {
        #[test]
        fn parser_never_panics_on_hostile_input(garbage in ".*") {
            let _ = PoseScript::parse(&garbage);
        }
    }
}
