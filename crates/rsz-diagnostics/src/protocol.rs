// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/diagnosticserver.cpp, application/diagnosticchannel.cpp
//! Line-based protocol parser, hold tracking, wait conditions, and JSON response formatting.

use std::time::Duration;

use rsz_input::{Command, Key};
use serde_json::{Value, json};

use crate::keys::parse_key;
use crate::subject::MouseButton;

/// Default number of log lines returned when `log` is called without a count.
pub const DEFAULT_LOG_LINES: usize = 60;
/// Maximum number of log lines a single `log` request may ask for.
pub const MAX_LOG_LINES: usize = 1000;
/// Default timeout in seconds for a `wait` condition.
pub const DEFAULT_WAIT_TIMEOUT_SECS: f64 = 10.0;
/// Maximum timeout in seconds for a `wait` condition.
pub const MAX_WAIT_TIMEOUT_SECS: f64 = 60.0;
/// Maximum number of frames a `wait frames <n>` request may wait for.
pub const MAX_WAIT_FRAMES: u32 = 6000;

/// What a channel line holds down and the synthetic line that lets it go when a client disconnects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hold {
    /// Key identifying what is held (e.g. `"key shift"`, `"button left"`, `"command trainbrakeset"`).
    pub what: String,
    /// Line dispatched to release the hold on disconnect.
    pub release: String,
    /// `true` when the line acquires the hold, `false` when it releases it.
    pub pressed: bool,
}

/// Action mode of a `command` request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandAction {
    /// Press and immediately release in the same frame.
    Tap,
    /// Press and hold until released or disconnected.
    Press,
    /// Release a previously pressed command.
    Release,
}

/// Comparison operator for `wait <key> <op> <expected>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareOp {
    /// Equal (`==` or `=`).
    Eq,
    /// Not equal (`!=`).
    Ne,
    /// Less than (`<`).
    Lt,
    /// Less than or equal (`<=`).
    Le,
    /// Greater than (`>`).
    Gt,
    /// Greater than or equal (`>=`).
    Ge,
    /// Case-insensitive substring match (`contains`).
    Contains,
}

impl CompareOp {
    /// Parses a comparison operator token.
    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "==" | "=" => Some(Self::Eq),
            "!=" => Some(Self::Ne),
            "<" => Some(Self::Lt),
            "<=" => Some(Self::Le),
            ">" => Some(Self::Gt),
            ">=" => Some(Self::Ge),
            "contains" => Some(Self::Contains),
            _ => None,
        }
    }

    /// Evaluates the operator against an observed JSON value and an expected JSON value.
    pub fn matches(self, actual: &Value, expected: &Value) -> bool {
        match self {
            Self::Eq => values_equal(actual, expected),
            Self::Ne => !values_equal(actual, expected),
            Self::Lt => compare_numbers(actual, expected).is_some_and(|ord| ord.is_lt()),
            Self::Le => compare_numbers(actual, expected).is_some_and(|ord| ord.is_le()),
            Self::Gt => compare_numbers(actual, expected).is_some_and(|ord| ord.is_gt()),
            Self::Ge => compare_numbers(actual, expected).is_some_and(|ord| ord.is_ge()),
            Self::Contains => actual
                .as_str()
                .is_some_and(|text| text.to_lowercase().contains(&text_of(expected).to_lowercase())),
        }
    }
}

/// What was expected as text: `123` in a request may mean the name of a vehicle as well as a number.
fn text_of(expected: &Value) -> String {
    expected
        .as_str()
        .map_or_else(|| expected.to_string(), str::to_owned)
}

fn values_equal(actual: &Value, expected: &Value) -> bool {
    if let Value::String(actual) = actual {
        return *actual == text_of(expected);
    }
    if let (Some(a), Some(b)) = (actual.as_f64(), expected.as_f64()) {
        return (a - b).abs() <= 1e-9;
    }
    actual == expected
}

fn compare_numbers(actual: &Value, expected: &Value) -> Option<std::cmp::Ordering> {
    let a = actual.as_f64()?;
    let b = expected.as_f64()?;
    a.partial_cmp(&b)
}

