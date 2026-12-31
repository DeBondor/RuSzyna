// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/diagnosticchannel.h, application/diagnosticchannel.cpp
//! Main-thread diagnostic channel that pumps requests from [`DiagnosticServer`] into a [`Subject`].

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use rsz_input::Key;
use serde_json::json;

use crate::protocol::{
    CommandAction, Request, WaitCondition, WaitTarget, error_json, hold_of, ok_json, parse_request,
};
use crate::script::{ScriptedInput, told_of};
use crate::server::{DiagnosticServer, Responder, ServerConfig, ServerError};
use crate::subject::{ScreenshotOutcome, Subject, move_camera};

/// Default maximum number of concurrent pending `wait` conditions across all clients.
pub const DEFAULT_MAX_WAITERS: usize = 16;

/// Configuration for [`DiagnosticChannel`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelConfig {
    /// Underlying TCP server configuration.
    pub server: ServerConfig,
    /// Maximum concurrent pending `wait` requests.
    pub max_waiters: usize,
}

impl ChannelConfig {
    /// Creates a channel configuration on `127.0.0.1:<port>` with an optional auth token.
    pub fn new(port: u16, token: Option<String>) -> Self {
        Self {
            server: ServerConfig::new(port, token),
            max_waiters: DEFAULT_MAX_WAITERS,
        }
    }

    /// Creates a channel configuration on an OS-assigned loopback port with a generated token.
    pub fn ephemeral_with_token() -> Self {
        Self {
            server: ServerConfig::ephemeral_with_token(),
            max_waiters: DEFAULT_MAX_WAITERS,
        }
    }
}

struct PendingWait {
    connection: u64,
    responder: Responder,
    target: WaitTarget,
    deadline: Instant,
}

/// The diagnostic channel polled once per frame on the main thread.
pub struct DiagnosticChannel {
    server: DiagnosticServer,
    held: HashMap<u64, BTreeMap<String, String>>,
    waiters: Vec<PendingWait>,
    max_waiters: usize,
    /// The keys for the picking mode are on their way in this frame.
    picking_asked: bool,
    input: ScriptedInput,
}

impl DiagnosticChannel {
    /// Opens the diagnostic channel on `127.0.0.1`.
    pub fn open(config: ChannelConfig) -> Result<Self, ServerError> {
        let server = DiagnosticServer::bind(config.server)?;
        tracing::info!("diagnostics: listening on 127.0.0.1:{}", server.port());
        Ok(Self {
            server,
            held: HashMap::new(),
            waiters: Vec::new(),
            max_waiters: config.max_waiters,
            picking_asked: false,
            input: ScriptedInput::new(false),
        })
    }

    /// Returns the loopback port the server listens on.
    pub fn port(&self) -> u16 {
        self.server.port()
    }

    /// Returns `true` while the channel holds the mouse (5 s after a mouse command).
    pub fn holds_mouse(&self) -> bool {
        self.holds_mouse_at(Instant::now())
    }

    /// Returns `true` while the channel holds the mouse at timestamp `now`.
    pub fn holds_mouse_at(&self, now: Instant) -> bool {
        self.input.holds_mouse(now)
    }

    /// Returns the number of currently pending non-blocking `wait` conditions.
    pub fn pending_waiters(&self) -> usize {
        self.waiters.len()
    }

    /// Drains pending requests, drives `subject`, and evaluates pending `wait` conditions.
    ///
    /// Designed to be called once per frame on the main thread; never blocks on sockets or waits.
    pub fn pump(&mut self, subject: &mut dyn Subject) {
        self.pump_at(subject, Instant::now());
    }

    /// Same as [`DiagnosticChannel::pump`], using an explicit timestamp `now` for tests.
    pub fn pump_at(&mut self, subject: &mut dyn Subject, now: Instant) {
        // before the new requests, so that a wait for a number of frames which comes now has that many before it
        self.poll_waiters(subject, now);
        self.picking_asked = false;
        let requests = self.server.take();
        for request in requests {
            if request.closed {
                self.release_held(request.connection, subject, now);
                self.end_waits(request.connection);
                continue;
            }
            self.handle_line(&request.line, request.connection, request.responder, subject, now);
        }
        self.input.deliver(subject);
    }

