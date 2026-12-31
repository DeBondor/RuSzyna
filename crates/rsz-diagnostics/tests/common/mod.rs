// SPDX-License-Identifier: MPL-2.0
//! A made-up game and a tool connected to it, for the tests of the channel.
// each test program uses its own part of it
#![allow(dead_code)]

use std::io::Write;
use std::net::TcpStream;
use std::thread;
use std::time::{Duration, Instant};

use rsz_diagnostics::{
    DiagnosticChannel, FrameTimes, MouseButton, PassTime, ScreenshotOutcome, SimulationState, Subject,
    SubjectState, VehicleState,
};
use rsz_input::{Command, Key, Modifiers};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
/// What the game was told, in order.
pub enum ActionLog {
    Screenshot(bool),
    Key(Key, bool, Modifiers),
    TypeText(String),
    MouseEnter(bool),
    MouseMove(f64, f64),
    MouseButton(MouseButton, bool, Modifiers),
    MouseWheel(f64, Modifiers),
    SoftCursor(bool),
    Command(Command, f64, f64, bool),
    Camera([f64; 3]),
    WriteLog(String),
    Quit,
}

/// A game made up for the tests.
pub struct FakeSubject {
    pub state: SubjectState,
    pub logs: Vec<String>,
    pub actions: Vec<ActionLog>,
    pub screenshot_mode: ScreenshotOutcome,
    pub screenshot_error: Option<String>,
    pub quit_called: bool,
    /// It has a call of its own for the picking mode.
    pub picks_by_itself: bool,
}

impl FakeSubject {
    pub fn new() -> Self {
        Self {
            state: SubjectState {
                window: [1280, 720],
                framebuffer: [2560, 1440],
                cursor: [100, 200],
                picking: false,
                camera: [10.0, 2.5, -30.0],
                folder: "/tmp/ruszyna".to_owned(),
                screenshots: "/tmp/ruszyna/pictures".to_owned(),
                mode: Some("driver".to_owned()),
                simulation: Some(SimulationState {
                    scenery: "testowo".to_owned(),
                    time_seconds: 12.5,
                    clock_seconds: 36_000.0,
                    paused: false,
                    time_scale: 1.0,
                    vehicle_count: 3,
                    weather_overcast: 0.25,
                    rain: 0.0,
                    snow: 0.0,
                }),
                vehicle: Some(VehicleState {
                    name: "EP07-1001".to_owned(),
                    speed_kmh: 0.0,
                    position: [0.0, 0.0, 0.0],
                    cab: 1,
                    master_controller: 0,
                    reverser: 1,
                    brake_pipe_bar: 5.0,
                    brake_cylinder_bar: 0.0,
                    main_reservoir_bar: 8.0,
                    line_voltage: 3000.0,
                    battery_on: true,
                    pantographs_up: true,
                }),
                frame_times: Some(FrameTimes {
                    fps: 60.0,
                    frame_ms: 16.6,
                    worst_frame_ms: 19.2,
                    cpu_ms: 4.1,
                    world_ms: 1.2,
                    stage_ms: 1.8,
                    draw_ms: 1.1,
                    gpu_ms: Some(7.4),
                    passes: vec![PassTime {
                        name: "shadows".to_owned(),
                        ms: 2.3,
                    }],
                }),
            },
            logs: vec![
                "INFO RuSzyna started".to_owned(),
                "WARN brake pressure low".to_owned(),
                "INFO scenery testowo loaded".to_owned(),
            ],
            actions: Vec::new(),
            screenshot_mode: ScreenshotOutcome::Queued,
            screenshot_error: None,
            quit_called: false,
            picks_by_itself: false,
        }
    }
}

impl Subject for FakeSubject {
    fn state(&self) -> SubjectState {
        self.state.clone()
    }

