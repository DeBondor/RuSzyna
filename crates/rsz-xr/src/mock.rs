// SPDX-License-Identifier: MPL-2.0
//! Stand-in headset driven by a pose script file, for tests without VR hardware or OpenXR.

use std::path::Path;

use rsz_input::xr::{ControllerState, Hand};
use rsz_render::Gpu;

use crate::Headset;
use crate::lifecycle::{Lifecycle, SessionEvent};
use crate::script::{PoseScript, ScriptError, ScriptFrame};
use crate::seat::SeatFrame;
use crate::types::{
    Eye, EyeInfo, EyeTargets, EyeView, FrameInfo, GraphicsApi, HapticPulse, HeadsetInfo, HiddenAreaMesh,
    SessionState, XrError,
};

/// Record of one frame submitted to [`MockHeadset`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SubmittedFrame {
    /// Predicted display time of the submitted frame, nanoseconds.
    pub predicted_display_time_ns: i64,
    /// Left and right eye views active when the frame was submitted.
    pub eyes: [EyeView; 2],
    /// Whether actual rendered images were handed in (`false` when `!should_render`).
    pub rendered: bool,
}

/// Stand-in [`Headset`] that plays back poses and controller inputs from a [`PoseScript`].
///
/// Never loads an OpenXR library, starts a runtime, or opens a window. When given a [`Gpu`] via
/// [`Self::with_gpu`], it creates real offscreen `wgpu` textures for both eyes so `rsz-render`
/// can render full stereo frames into it.
#[derive(Debug)]
pub struct MockHeadset {
    script: PoseScript,
    info: HeadsetInfo,
    seat: SeatFrame,
    cursor: usize,
    next_time_ns: i64,
    state: SessionState,
    forced_state: Option<SessionState>,
    /// Once something was made to happen, the state comes of that.
    life: Option<Lifecycle>,
    in_frame: Option<FrameInfo>,
    acquired: bool,
    eye_textures: Option<[wgpu::Texture; 2]>,
    format: wgpu::TextureFormat,
    submitted: Vec<SubmittedFrame>,
    haptics: Vec<(Hand, HapticPulse)>,
}

impl MockHeadset {
    /// Loads a pose script from a JSON file on disk (without GPU textures).
    pub fn from_file(path: &Path) -> Result<Self, ScriptError> {
        Ok(Self::new(PoseScript::from_file(path)?))
    }

    /// Creates a headless stand-in headset from an already-parsed [`PoseScript`].
    pub fn new(script: PoseScript) -> Self {
        let eyes = script.eye_infos();
        let has_mask = script.hidden_area.iter().any(Option::is_some);
        let initial_state = script.frames.first().map_or(SessionState::Focused, |f| f.state);
        let info = HeadsetInfo {
            runtime_name: "MockXR".into(),
            runtime_version: (1, 0, 0),
            system_name: script.system_name.clone(),
            graphics: GraphicsApi::Mock,
            eyes,
            has_visibility_mask: has_mask,
            has_user_presence: true,
        };
        Self {
            script,
            info,
            seat: SeatFrame::new(),
            cursor: 0,
            next_time_ns: 1_000_000_000,
            state: initial_state,
            forced_state: None,
            life: None,
            in_frame: None,
            acquired: false,
            eye_textures: None,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            submitted: Vec::new(),
            haptics: Vec::new(),
        }
    }

    /// Creates a stand-in headset with real offscreen `wgpu` eye textures on `gpu`, so
    /// [`Headset::acquire_targets`] and [`Headset::submit_textures`] work with `rsz-render`.
    pub fn with_gpu(script: PoseScript, gpu: &Gpu) -> Self {
        let mut mock = Self::new(script);
        let make = |label, (width, height)| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: mock.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
        };
        mock.eye_textures = Some([
            make("mock_xr_left", mock.info.eyes[0].size),
            make("mock_xr_right", mock.info.eyes[1].size),
        ]);
        mock
    }

    /// Forces the session into a specific state (e.g. `SessionState::TakenOff` or `SessionState::Lost`).
    /// Pass `None` to resume reading states from the script.
    pub fn override_state(&mut self, state: Option<SessionState>) {
        self.forced_state = state;
        if let Some(state) = state {
            self.state = state;
        }
    }

    /// Lets something happen to the session, through the same [`Lifecycle`] as with a real runtime. From then on the state comes of what
    /// has happened, and no longer of the script.
    pub fn happen(&mut self, event: SessionEvent) {
        let life = self.life.get_or_insert_default();
        life.happen(event);
        self.state = life.state();
    }

    /// From the next frame on the head, the eyes and the controllers are as `frame` says. A frame which isn't valid changes nothing.
    pub fn show_frame(&mut self, frame: ScriptFrame) -> Result<(), ScriptError> {
        let mut script = self.script.clone();
        script.frames = vec![frame];
        script.hold_last = true;
        script.validate("frame")?;
        self.script = script;
        self.cursor = 0;
        Ok(())
    }

    /// Simulates a sudden OpenXR session loss.
    pub fn lose_session(&mut self) {
        self.override_state(Some(SessionState::Lost));
    }

    /// All frames submitted via [`Headset::end_frame`] or [`Headset::submit_textures`].
    pub fn submitted_frames(&self) -> &[SubmittedFrame] {
        &self.submitted
    }

    /// All haptic pulses recorded via [`Headset::vibrate`].
    pub fn haptics_log(&self) -> &[(Hand, HapticPulse)] {
        &self.haptics
    }

    /// Underlying eye texture when created with [`Self::with_gpu`], for pixel inspection in tests.
    pub fn eye_texture(&self, eye: Eye) -> Option<&wgpu::Texture> {
        self.eye_textures.as_ref().map(|tex| &tex[eye.index()])
    }

    fn current_index(&self) -> usize {
        let len = self.script.frames.len();
        if self.cursor < len {
            self.cursor
        } else if self.script.hold_last {
            len - 1
        } else {
            self.cursor % len
        }
    }
}

