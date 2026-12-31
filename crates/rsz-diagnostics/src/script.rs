// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/scriptedinput.h, application/scriptedinput.cpp
//! Scripted input dispatcher and frame-stepped self-test script runner.

use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;
use std::time::{Duration, Instant};

use rsz_input::{Key, Modifiers};
use thiserror::Error;

use crate::keys::update_modifiers;
use crate::protocol::{CommandAction, Request, WaitCondition, WaitTarget, parse_request};
use crate::subject::{MouseButton, Subject, move_camera};

/// Duration the diagnostic channel holds the mouse after each mouse command (5 s in MaSzyna).
pub const HOLD_MOUSE_DURATION: Duration = Duration::from_secs(5);
/// Maximum script file size accepted by [`InputScript::from_file`] and [`InputScript::parse`].
pub const MAX_SCRIPT_BYTES: usize = 1024 * 1024;
/// Maximum number of active lines accepted in one script.
pub const MAX_SCRIPT_LINES: usize = 10_000;
/// Frames waited after `screenshot` in a self-test script (exact MaSzyna value).
pub const SCRIPT_SCREENSHOT_WAIT_FRAMES: u32 = 3;
/// Frames waited before quitting after `quit` in a self-test script (exact MaSzyna value).
pub const SCRIPT_QUIT_WAIT_FRAMES: u32 = 30;

/// Errors returned when loading or parsing an [`InputScript`].
#[derive(Debug, Error)]
pub enum ScriptError {
    /// Failed to read the script file from disk.
    #[error("failed to read input script: {0}")]
    Io(#[from] io::Error),
    /// Script exceeds [`MAX_SCRIPT_BYTES`].
    #[error("input script is too large ({bytes} bytes or more, max {MAX_SCRIPT_BYTES})")]
    TooLarge {
        /// How many bytes were read of it.
        bytes: usize,
    },
    /// Script has more active lines than [`MAX_SCRIPT_LINES`].
    #[error("input script has too many lines (max {MAX_SCRIPT_LINES})")]
    TooManyLines,
}

#[derive(Clone, Debug)]
enum QueuedEvent {
    MouseEnter(bool),
    MouseMove(f64, f64),
    MouseButton(MouseButton, bool, Modifiers),
    MouseWheel(f64, Modifiers),
    Key(Key, bool, Modifiers),
    TypeText(String),
    SoftCursor(bool),
}

/// Queues and delivers synthetic keyboard and mouse input onto a [`Subject`].
#[derive(Debug)]
pub struct ScriptedInput {
    takes_over: bool,
    driving: bool,
    mouse: Option<[f64; 2]>,
    modifiers: Modifiers,
    mouse_until: Option<Instant>,
    events: Vec<QueuedEvent>,
}

impl ScriptedInput {
    /// Creates a new dispatcher.
    ///
    /// When `takes_over` is `true` (self-test scripts), player input is suppressed once the script
    /// starts sending events. When `false` (diagnostic channel), player input stays active except
    /// for the 5-second mouse hold after mouse commands.
    pub fn new(takes_over: bool) -> Self {
        Self {
            takes_over,
            driving: false,
            mouse: None,
            modifiers: Modifiers::NONE,
            mouse_until: None,
            events: Vec::new(),
        }
    }

    /// Returns the last scripted cursor position, if inside the window.
    pub fn mouse(&self) -> Option<[f64; 2]> {
        self.mouse
    }

    /// Returns the currently held synthetic modifiers.
    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// Returns `true` when a self-test script has taken over player input.
    pub fn is_driving(&self) -> bool {
        self.driving
    }

    /// Returns `true` when the player's own mouse movement should be ignored.
    pub fn holds_mouse(&self, now: Instant) -> bool {
        self.driving || self.mouse_until.is_some_and(|until| now < until)
    }

    /// Moves the scripted pointer to `(x, y)` and refreshes the mouse hold window.
    pub fn mouse_to(&mut self, x: f64, y: f64, now: Instant) {
        let entered = self.mouse.is_some() && self.holds_mouse(now);
        self.hold_mouse(now);
        self.mouse = Some([x, y]);
        if !entered {
            self.queue(QueuedEvent::MouseEnter(true));
        }
        self.queue(QueuedEvent::MouseMove(x, y));
    }