    fn take_screenshot(&mut self, with_ui: bool) -> Result<ScreenshotOutcome, String> {
        self.actions.push(ActionLog::Screenshot(with_ui));
        if let Some(err) = &self.screenshot_error {
            return Err(err.clone());
        }
        Ok(self.screenshot_mode.clone())
    }

    fn key(&mut self, key: Key, pressed: bool, modifiers: Modifiers) {
        self.actions.push(ActionLog::Key(key, pressed, modifiers));
        if key == Key::LeftAlt && pressed && modifiers.shift {
            self.state.picking = !self.state.picking;
        }
    }

    fn type_text(&mut self, text: &str) {
        self.actions.push(ActionLog::TypeText(text.to_owned()));
    }

    fn mouse_enter(&mut self, entered: bool) {
        self.actions.push(ActionLog::MouseEnter(entered));
    }

    fn mouse_move(&mut self, x: f64, y: f64) {
        self.state.cursor = [x as i32, y as i32];
        self.actions.push(ActionLog::MouseMove(x, y));
    }

    fn mouse_button(&mut self, button: MouseButton, pressed: bool, modifiers: Modifiers) {
        self.actions
            .push(ActionLog::MouseButton(button, pressed, modifiers));
    }

    fn mouse_wheel(&mut self, offset: f64, modifiers: Modifiers) {
        self.actions.push(ActionLog::MouseWheel(offset, modifiers));
    }

    fn begin_picking(&mut self) -> bool {
        self.state.picking |= self.picks_by_itself;
        self.picks_by_itself
    }

    fn set_soft_cursor(&mut self, enabled: bool) {
        self.actions.push(ActionLog::SoftCursor(enabled));
    }

    fn command(&mut self, command: Command, param1: f64, param2: f64, pressed: bool) -> Result<(), String> {
        self.actions
            .push(ActionLog::Command(command, param1, param2, pressed));
        Ok(())
    }

    fn teleport_camera(&mut self, position: [f64; 3]) -> Result<(), String> {
        self.state.camera = position;
        self.actions.push(ActionLog::Camera(position));
        Ok(())
    }

    fn read_log(&self, max_lines: usize, contains: Option<&str>) -> Result<Vec<String>, String> {
        let filtered: Vec<String> = self
            .logs
            .iter()
            .filter(|line| match contains {
                Some(needle) => line.to_lowercase().contains(&needle.to_lowercase()),
                None => true,
            })
            .cloned()
            .collect();
        let start = filtered.len().saturating_sub(max_lines);
        Ok(filtered[start..].to_vec())
    }

    fn write_log(&mut self, message: &str) {
        self.logs.push(message.to_owned());
        self.actions.push(ActionLog::WriteLog(message.to_owned()));
    }

    fn quit(&mut self) {
        self.quit_called = true;
        self.actions.push(ActionLog::Quit);
    }
}

pub fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    stream
}

pub fn send_and_pump(
    channel: &mut DiagnosticChannel,
    subject: &mut FakeSubject,
    stream: &mut TcpStream,
    line: &str,
) -> Value {
    stream.write_all(format!("{line}\n").as_bytes()).expect("write");
    let reply = read_line_with_pump(channel, subject, stream);
    serde_json::from_str(&reply).expect("valid json reply")
}

pub fn read_line_with_pump(
    channel: &mut DiagnosticChannel,
    subject: &mut FakeSubject,
    stream: &TcpStream,
) -> String {
    stream.set_nonblocking(true).expect("nonblocking");
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        channel.pump(subject);
        loop {
            match std::io::Read::read(&mut &*stream, &mut byte) {
                Ok(0) => {
                    stream.set_nonblocking(false).expect("blocking");
                    return String::from_utf8(buf).expect("utf8");
                }
                Ok(_) => {
                    buf.push(byte[0]);
                    if byte[0] == b'\n' {
                        stream.set_nonblocking(false).expect("blocking");
                        return String::from_utf8(buf).expect("utf8");
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(err) => panic!("read error: {err}"),
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for reply");
}
