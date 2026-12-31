// SPDX-License-Identifier: MPL-2.0
//! End-to-end integration test running tools/diagnostics/ruszyna_mcp.py against DiagnosticChannel.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rsz_diagnostics::{
    ChannelConfig, DiagnosticChannel, FrameTimes, MouseButton, ScreenshotOutcome, SimulationState, Subject,
    SubjectState, VehicleState, generate_token,
};
use rsz_input::{Command, Key, Modifiers};
use serde_json::{Value, json};

/// A valid 4x4 red 8-bit RGB PNG generated once for in-memory screenshot tests.
fn tiny_png_2x2() -> Vec<u8> {
    // Valid 2x2 solid red RGB PNG (color type 2, bit depth 8, filter 0).
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    fn write_chunk(dst: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        dst.extend_from_slice(&(data.len() as u32).to_be_bytes());
        dst.extend_from_slice(kind);
        dst.extend_from_slice(data);
        let crc = crc32(kind, data);
        dst.extend_from_slice(&crc.to_be_bytes());
    }
    fn crc32(kind: &[u8; 4], data: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in kind.iter().chain(data.iter()) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    write_chunk(&mut out, b"IHDR", &ihdr);
    // Uncompressed zlib block for 2 rows * (1 filter byte + 2 * 3 RGB bytes) = 14 bytes.
    let raw: [u8; 14] = [
        0, 200, 10, 10, 200, 10, 10, // row 0
        0, 200, 10, 10, 200, 10, 10, // row 1
    ];
    let mut zlib_stream = vec![0x78, 0x01, 0x01, 14, 0, !14u8, 0xFF];
    zlib_stream.extend_from_slice(&raw);
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in &raw {
        s1 = (s1 + u32::from(b)) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    let adler = (s2 << 16) | s1;
    zlib_stream.extend_from_slice(&adler.to_be_bytes());
    write_chunk(&mut out, b"IDAT", &zlib_stream);
    write_chunk(&mut out, b"IEND", &[]);
    out
}

struct TestSubject {
    state: SubjectState,
    commands: Vec<(Command, bool)>,
    clicks: Vec<(MouseButton, bool)>,
    typed: Vec<String>,
    quit: bool,
}

impl TestSubject {
    fn new() -> Self {
        Self {
            state: SubjectState {
                window: [4, 4],
                framebuffer: [2, 2],
                cursor: [0, 0],
                picking: true,
                camera: [1.0, 2.0, 3.0],
                folder: ".".to_owned(),
                screenshots: String::new(),
                mode: Some("driver".to_owned()),
                simulation: Some(SimulationState {
                    scenery: "testowo".to_owned(),
                    time_seconds: 1.0,
                    clock_seconds: 28_800.0,
                    paused: false,
                    time_scale: 1.0,
                    vehicle_count: 1,
                    weather_overcast: 0.1,
                    rain: 0.0,
                    snow: 0.0,
                }),
                vehicle: Some(VehicleState {
                    name: "EU07-001".to_owned(),
                    speed_kmh: 0.0,
                    position: [0.0, 0.0, 0.0],
                    cab: 1,
                    ..VehicleState::default()
                }),
                frame_times: Some(FrameTimes {
                    fps: 60.0,
                    frame_ms: 16.6,
                    ..FrameTimes::default()
                }),
            },
            commands: Vec::new(),
            clicks: Vec::new(),
            typed: Vec::new(),
            quit: false,
        }
    }
}

struct SharedSubject(Arc<Mutex<TestSubject>>);

impl Subject for SharedSubject {
    fn state(&self) -> SubjectState {
        self.0.lock().unwrap().state.clone()
    }

    fn take_screenshot(&mut self, _with_ui: bool) -> Result<ScreenshotOutcome, String> {
        Ok(ScreenshotOutcome::Png(tiny_png_2x2()))
    }

    fn key(&mut self, _key: Key, _pressed: bool, _modifiers: Modifiers) {}

    fn type_text(&mut self, text: &str) {
        self.0.lock().unwrap().typed.push(text.to_owned());
    }

    fn mouse_enter(&mut self, _entered: bool) {}

    fn mouse_move(&mut self, x: f64, y: f64) {
        self.0.lock().unwrap().state.cursor = [x as i32, y as i32];
    }

    fn mouse_button(&mut self, button: MouseButton, pressed: bool, _modifiers: Modifiers) {
        self.0.lock().unwrap().clicks.push((button, pressed));
    }

    fn mouse_wheel(&mut self, _offset: f64, _modifiers: Modifiers) {}

    fn command(&mut self, command: Command, _p1: f64, _p2: f64, pressed: bool) -> Result<(), String> {
        self.0.lock().unwrap().commands.push((command, pressed));
        Ok(())
    }

    fn teleport_camera(&mut self, position: [f64; 3]) -> Result<(), String> {
        self.0.lock().unwrap().state.camera = position;
        Ok(())
    }

    fn read_log(&self, max_lines: usize, contains: Option<&str>) -> Result<Vec<String>, String> {
        let lines = vec![
            "INFO RuSzyna test log".to_owned(),
            "INFO brake released".to_owned(),
        ];
        let filtered: Vec<String> = lines
            .into_iter()
            .filter(|l| contains.is_none_or(|c| l.to_lowercase().contains(&c.to_lowercase())))
            .collect();
        let start = filtered.len().saturating_sub(max_lines);
        Ok(filtered[start..].to_vec())
    }

    fn quit(&mut self) {
        self.0.lock().unwrap().quit = true;
    }
}

fn mcp_script_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tools/diagnostics/ruszyna_mcp.py")
}

fn python_exe() -> &'static str {
    if ProcessCommand::new("python")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        "python"
    } else {
        "python3"
    }
}