/// Target of a `wait` request.
#[derive(Clone, Debug, PartialEq)]
pub enum WaitTarget {
    /// Wait for a fixed number of frames.
    Frames(u32),
    /// Wait until a subject value satisfies a comparison.
    Value {
        /// Key passed to [`crate::Subject::read_value`].
        key: String,
        /// Comparison operator.
        op: CompareOp,
        /// Expected value.
        expected: Value,
    },
}

/// A parsed `wait` condition and its timeout.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitCondition {
    /// What to wait for.
    pub target: WaitTarget,
    /// Maximum wall-clock time to wait before timing out.
    pub timeout: Duration,
}

/// A parsed diagnostic protocol request.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Authenticate the connection (`auth <token>`).
    Auth(String),
    /// Query full subject state (`state`).
    State,
    /// Query vehicle state (`vehicle`).
    Vehicle,
    /// Query simulation state (`simulation`).
    Simulation,
    /// Query frame timing breakdown (`frame_times`).
    FrameTimes,
    /// Read a named value (`value <key>` / `get <key>`).
    ReadValue(String),
    /// Read recent log lines (`log [lines [contains]]`).
    Log {
        /// Maximum number of lines to return.
        lines: usize,
        /// Optional case-insensitive substring filter.
        contains: Option<String>,
    },
    /// Request a screenshot (`screenshot`).
    Screenshot,
    /// Move the mouse cursor (`mouse <x> <y>`).
    Mouse {
        /// Horizontal coordinate in window pixels.
        x: f64,
        /// Vertical coordinate in window pixels.
        y: f64,
    },
    /// Cursor leaves the window (`leave`).
    Leave,
    /// Press or release a mouse button (`button <left|right|middle> [press|release]`).
    Button {
        /// Which mouse button.
        button: MouseButton,
        /// `true` for press, `false` for release.
        pressed: bool,
    },
    /// Scroll the mouse wheel (`wheel <offset>`).
    Wheel(f64),
    /// Press a key (`press <key>`).
    Press(Key),
    /// Release a key (`release <key>`).
    Release(Key),
    /// Press and release a key (`tap <key>`).
    Tap(Key),
    /// Type UTF-8 text (`type <text>`).
    Type(String),
    /// Toggle software cursor (`softcursor <0|1>`).
    SoftCursor(bool),
    /// Send a simulation command (`command <name> [p1 [p2 [tap|press|release]]]`).
    Command {
        /// Simulation command.
        command: Command,
        /// First numeric parameter.
        param1: f64,
        /// Second numeric parameter.
        param2: f64,
        /// Tap, press, or release.
        action: CommandAction,
    },
    /// Teleport the free camera (`camera <x> <y> <z>`).
    Camera([f64; 3]),
    /// Wait for frames or a condition without blocking the frame loop.
    Wait(WaitCondition),
    /// Request a clean shutdown (`quit`).
    Quit,
}

/// Returns `true` when `line` looks like an HTTP request line (cross-site browser protection).
pub fn is_http_request_line(line: &str) -> bool {
    line.ends_with(" HTTP/1.0") || line.ends_with(" HTTP/1.1")
}

/// Determines whether a diagnostic channel line acquires or releases a hold.
///
/// Ported from `DiagnosticHoldOf` in `application/diagnosticserver.cpp`.
pub fn hold_of(line: &str) -> Option<Hold> {
    let mut words = line.split_ascii_whitespace();
    let name = words.next()?;
    let target = words.next()?;
    if name == "press" || name == "release" {
        return Some(Hold {
            what: format!("key {target}"),
            release: format!("release {target}"),
            pressed: name == "press",
        });
    }
    if name == "button" {
        // As scripted_input reads it: a button without "release" is pressed.
        let action = words.next().unwrap_or("");
        return Some(Hold {
            what: format!("button {target}"),
            release: format!("button {target} release"),
            pressed: action != "release",
        });
    }
    if name == "command" {
        let first = words.next()?;
        let second = words.next()?;
        let action = words.next()?;
        if action == "press" || action == "release" {
            return Some(Hold {
                what: format!("command {target}"),
                release: format!("command {target} {first} {second} release"),
                pressed: action == "press",
            });
        }
    }
    None
}