impl Headset for MockHeadset {
    fn info(&self) -> &HeadsetInfo {
        &self.info
    }

    fn state(&self) -> SessionState {
        self.state
    }

    fn eye_info(&self, eye: Eye) -> EyeInfo {
        self.info.eyes[eye.index()]
    }

    fn hidden_area_mesh(&self, eye: Eye) -> Option<&HiddenAreaMesh> {
        self.script.hidden_area[eye.index()].as_ref()
    }

    fn seat_height(&self) -> f64 {
        self.seat.seat_height()
    }

    fn set_seat_height(&mut self, metres: f64) {
        self.seat.set_seat_height(metres);
    }

    fn adjust_seat_height(&mut self, delta_metres: f64) {
        self.seat.adjust_seat_height(delta_metres);
    }

    fn recenter(&mut self) {
        self.seat.recenter();
    }

    fn begin_frame(&mut self) -> Result<FrameInfo, XrError> {
        if self.in_frame.is_some() {
            return Err(XrError::InvalidFrameOrder("begin_frame called before end_frame"));
        }
        let idx = self.current_index();
        self.cursor = self.cursor.saturating_add(1);
        let spec = &self.script.frames[idx];
        let happened = self.life.as_ref().map(Lifecycle::state);
        let state = self.forced_state.or(happened).unwrap_or(spec.state);
        self.state = state;
        if state.is_lost() {
            return Err(XrError::SessionLost("mock headset reported session loss".into()));
        }

        let display_time = spec.display_time_ns.unwrap_or(self.next_time_ns);
        self.next_time_ns = display_time.saturating_add(self.script.period_ns);

        let (raw_head, raw_eyes, raw_controllers) = self.script.eval_frame(idx);
        if spec.pose_valid {
            self.seat.observe_head(raw_head);
        }

        let head = self.seat.apply(raw_head);
        let eyes = [
            EyeView {
                pose: self.seat.apply(raw_eyes[0].pose),
                fov: raw_eyes[0].fov,
            },
            EyeView {
                pose: self.seat.apply(raw_eyes[1].pose),
                fov: raw_eyes[1].fov,
            },
        ];
        let controllers = if state.is_focused() {
            raw_controllers.map(|c| ControllerState {
                aim: self.seat.apply(c.aim),
                ..c
            })
        } else {
            // When the headset is taken off or unfocused, controllers do not send cab inputs.
            raw_controllers.map(|c| ControllerState {
                aim: self.seat.apply(c.aim),
                primary: false,
                secondary: false,
                recenter: false,
                squeeze: 0.0,
                thumbstick: [0.0, 0.0],
                ..c
            })
        };

        let frame = FrameInfo {
            predicted_display_time_ns: display_time,
            predicted_display_period_ns: self.script.period_ns,
            should_render: state.is_worn(),
            state,
            head,
            eyes,
            pose_valid: spec.pose_valid,
            controllers,
        };
        self.in_frame = Some(frame);
        self.acquired = false;
        Ok(frame)
    }

    fn acquire_targets(&mut self) -> Result<Option<EyeTargets>, XrError> {
        let Some(frame) = self.in_frame else {
            return Err(XrError::InvalidFrameOrder(
                "acquire_targets called outside begin_frame/end_frame",
            ));
        };
        if !frame.should_render {
            return Ok(None);
        }
        let Some(textures) = &self.eye_textures else {
            return Ok(None);
        };
        self.acquired = true;
        Ok(Some(EyeTargets {
            views: [
                textures[0].create_view(&wgpu::TextureViewDescriptor::default()),
                textures[1].create_view(&wgpu::TextureViewDescriptor::default()),
            ],
            format: self.format,
            sizes: [self.info.eyes[0].size, self.info.eyes[1].size],
        }))
    }

