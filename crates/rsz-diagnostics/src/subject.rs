// SPDX-License-Identifier: MPL-2.0
//! The [`Subject`] trait that decouples the diagnostic channel from the game application.

use std::path::PathBuf;

use rsz_input::{Command, Key, Modifiers};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A mouse button handled by the diagnostic channel and scripted input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    /// Left mouse button.
    Left,
    /// Right mouse button.
    Right,
    /// Middle mouse button.
    Middle,
}

impl MouseButton {
    /// Parses a button name (`"left"`, `"right"`, `"middle"`).
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "middle" => Some(Self::Middle),
            _ => None,
        }
    }

    /// Canonical wire name of the button.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Middle => "middle",
        }
    }
}

/// Result of requesting a screenshot from a [`Subject`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenshotOutcome {
    /// Screenshot has been queued and will be written into the screenshots directory.
    Queued,
    /// Screenshot was written to (or scheduled at) this exact path.
    Saved(PathBuf),
    /// Screenshot PNG bytes produced directly in memory.
    Png(Vec<u8>),
}

/// Snapshot of the simulation state exposed over the diagnostic channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SimulationState {
    /// Loaded scenery identifier or file name.
    pub scenery: String,
    /// Elapsed simulation time in seconds.
    pub time_seconds: f64,
    /// In-world time of day in seconds since midnight.
    pub clock_seconds: f64,
    /// Whether the simulation is paused.
    pub paused: bool,
    /// Simulation speed multiplier (`1.0` for real time).
    pub time_scale: f64,
    /// Number of active vehicles in the world.
    pub vehicle_count: usize,
    /// Cloud cover factor (`0.0` clear to `1.0` overcast).
    pub weather_overcast: f32,
    /// Rain intensity (`0.0` dry to `1.0` heavy).
    pub rain: f32,
    /// Snowfall intensity (`0.0` none to `1.0` heavy).
    pub snow: f32,
}

/// Snapshot of the controlled vehicle state exposed over the diagnostic channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VehicleState {
    /// Vehicle name in the scenery.
    pub name: String,
    /// Current speed in km/h.
    pub speed_kmh: f64,
    /// World position `[x, y, z]` in metres.
    pub position: [f64; 3],
    /// Active cab index (`0` none, `1` front, `-1` rear).
    pub cab: i32,
    /// Master controller notch.
    pub master_controller: i32,
    /// Reverser position (`-1`, `0`, `1`).
    pub reverser: i32,
    /// Brake pipe pressure in bar.
    pub brake_pipe_bar: f64,
    /// Brake cylinder pressure in bar.
    pub brake_cylinder_bar: f64,
    /// Main reservoir pressure in bar.
    pub main_reservoir_bar: f64,
    /// Overhead line voltage in volts.
    pub line_voltage: f64,
    /// Whether the battery switch is on.
    pub battery_on: bool,
    /// Whether at least one pantograph is raised.
    pub pantographs_up: bool,
}

/// GPU or CPU timing of a single render pass.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PassTime {
    /// Name of the pass.
    pub name: String,
    /// Duration in milliseconds.
    pub ms: f64,
}

/// Frame timing breakdown exposed over the diagnostic channel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameTimes {
    /// Smoothed frames per second.
    pub fps: f64,
    /// Smoothed frame interval in milliseconds.
    pub frame_ms: f64,
    /// Worst recent frame interval in milliseconds.
    pub worst_frame_ms: f64,
    /// Smoothed CPU frame work time in milliseconds.
    pub cpu_ms: f64,
    /// Simulation step duration in milliseconds.
    pub world_ms: f64,
    /// Scene staging duration in milliseconds.
    pub stage_ms: f64,
    /// Draw submission duration in milliseconds.
    pub draw_ms: f64,
    /// Total GPU frame time in milliseconds, when measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_ms: Option<f64>,
    /// Individual pass timings in milliseconds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<PassTime>,
}

/// Snapshot returned by the `state` diagnostic command.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SubjectState {
    /// Window size in logical pixels (`[width, height]`).
    pub window: [u32; 2],
    /// Framebuffer size in physical pixels (`[width, height]`).
    pub framebuffer: [u32; 2],
    /// Cursor position in window coordinates (`[x, y]`).
    pub cursor: [i32; 2],
    /// Whether the cab is currently in control-picking mode.
    pub picking: bool,
    /// Camera world position (`[x, y, z]`).
    pub camera: [f64; 3],
    /// Game working directory (UTF-8 path).
    pub folder: String,
    /// Screenshots output directory (UTF-8 path, empty if unset).
    pub screenshots: String,
    /// Current application mode (e.g. `"driver"`, `"loading"`, `"menu"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Simulation state snapshot, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulation: Option<SimulationState>,
    /// Controlled vehicle state snapshot, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vehicle: Option<VehicleState>,
    /// Latest frame timing measurements, if available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_times: Option<FrameTimes>,
}