    /// A tool which is gone waits for nothing. If only its sending side is closed, it is told so and gets its other replies.
    fn end_waits(&mut self, connection: u64) {
        self.waiters.retain(|waiter| {
            if waiter.connection == connection {
                waiter
                    .responder
                    .send(error_json("the connection was closed during the wait"));
            }
            waiter.connection != connection
        });
    }

    fn handle_line(
        &mut self,
        line: &str,
        connection: u64,
        responder: Responder,
        subject: &mut dyn Subject,
        now: Instant,
    ) {
        let parsed = match parse_request(line) {
            Ok(req) => req,
            Err(err) => {
                responder.send(error_json(&err));
                return;
            }
        };

        if let Request::Wait(condition) = parsed {
            self.begin_wait(condition, connection, responder, subject, now);
            return;
        }

        let reply = self.execute(parsed, subject, now);
        if reply == ok_json()
            && let Some(hold) = hold_of(line)
        {
            if hold.pressed {
                self.held
                    .entry(connection)
                    .or_default()
                    .insert(hold.what, hold.release);
            } else if let Some(map) = self.held.get_mut(&connection) {
                map.remove(&hold.what);
            }
        }
        responder.send(reply);
    }

    fn execute(&mut self, request: Request, subject: &mut dyn Subject, now: Instant) -> String {
        match request {
            Request::Auth(_) => ok_json(),
            Request::State => {
                let state = subject.state().sanitized();
                serde_json::to_string(&state).unwrap_or_else(|e| error_json(&e.to_string()))
            }
            Request::Vehicle => {
                let state = subject.state().sanitized();
                match state.vehicle {
                    Some(vehicle) => json!({ "ok": true, "vehicle": vehicle }).to_string(),
                    None => error_json("no vehicle"),
                }
            }
            Request::Simulation => {
                let state = subject.state().sanitized();
                match state.simulation {
                    Some(simulation) => json!({ "ok": true, "simulation": simulation }).to_string(),
                    None => error_json("no simulation"),
                }
            }
            Request::FrameTimes => {
                let state = subject.state().sanitized();
                match state.frame_times {
                    Some(frame_times) => json!({ "ok": true, "frame_times": frame_times }).to_string(),
                    None => error_json("no frame times"),
                }
            }
            Request::ReadValue(key) => match subject.read_value(&key) {
                Some(value) => json!({ "ok": true, "key": key, "value": value }).to_string(),
                None => error_json(&format!("unknown value {key}")),
            },
            Request::Log { lines, contains } => match subject.read_log(lines, contains.as_deref()) {
                Ok(entries) => json!({ "ok": true, "lines": entries }).to_string(),
                Err(err) => error_json(&err),
            },
            Request::Screenshot => match subject.take_screenshot(true) {
                Ok(ScreenshotOutcome::Queued) => ok_json(),
                Ok(ScreenshotOutcome::Saved(path)) => {
                    let utf8 = path.to_string_lossy().replace('\\', "/");
                    json!({ "ok": true, "path": utf8 }).to_string()
                }
                Ok(ScreenshotOutcome::Png(bytes)) => {
                    let encoded = encode_base64(&bytes);
                    json!({ "ok": true, "png_base64": encoded }).to_string()
                }
                Err(err) => error_json(&err),
            },
            Request::Command {
                command,
                param1,
                param2,
                action,
            } => {
                if action != CommandAction::Release
                    && let Err(err) = subject.command(command, param1, param2, true)
                {
                    return error_json(&err);
                }
                if action != CommandAction::Press
                    && let Err(err) = subject.command(command, param1, param2, false)
                {
                    return error_json(&err);
                }
                ok_json()
            }
            Request::Camera(position) => match move_camera(subject, position) {
                Ok(()) => ok_json(),
                Err(err) => error_json(&err),
            },
            Request::Quit => {
                subject.quit();
                ok_json()
            }
            Request::Wait(_) => error_json("internal wait dispatch error"),
            ref input_req @ (Request::Mouse { .. } | Request::Button { .. } | Request::Wheel(_)) => {
                self.ask_for_picking(subject, now);
                if let Some(told) = told_of(input_req) {
                    subject.write_log(&told);
                }
                self.input.dispatch(input_req, now);
                ok_json()
            }
            ref input_req => {
                if self.input.dispatch(input_req, now) {
                    if let Some(told) = told_of(input_req) {
                        subject.write_log(&told);
                    }
                    ok_json()
                } else {
                    error_json("unsupported command")
                }
            }
        }
    }