/// Parses a single line of the diagnostic protocol into a [`Request`].
pub fn parse_request(line: &str) -> Result<Request, String> {
    let trimmed = line.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Err("empty command".to_owned());
    }
    let (name, rest) = split_first_word(trimmed);
    match name {
        "auth" => {
            let token = rest.trim();
            if token.is_empty() {
                return Err("auth takes a token".to_owned());
            }
            Ok(Request::Auth(token.to_owned()))
        }
        "state" => Ok(Request::State),
        "vehicle" => Ok(Request::Vehicle),
        "simulation" => Ok(Request::Simulation),
        "frame_times" | "timings" => Ok(Request::FrameTimes),
        "value" | "get" => {
            let key = rest.trim();
            if key.is_empty() || key.contains(char::is_whitespace) {
                return Err("value takes a single key".to_owned());
            }
            Ok(Request::ReadValue(key.to_owned()))
        }
        "log" => parse_log(rest),
        "screenshot" => Ok(Request::Screenshot),
        "mouse" => {
            let mut words = rest.split_ascii_whitespace();
            let x = parse_finite(words.next().ok_or("mouse takes x y")?)
                .ok_or("mouse takes finite numbers x y")?;
            let y = parse_finite(words.next().ok_or("mouse takes x y")?)
                .ok_or("mouse takes finite numbers x y")?;
            Ok(Request::Mouse { x, y })
        }
        "leave" => Ok(Request::Leave),
        "button" => {
            let mut words = rest.split_ascii_whitespace();
            let which = words
                .next()
                .ok_or("button takes left|right|middle [press|release]")?;
            let button = MouseButton::parse(which).ok_or_else(|| format!("unknown mouse button {which}"))?;
            let pressed = match words.next() {
                None | Some("press") => true,
                Some("release") => false,
                Some(other) => {
                    return Err(format!("button takes press or release, not {other}"));
                }
            };
            Ok(Request::Button { button, pressed })
        }
        "wheel" => {
            let token = rest
                .split_ascii_whitespace()
                .next()
                .ok_or("wheel takes a number")?;
            let offset = parse_finite(token).ok_or("wheel takes a finite number")?;
            Ok(Request::Wheel(offset))
        }
        "press" | "release" | "tap" => {
            let key_name = rest
                .split_ascii_whitespace()
                .next()
                .ok_or_else(|| format!("{name} takes a key name"))?;
            let key = parse_key(key_name).ok_or_else(|| format!("unknown key {key_name}"))?;
            Ok(match name {
                "press" => Request::Press(key),
                "release" => Request::Release(key),
                _ => Request::Tap(key),
            })
        }
        "type" => {
            let text = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
            Ok(Request::Type(text.to_owned()))
        }
        "softcursor" => {
            let token = rest.split_ascii_whitespace().next();
            let enabled = match token {
                None | Some("true" | "on") => true,
                Some("false" | "off") => false,
                // any number but 0 shows it, as in the original
                Some(other) => match other.parse::<i32>() {
                    Ok(number) => number != 0,
                    Err(_) => return Err(format!("softcursor takes 0 or 1, not {other}")),
                },
            };
            Ok(Request::SoftCursor(enabled))
        }
        "command" => parse_command(rest),
        "camera" => {
            let mut words = rest.split_ascii_whitespace();
            let x = parse_finite(words.next().ok_or("camera takes x y z")?).ok_or("camera takes x y z")?;
            let y = parse_finite(words.next().ok_or("camera takes x y z")?).ok_or("camera takes x y z")?;
            let z = parse_finite(words.next().ok_or("camera takes x y z")?).ok_or("camera takes x y z")?;
            Ok(Request::Camera([x, y, z]))
        }
        "wait" => parse_wait(rest).map(Request::Wait),
        "quit" => Ok(Request::Quit),
        other => Err(format!("unknown command {other}")),
    }
}

fn split_first_word(text: &str) -> (&str, &str) {
    match text.find(|c: char| c.is_ascii_whitespace()) {
        Some(idx) => (&text[..idx], &text[idx..]),
        None => (text, ""),
    }
}