    fn submit_textures(&mut self, gpu: &Gpu, textures: [&wgpu::Texture; 2]) -> Result<(), XrError> {
        let Some(frame) = self.in_frame else {
            return Err(XrError::InvalidFrameOrder(
                "submit_textures called outside begin_frame/end_frame",
            ));
        };
        if frame.should_render
            && let Some(dst) = &self.eye_textures
        {
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("mock_xr_submit"),
                });
            for (src, dst) in textures.iter().zip(dst.iter()) {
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
            self.acquired = true;
        }
        self.end_frame()
    }

    fn end_frame(&mut self) -> Result<(), XrError> {
        let Some(frame) = self.in_frame.take() else {
            return Err(XrError::InvalidFrameOrder("end_frame called without begin_frame"));
        };
        let rendered = frame.should_render && (self.acquired || self.eye_textures.is_none());
        self.acquired = false;
        self.submitted.push(SubmittedFrame {
            predicted_display_time_ns: frame.predicted_display_time_ns,
            eyes: frame.eyes,
            rendered,
        });
        Ok(())
    }

    fn vibrate(&mut self, hand: Hand, pulse: HapticPulse) -> Result<(), XrError> {
        if self.state.is_lost() {
            return Err(XrError::SessionLost("cannot vibrate on lost session".into()));
        }
        self.haptics.push((
            hand,
            HapticPulse {
                duration_seconds: pulse.duration_seconds.clamp(0.0, 10.0),
                amplitude: pulse.amplitude.clamp(0.0, 1.0),
                frequency_hz: pulse.frequency_hz.max(0.0),
            },
        ));
        Ok(())
    }

    fn stop_haptics(&mut self, hand: Hand) -> Result<(), XrError> {
        if self.state.is_lost() {
            return Err(XrError::SessionLost("cannot stop haptics on lost session".into()));
        }
        self.haptics.push((
            hand,
            HapticPulse {
                duration_seconds: 0.0,
                amplitude: 0.0,
                frequency_hz: 0.0,
            },
        ));
        Ok(())
    }
}

/// Helper to build a simple one-frame script in unit tests.
#[cfg(test)]
pub(crate) fn simple_script() -> PoseScript {
    use crate::script::ScriptFrame;
    PoseScript {
        system_name: "Unit Test HMD".into(),
        eye_sizes: [(64, 64), (64, 64)],
        fov: [Default::default(); 2],
        hidden_area: [None, None],
        period_ns: 11_111_111,
        hold_last: true,
        frames: vec![ScriptFrame::default()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_order_is_enforced() {
        let mut hmd = MockHeadset::new(simple_script());
        assert!(matches!(hmd.end_frame(), Err(XrError::InvalidFrameOrder(_))));
        assert!(matches!(
            hmd.acquire_targets(),
            Err(XrError::InvalidFrameOrder(_))
        ));
        let _ = hmd.begin_frame().unwrap();
        assert!(matches!(hmd.begin_frame(), Err(XrError::InvalidFrameOrder(_))));
        hmd.end_frame().unwrap();
        assert_eq!(hmd.submitted_frames().len(), 1);
    }

    #[test]
    fn lost_session_stops_frames_and_haptics() {
        let mut hmd = MockHeadset::new(simple_script());
        hmd.lose_session();
        assert!(hmd.state().is_lost());
        assert!(matches!(hmd.begin_frame(), Err(XrError::SessionLost(_))));
        assert!(matches!(
            hmd.vibrate(
                Hand::Right,
                HapticPulse {
                    duration_seconds: 0.05,
                    amplitude: 0.5,
                    frequency_hz: 0.0,
                },
            ),
            Err(XrError::SessionLost(_))
        ));
    }

    #[test]
    fn put_on_again_it_draws_again() {
        use crate::lifecycle::RuntimeState as R;
        let mut hmd = MockHeadset::new(simple_script());
        let mut renders = |event| {
            hmd.happen(event);
            let frame = hmd.begin_frame().unwrap();
            hmd.end_frame().unwrap();
            (frame.should_render, frame.state)
        };
        assert_eq!(
            renders(SessionEvent::State(R::Focused)),
            (true, SessionState::Focused)
        );
        assert_eq!(
            renders(SessionEvent::Presence(false)),
            (false, SessionState::TakenOff)
        );
        assert_eq!(
            renders(SessionEvent::Presence(true)),
            (true, SessionState::Focused)
        );
        // longer away, the runtime stops the session and begins it again
        assert_eq!(
            renders(SessionEvent::State(R::Stopping)),
            (false, SessionState::Stopping)
        );
        assert_eq!(
            renders(SessionEvent::State(R::Ready)),
            (false, SessionState::Ready)
        );
        assert_eq!(
            renders(SessionEvent::State(R::Visible)),
            (true, SessionState::Visible)
        );
    }

    #[test]
    fn taken_off_suppresses_rendering_and_controller_buttons() {
        let mut script = simple_script();
        script.frames[0].state = SessionState::TakenOff;
        script.frames[0].controllers[1].connected = true;
        script.frames[0].controllers[1].primary = true;
        let mut hmd = MockHeadset::new(script);
        let frame = hmd.begin_frame().unwrap();
        assert!(!frame.should_render);
        assert!(frame.state.is_taken_off());
        assert!(!frame.controllers[1].primary);
        assert!(hmd.acquire_targets().unwrap().is_none());
        hmd.end_frame().unwrap();
        assert!(!hmd.submitted_frames()[0].rendered);
    }
}