    /// The mouse of the channel points: in the cab it works in the picking mode, as outside it the mouse turns the view.
    fn ask_for_picking(&mut self, subject: &mut dyn Subject, now: Instant) {
        if self.picking_asked
            || !subject.is_driver_mode()
            || subject.state().picking
            || subject.begin_picking()
        {
            return;
        }
        // Shift+Alt switches it on as for the player. A second time in one frame would switch it off again, which the original does
        // to two mouse commands that come together.
        self.picking_asked = true;
        // a shift a tool holds stays held: only alt is tapped then
        let names = ["key shift", "key lshift", "key rshift"];
        let shift_held = self
            .held
            .values()
            .any(|holds| names.iter().any(|name| holds.contains_key(*name)));
        if !shift_held {
            self.input.dispatch(&Request::Press(Key::LeftShift), now);
        }
        self.input.dispatch(&Request::Tap(Key::LeftAlt), now);
        if !shift_held {
            self.input.dispatch(&Request::Release(Key::LeftShift), now);
        }
    }

    fn release_held(&mut self, connection: u64, subject: &mut dyn Subject, now: Instant) {
        let Some(releases) = self.held.remove(&connection) else {
            return;
        };
        for (what, release_line) in releases {
            match parse_request(&release_line) {
                Ok(req) => {
                    let reply = self.execute(req, subject, now);
                    if reply != ok_json() {
                        tracing::warn!("diagnostics: failed to release {what}: {reply}");
                    }
                }
                Err(err) => {
                    tracing::warn!("diagnostics: cannot parse release for {what}: {err}");
                }
            }
        }
    }

    fn begin_wait(
        &mut self,
        condition: WaitCondition,
        connection: u64,
        responder: Responder,
        subject: &mut dyn Subject,
        now: Instant,
    ) {
        // Immediate check so already-satisfied conditions don't wait an extra frame.
        match &condition.target {
            WaitTarget::Frames(0) => {
                responder.send(json!({ "ok": true, "matched": true }).to_string());
                return;
            }
            WaitTarget::Value { key, op, expected } => {
                if let Some(actual) = subject.read_value(key)
                    && op.matches(&actual, expected)
                {
                    responder.send(json!({ "ok": true, "matched": true, "value": actual }).to_string());
                    return;
                }
            }
            WaitTarget::Frames(_) => {}
        }

        if self.waiters.len() >= self.max_waiters {
            responder.send(error_json("too many pending waits"));
            return;
        }
        self.waiters.push(PendingWait {
            connection,
            responder,
            target: condition.target,
            deadline: now + condition.timeout,
        });
    }

    fn poll_waiters(&mut self, subject: &mut dyn Subject, now: Instant) {
        let mut remaining = Vec::with_capacity(self.waiters.len());
        for mut waiter in std::mem::take(&mut self.waiters) {
            let is_late = now >= waiter.deadline;
            match &mut waiter.target {
                WaitTarget::Frames(left) => {
                    if *left <= 1 {
                        waiter
                            .responder
                            .send(json!({ "ok": true, "matched": true }).to_string());
                        continue;
                    }
                    // frames come slowly while the game loads, and no wait is to last for good
                    if is_late {
                        waiter.responder.send(error_json("wait timed out"));
                        continue;
                    }
                    *left -= 1;
                    remaining.push(waiter);
                }
                WaitTarget::Value { key, op, expected } => {
                    if let Some(actual) = subject.read_value(key)
                        && op.matches(&actual, expected)
                    {
                        waiter
                            .responder
                            .send(json!({ "ok": true, "matched": true, "value": actual }).to_string());
                        continue;
                    }
                    if is_late {
                        waiter.responder.send(error_json("wait timed out"));
                        continue;
                    }
                    remaining.push(waiter);
                }
            }
        }
        self.waiters = remaining;
    }
}

/// Minimal RFC 4648 standard base64 encoder (no external crate required).
fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let (chunks, rem) = input.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
    }
    if rem.len() == 1 {
        let n = u32::from(rem[0]) << 16;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem.len() == 2 {
        let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}