    /// Queues an input [`Request`] (`mouse`, `leave`, `button`, `wheel`, `press`, `release`, `tap`,
    /// `type`, `softcursor`). Returns `false` for non-input requests.
    pub fn dispatch(&mut self, request: &Request, now: Instant) -> bool {
        match request {
            Request::Mouse { x, y } => {
                self.mouse_to(*x, *y, now);
                true
            }
            Request::Leave => {
                self.mouse = None;
                self.queue(QueuedEvent::MouseEnter(false));
                true
            }
            Request::Button { button, pressed } => {
                self.hold_mouse(now);
                self.queue(QueuedEvent::MouseButton(*button, *pressed, self.modifiers));
                true
            }
            Request::Wheel(offset) => {
                self.hold_mouse(now);
                self.queue(QueuedEvent::MouseWheel(*offset, self.modifiers));
                true
            }
            Request::Press(key) => {
                update_modifiers(&mut self.modifiers, *key, true);
                self.queue(QueuedEvent::Key(*key, true, self.modifiers));
                true
            }
            Request::Release(key) => {
                update_modifiers(&mut self.modifiers, *key, false);
                self.queue(QueuedEvent::Key(*key, false, self.modifiers));
                true
            }
            Request::Tap(key) => {
                update_modifiers(&mut self.modifiers, *key, true);
                self.queue(QueuedEvent::Key(*key, true, self.modifiers));
                update_modifiers(&mut self.modifiers, *key, false);
                self.queue(QueuedEvent::Key(*key, false, self.modifiers));
                true
            }
            Request::Type(text) => {
                if !text.is_empty() {
                    self.queue(QueuedEvent::TypeText(text.clone()));
                }
                true
            }
            Request::SoftCursor(enabled) => {
                self.queue(QueuedEvent::SoftCursor(*enabled));
                true
            }
            _ => false,
        }
    }

    /// Delivers all queued input events to `subject` in FIFO order.
    pub fn deliver(&mut self, subject: &mut dyn Subject) {
        let events = std::mem::take(&mut self.events);
        for event in events {
            match event {
                QueuedEvent::MouseEnter(entered) => subject.mouse_enter(entered),
                QueuedEvent::MouseMove(x, y) => subject.mouse_move(x, y),
                QueuedEvent::MouseButton(button, pressed, mods) => {
                    subject.mouse_button(button, pressed, mods);
                }
                QueuedEvent::MouseWheel(offset, mods) => subject.mouse_wheel(offset, mods),
                QueuedEvent::Key(key, pressed, mods) => subject.key(key, pressed, mods),
                QueuedEvent::TypeText(text) => subject.type_text(&text),
                QueuedEvent::SoftCursor(enabled) => subject.set_soft_cursor(enabled),
            }
        }
    }

    fn queue(&mut self, event: QueuedEvent) {
        if self.takes_over {
            self.driving = true;
        }
        self.events.push(event);
    }

    fn hold_mouse(&mut self, now: Instant) {
        if !self.takes_over {
            self.mouse_until = Some(now + HOLD_MOUSE_DURATION);
        }
    }
}

/// What the log says of an input, by the original: of the mouse, whose way can be followed so.
pub(crate) fn told_of(request: &Request) -> Option<String> {
    match request {
        Request::Mouse { x, y } => Some(format!("SELFTEST mouse {x:.0} {y:.0}")),
        Request::Leave => Some("SELFTEST leave".to_owned()),
        _ => None,
    }
}

#[derive(Debug)]
struct ActiveConditionWait {
    condition: WaitCondition,
    deadline: Instant,
}

/// Frame-stepped self-test script runner ported from `input_script` in `application/scriptedinput.cpp`.
#[derive(Debug)]
pub struct InputScript {
    lines: Vec<String>,
    next: usize,
    wait_frames: u32,
    wait_condition: Option<ActiveConditionWait>,
    quitting: bool,
    finished: bool,
    input: ScriptedInput,
}

impl InputScript {
    /// Parses a self-test script from text. Blank lines and `#` comment lines are skipped.
    pub fn parse(source: &str) -> Result<Self, ScriptError> {
        if source.len() > MAX_SCRIPT_BYTES {
            return Err(ScriptError::TooLarge { bytes: source.len() });
        }
        let mut lines = Vec::new();
        for raw in source.lines() {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if lines.len() >= MAX_SCRIPT_LINES {
                return Err(ScriptError::TooManyLines);
            }
            lines.push(line.to_owned());
        }
        Ok(Self {
            lines,
            next: 0,
            wait_frames: 0,
            wait_condition: None,
            quitting: false,
            finished: false,
            input: ScriptedInput::new(true),
        })
    }

    /// Loads and parses a self-test script file from disk.
    pub fn from_file(path: &Path) -> Result<Self, ScriptError> {
        // one byte more than allowed is enough to know, whatever the size the system tells
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_SCRIPT_BYTES as u64 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_SCRIPT_BYTES {
            return Err(ScriptError::TooLarge { bytes: bytes.len() });
        }
        let text =
            String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let script = Self::parse(&text)?;
        tracing::info!("SELFTEST: {} steps from {}", script.len(), path.display());
        Ok(script)
    }