impl SubjectState {
    /// Returns a copy with all floating-point fields sanitized so JSON serialization never fails on NaN/Inf.
    pub fn sanitized(&self) -> Self {
        let mut out = self.clone();
        out.camera = out.camera.map(finite);
        if let Some(sim) = &mut out.simulation {
            sim.time_seconds = finite(sim.time_seconds);
            sim.clock_seconds = finite(sim.clock_seconds);
            sim.time_scale = finite(sim.time_scale);
            sim.weather_overcast = finite_f32(sim.weather_overcast);
            sim.rain = finite_f32(sim.rain);
            sim.snow = finite_f32(sim.snow);
        }
        if let Some(vehicle) = &mut out.vehicle {
            vehicle.speed_kmh = finite(vehicle.speed_kmh);
            vehicle.position = vehicle.position.map(finite);
            vehicle.brake_pipe_bar = finite(vehicle.brake_pipe_bar);
            vehicle.brake_cylinder_bar = finite(vehicle.brake_cylinder_bar);
            vehicle.main_reservoir_bar = finite(vehicle.main_reservoir_bar);
            vehicle.line_voltage = finite(vehicle.line_voltage);
        }
        if let Some(times) = &mut out.frame_times {
            times.fps = finite(times.fps);
            times.frame_ms = finite(times.frame_ms);
            times.worst_frame_ms = finite(times.worst_frame_ms);
            times.cpu_ms = finite(times.cpu_ms);
            times.world_ms = finite(times.world_ms);
            times.stage_ms = finite(times.stage_ms);
            times.draw_ms = finite(times.draw_ms);
            times.gpu_ms = times.gpu_ms.map(finite);
            for pass in &mut times.passes {
                pass.ms = finite(pass.ms);
            }
        }
        out
    }
}

/// Replaces non-finite values with `0.0` so JSON output is always valid.
pub(crate) fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