#[test]
fn ruszyna_mcp_talks_to_live_rust_server_with_token() {
    let token = generate_token();
    let mut channel =
        DiagnosticChannel::open(ChannelConfig::new(0, Some(token.clone()))).expect("open channel");
    let port = channel.port();
    let shared = Arc::new(Mutex::new(TestSubject::new()));
    let stop = Arc::new(AtomicBool::new(false));

    let pump_subject = Arc::clone(&shared);
    let pump_stop = Arc::clone(&stop);
    let pump_thread = thread::spawn(move || {
        let mut subject = SharedSubject(pump_subject);
        let mut tick: u32 = 0;
        while !pump_stop.load(Ordering::Acquire) {
            tick = tick.wrapping_add(1);
            if tick == 10 {
                subject
                    .0
                    .lock()
                    .unwrap()
                    .state
                    .vehicle
                    .as_mut()
                    .unwrap()
                    .speed_kmh = 45.0;
            }
            channel.pump(&mut subject);
            thread::sleep(Duration::from_millis(5));
        }
    });

    let mut child = ProcessCommand::new(python_exe())
        .arg(mcp_script_path())
        .env("RUSZYNA_DIAGNOSTICS_PORT", port.to_string())
        .env("RUSZYNA_DIAGNOSTICS_TOKEN", &token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn ruszyna_mcp.py");

    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));

    let mut rpc = |req: Value| -> Value {
        writeln!(stdin, "{req}").expect("write rpc");
        stdin.flush().expect("flush rpc");
        let mut line = String::new();
        stdout.read_line(&mut line).expect("read rpc");
        serde_json::from_str(&line).expect("json rpc reply")
    };

    let init = rpc(json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2024-11-05" }
    }));
    assert_eq!(init["result"]["serverInfo"]["name"], "ruszyna");

    let state = rpc(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "state", "arguments": {} }
    }));
    assert_eq!(state["result"]["isError"], false);
    let state_json: Value =
        serde_json::from_str(state["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state_json["vehicle"]["name"], "EU07-001");

    let shot = rpc(json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "screenshot", "arguments": {} }
    }));
    assert_eq!(shot["result"]["isError"], false);
    assert_eq!(shot["result"]["content"][0]["type"], "image");
    assert_eq!(shot["result"]["content"][0]["mimeType"], "image/png");
    assert!(!shot["result"]["content"][0]["data"].as_str().unwrap().is_empty());

    let click = rpc(json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": { "name": "click", "arguments": { "x": 12, "y": 34, "button": "left" } }
    }));
    assert_eq!(click["result"]["isError"], false);

    let typed = rpc(json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": { "name": "type_text", "arguments": { "text": "zażółć" } }
    }));
    assert_eq!(typed["result"]["isError"], false);

    let cmd = rpc(json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": { "name": "command", "arguments": { "name": "batteryenable", "action": "press" } }
    }));
    assert_eq!(cmd["result"]["isError"], false);

    let waited = rpc(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "tools/call",
        "params": {
            "name": "wait",
            "arguments": { "key": "vehicle.speed_kmh", "op": ">=", "expected": 40, "timeout": 3.0 }
        }
    }));
    assert_eq!(waited["result"]["isError"], false);
    let wait_json: Value =
        serde_json::from_str(waited["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(wait_json["matched"], true);
    assert_eq!(wait_json["value"], 45.0);

    let log = rpc(json!({
        "jsonrpc": "2.0",
        "id": 8,
        "method": "tools/call",
        "params": { "name": "log", "arguments": { "lines": 10, "contains": "brake" } }
    }));
    assert!(
        log["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("brake released")
    );

    let quit = rpc(json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": { "name": "quit", "arguments": {} }
    }));
    assert_eq!(quit["result"]["isError"], false);

    drop(stdin);
    let status = child.wait().expect("wait mcp");
    assert!(status.success());

    // Wrong token is rejected cleanly as an MCP tool error.
    let mut bad_child = ProcessCommand::new(python_exe())
        .arg(mcp_script_path())
        .env("RUSZYNA_DIAGNOSTICS_PORT", port.to_string())
        .env("RUSZYNA_DIAGNOSTICS_TOKEN", "wrong-token")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn bad mcp");
    {
        let mut bad_in = bad_child.stdin.take().unwrap();
        writeln!(
            bad_in,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"state","arguments":{}}})
        )
        .unwrap();
    }
    let mut bad_out = String::new();
    BufReader::new(bad_child.stdout.take().unwrap())
        .read_line(&mut bad_out)
        .unwrap();
    let bad_reply: Value = serde_json::from_str(&bad_out).unwrap();
    assert_eq!(bad_reply["result"]["isError"], true);
    assert!(
        bad_reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("authentication failed")
    );
    let _ = bad_child.wait();

    stop.store(true, Ordering::Release);
    pump_thread.join().expect("join pump");

    let subject = shared.lock().unwrap();
    assert_eq!(subject.state.cursor, [12, 34]);
    assert_eq!(
        subject.clicks,
        vec![(MouseButton::Left, true), (MouseButton::Left, false)]
    );
    assert_eq!(subject.typed, vec!["zażółć".to_owned()]);
    assert!(subject.commands.contains(&(Command::BatteryEnable, true)));
    // Disconnecting ruszyna_mcp.py automatically released the held batteryenable command!
    assert!(subject.commands.contains(&(Command::BatteryEnable, false)));
    assert!(subject.quit);
}