    /// Number of active (non-blank, non-comment) lines in this script.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Returns `true` if the script contains no active lines.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Returns `true` once all lines have executed (including any final `quit` delay).
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// Returns `true` once the script has started driving input.
    pub fn is_driving(&self) -> bool {
        self.input.is_driving()
    }

    /// Advances the script by one frame and delivers any queued input to `subject`.
    pub fn step(&mut self, subject: &mut dyn Subject) {
        self.step_at(subject, Instant::now());
    }

    /// Advances the script by one frame using an explicit timestamp `now` (for deterministic tests).
    pub fn step_at(&mut self, subject: &mut dyn Subject, now: Instant) {
        if self.finished {
            return;
        }
        if let Some(active) = &self.wait_condition {
            let satisfied = match &active.condition.target {
                WaitTarget::Frames(_) => true,
                WaitTarget::Value { key, op, expected } => subject
                    .read_value(key)
                    .is_some_and(|actual| op.matches(&actual, expected)),
            };
            if satisfied {
                self.wait_condition = None;
            } else if now >= active.deadline {
                subject.write_log("SELFTEST wait timed out");
                self.wait_condition = None;
            } else {
                return;
            }
        }
        if self.wait_frames > 0 {
            self.wait_frames -= 1;
            return;
        }

        while self.next < self.lines.len() {
            let line = self.lines[self.next].clone();
            self.next += 1;
            let trimmed = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
            let (cmd, rest) = match trimmed.find(|c: char| c.is_ascii_whitespace()) {
                Some(idx) => (&trimmed[..idx], &trimmed[idx..]),
                None => (trimmed, ""),
            };

            match cmd {
                "wait" => {
                    let arg = rest.trim();
                    // whatever stands after the number is no part of it, as in the original
                    let first = arg.split_ascii_whitespace().next().unwrap_or_default();
                    if let Ok(frames) = first.parse::<u32>() {
                        self.wait_frames = frames;
                    } else if let Ok(Request::Wait(condition)) = parse_request(trimmed) {
                        match condition.target {
                            WaitTarget::Frames(frames) => {
                                self.wait_frames = frames;
                            }
                            WaitTarget::Value { .. } => {
                                self.wait_condition = Some(ActiveConditionWait {
                                    deadline: now + condition.timeout,
                                    condition,
                                });
                            }
                        }
                    } else {
                        subject.write_log(&format!("SELFTEST invalid wait: {arg}"));
                    }
                    self.input.deliver(subject);
                    return;
                }
                "screenshot" => {
                    if let Err(err) = subject.take_screenshot(false) {
                        subject.write_log(&format!("SELFTEST screenshot failed: {err}"));
                    }
                    self.wait_frames = SCRIPT_SCREENSHOT_WAIT_FRAMES;
                    self.input.deliver(subject);
                    return;
                }
                "log" => {
                    let text = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
                    subject.write_log(&format!("SELFTEST {text}"));
                }
                "editorscript" => {
                    let file = rest.trim();
                    subject.write_log(&format!(
                        "SELFTEST editorscript {file} ignored (scenery editor is not present)"
                    ));
                }
                "quit" => {
                    if !self.quitting {
                        subject.write_log("SELFTEST done");
                        self.quitting = true;
                        self.wait_frames = SCRIPT_QUIT_WAIT_FRAMES;
                        self.next -= 1;
                        self.input.deliver(subject);
                        return;
                    }
                    self.input.deliver(subject);
                    subject.quit();
                    self.finished = true;
                    return;
                }
                _ => match parse_request(trimmed) {
                    Ok(Request::Command {
                        command,
                        param1,
                        param2,
                        action,
                    }) => {
                        self.input.deliver(subject);
                        for (pressed, left_out) in
                            [(true, CommandAction::Release), (false, CommandAction::Press)]
                        {
                            if action != left_out
                                && let Err(err) = subject.command(command, param1, param2, pressed)
                            {
                                subject.write_log(&format!("SELFTEST command failed: {err}"));
                            }
                        }
                    }
                    Ok(Request::Camera(pos)) => {
                        self.input.deliver(subject);
                        if let Err(err) = move_camera(subject, pos) {
                            subject.write_log(&format!("SELFTEST camera failed: {err}"));
                        }
                    }
                    Ok(ref req) if self.input.dispatch(req, now) => {
                        if let Some(told) = told_of(req) {
                            subject.write_log(&told);
                        }
                    }
                    Ok(_) => subject.write_log(&format!("SELFTEST unknown command {cmd}")),
                    Err(err) if err.starts_with("unknown command ") => {
                        subject.write_log(&format!("SELFTEST {err}"));
                    }
                    // a known one with something wrong after it: `press: unknown key foo`
                    Err(err) => subject.write_log(&format!("SELFTEST {cmd}: {err}")),
                },
            }
        }

        self.input.deliver(subject);
        self.finished = true;
    }
}