fn parse_finite(token: &str) -> Option<f64> {
    let value: f64 = token.parse().ok()?;
    value.is_finite().then_some(value)
}

fn parse_log(rest: &str) -> Result<Request, String> {
    let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return Ok(Request::Log {
            lines: DEFAULT_LOG_LINES,
            contains: None,
        });
    }
    let (first, tail) = split_first_word(trimmed);
    let lines: usize = first
        .parse()
        .map_err(|_| format!("log takes a line count, not {first}"))?;
    let lines = lines.clamp(1, MAX_LOG_LINES);
    let filter = tail.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let contains = (!filter.is_empty()).then(|| filter.to_owned());
    Ok(Request::Log { lines, contains })
}

fn parse_command(rest: &str) -> Result<Request, String> {
    let mut words = rest.split_ascii_whitespace();
    let name = words.next().ok_or("command takes a name")?;
    let first_text = words.next().unwrap_or("0");
    let second_text = words.next().unwrap_or("0");
    let action_text = words.next().unwrap_or("tap");

    let param1 = parse_finite(first_text)
        .ok_or_else(|| format!("command takes numbers as its parameters, not {first_text} {second_text}"))?;
    let param2 = parse_finite(second_text)
        .ok_or_else(|| format!("command takes numbers as its parameters, not {first_text} {second_text}"))?;
    let command = Command::from_name(name).ok_or_else(|| format!("unknown simulation command {name}"))?;
    let action = match action_text {
        "tap" => CommandAction::Tap,
        "press" => CommandAction::Press,
        "release" => CommandAction::Release,
        other => {
            return Err(format!("command takes tap, press or release, not {other}"));
        }
    };
    Ok(Request::Command {
        command,
        param1,
        param2,
        action,
    })
}

fn parse_wait(rest: &str) -> Result<WaitCondition, String> {
    let mut words = rest.split_ascii_whitespace();
    let first = words
        .next()
        .ok_or("wait takes `frames <n>` or `<key> <op> <expected> [timeout]`")?;
    if first == "frames" {
        let count_text = words.next().ok_or("wait frames takes a frame count")?;
        let count: u32 = count_text
            .parse()
            .map_err(|_| format!("wait frames takes a non-negative integer, not {count_text}"))?;
        if count > MAX_WAIT_FRAMES {
            return Err(format!("wait frames exceeds maximum of {MAX_WAIT_FRAMES}"));
        }
        return Ok(WaitCondition {
            target: WaitTarget::Frames(count),
            timeout: Duration::from_secs_f64(MAX_WAIT_TIMEOUT_SECS),
        });
    }
    let key = first.to_owned();
    let op_text = words
        .next()
        .ok_or("wait takes `<key> <op> <expected> [timeout]`")?;
    let op = CompareOp::parse(op_text).ok_or_else(|| format!("unknown wait operator {op_text}"))?;
    let expected_text = words
        .next()
        .ok_or("wait takes `<key> <op> <expected> [timeout]`")?;
    let expected = parse_expected_value(expected_text);
    let timeout_secs = match words.next() {
        Some(text) => {
            let secs = parse_finite(text)
                .ok_or_else(|| format!("wait timeout must be a finite number, not {text}"))?;
            if secs < 0.0 {
                return Err("wait timeout must not be negative".to_owned());
            }
            secs.min(MAX_WAIT_TIMEOUT_SECS)
        }
        None => DEFAULT_WAIT_TIMEOUT_SECS,
    };
    Ok(WaitCondition {
        target: WaitTarget::Value { key, op, expected },
        timeout: Duration::from_secs_f64(timeout_secs),
    })
}

fn parse_expected_value(token: &str) -> Value {
    match serde_json::from_str::<Value>(token) {
        Ok(Value::Number(n)) => Value::Number(n),
        Ok(Value::Bool(b)) => Value::Bool(b),
        Ok(Value::String(s)) => Value::String(s),
        _ => Value::String(token.to_owned()),
    }
}

/// Formats `{"ok":true}`.
pub fn ok_json() -> String {
    r#"{"ok":true}"#.to_owned()
}

/// Formats `{"error":"<message>"}`.
pub fn error_json(message: &str) -> String {
    json!({ "error": message }).to_string()
}