fn finite_f32(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Moves the free camera, in the driver mode only: elsewhere the move would wait for the next drive.
pub(crate) fn move_camera(subject: &mut dyn Subject, position: [f64; 3]) -> Result<(), String> {
    if !subject.is_driver_mode() {
        return Err("camera works in the driver mode only".to_owned());
    }
    subject.teleport_camera(position)
}

/// Resolves standard dot-separated keys against a [`SubjectState`].
pub fn default_read_value(state: &SubjectState, key: &str) -> Option<Value> {
    let state = state.sanitized();
    match key {
        "picking" => Some(json!(state.picking)),
        "mode" => state.mode.map(|mode| json!(mode)),
        "folder" => Some(json!(state.folder)),
        "screenshots" => Some(json!(state.screenshots)),
        "window.width" => Some(json!(state.window[0])),
        "window.height" => Some(json!(state.window[1])),
        "framebuffer.width" => Some(json!(state.framebuffer[0])),
        "framebuffer.height" => Some(json!(state.framebuffer[1])),
        "cursor.x" => Some(json!(state.cursor[0])),
        "cursor.y" => Some(json!(state.cursor[1])),
        "camera.x" => Some(json!(state.camera[0])),
        "camera.y" => Some(json!(state.camera[1])),
        "camera.z" => Some(json!(state.camera[2])),
        _ => {
            if let Some(rest) = key.strip_prefix("simulation.") {
                let sim = state.simulation?;
                return match rest {
                    "scenery" => Some(json!(sim.scenery)),
                    "time_seconds" | "time" => Some(json!(sim.time_seconds)),
                    "clock_seconds" | "clock" => Some(json!(sim.clock_seconds)),
                    "paused" => Some(json!(sim.paused)),
                    "time_scale" => Some(json!(sim.time_scale)),
                    "vehicle_count" => Some(json!(sim.vehicle_count)),
                    "weather_overcast" | "overcast" => Some(json!(sim.weather_overcast)),
                    "rain" => Some(json!(sim.rain)),
                    "snow" => Some(json!(sim.snow)),
                    _ => None,
                };
            }
            if let Some(rest) = key.strip_prefix("vehicle.") {
                let vehicle = state.vehicle?;
                return match rest {
                    "name" => Some(json!(vehicle.name)),
                    "speed_kmh" | "speed" => Some(json!(vehicle.speed_kmh)),
                    "position.x" => Some(json!(vehicle.position[0])),
                    "position.y" => Some(json!(vehicle.position[1])),
                    "position.z" => Some(json!(vehicle.position[2])),
                    "cab" => Some(json!(vehicle.cab)),
                    "master_controller" => Some(json!(vehicle.master_controller)),
                    "reverser" => Some(json!(vehicle.reverser)),
                    "brake_pipe_bar" => Some(json!(vehicle.brake_pipe_bar)),
                    "brake_cylinder_bar" => Some(json!(vehicle.brake_cylinder_bar)),
                    "main_reservoir_bar" => Some(json!(vehicle.main_reservoir_bar)),
                    "line_voltage" => Some(json!(vehicle.line_voltage)),
                    "battery_on" => Some(json!(vehicle.battery_on)),
                    "pantographs_up" => Some(json!(vehicle.pantographs_up)),
                    _ => None,
                };
            }
            if let Some(rest) = key.strip_prefix("frame_times.") {
                let times = state.frame_times?;
                return match rest {
                    "fps" => Some(json!(times.fps)),
                    "frame_ms" => Some(json!(times.frame_ms)),
                    "worst_frame_ms" => Some(json!(times.worst_frame_ms)),
                    "cpu_ms" => Some(json!(times.cpu_ms)),
                    "world_ms" => Some(json!(times.world_ms)),
                    "stage_ms" => Some(json!(times.stage_ms)),
                    "draw_ms" => Some(json!(times.draw_ms)),
                    "gpu_ms" => times.gpu_ms.map(|ms| json!(ms)),
                    _ => None,
                };
            }
            None
        }
    }
}

/// The game or test stand-in driven by the diagnostic channel and scripted input.
pub trait Subject {
    /// Returns the current snapshot of window, camera, simulation, vehicle, and frame times.
    fn state(&self) -> SubjectState;

    /// Requests a screenshot (`with_ui` includes the user interface when supported).
    fn take_screenshot(&mut self, with_ui: bool) -> Result<ScreenshotOutcome, String>;

    /// Presses or releases a keyboard key with the active modifier state.
    fn key(&mut self, key: Key, pressed: bool, modifiers: Modifiers);

    /// Types Unicode text into the focused field.
    fn type_text(&mut self, text: &str);

    /// Notifies that the pointer entered (`true`) or left (`false`) the window.
    fn mouse_enter(&mut self, entered: bool);

    /// Moves the pointer to `(x, y)` in window coordinates.
    fn mouse_move(&mut self, x: f64, y: f64);

    /// Presses or releases a mouse button with the active modifier state.
    fn mouse_button(&mut self, button: MouseButton, pressed: bool, modifiers: Modifiers);

    /// Turns the mouse wheel (`offset > 0` scrolls up).
    fn mouse_wheel(&mut self, offset: f64, modifiers: Modifiers);

    /// Shows the cursor to click with in the cab, in place of the mouse turning the view. Called in the driver mode before a mouse
    /// command, while [`SubjectState::picking`] is false. A game which returns false gets Shift+Alt, the keys of the original.
    fn begin_picking(&mut self) -> bool {
        false
    }

    /// Toggles software cursor rendering (optional).
    fn set_soft_cursor(&mut self, _enabled: bool) {}

    /// Sends a simulation command with numeric parameters and press/release state.
    fn command(&mut self, command: Command, param1: f64, param2: f64, pressed: bool) -> Result<(), String>;

    /// Moves the free camera to `[x, y, z]` in world coordinates, keeping where it looks. Asked for in the driver mode only.
    fn teleport_camera(&mut self, position: [f64; 3]) -> Result<(), String>;

    /// Returns whether the subject is currently in driver mode.
    fn is_driver_mode(&self) -> bool {
        self.state().mode.as_deref() == Some("driver")
    }

    /// Reads up to `max_lines` recent log lines, optionally filtered by a case-insensitive substring.
    fn read_log(&self, max_lines: usize, contains: Option<&str>) -> Result<Vec<String>, String>;

    /// Reads a named diagnostic value.
    fn read_value(&self, key: &str) -> Option<Value> {
        default_read_value(&self.state(), key)
    }

    /// Writes a diagnostic or self-test log line (defaults to `tracing::info!`).
    fn write_log(&mut self, message: &str) {
        tracing::info!("{message}");
    }

    /// Requests that the game quit cleanly.
    fn quit(&mut self);
}
