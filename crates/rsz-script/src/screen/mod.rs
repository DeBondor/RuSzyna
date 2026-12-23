// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreenprogram.h, scripting/scriptscreens.cpp
//! Screens in cabs and signs drawn by scripts in Lua and by modules of WebAssembly, with the functions the original gives them
//! (`docs/script_screens_doc.md` there), so that an author writes a screen once.
//!
//! [`ScriptScreens`] draws all of them on threads of its own; [`ScreenProgram`] is one of them, drawn when it is asked to.
//!
//! ```
//! use std::sync::Arc;
//! use rsz_script::screen::{FolderFiles, ScreenKind, ScreenRequest, ScriptScreens, Settings};
//! use rsz_pyhost::Values;
//!
//! # fn game(folder: std::path::PathBuf) {
//! let screens = ScriptScreens::new(Settings::new(Arc::new(FolderFiles::new(folder))));
//! let id = screens.add(ScreenRequest {
//!     kind: ScreenKind::Cab,
//!     script: "dynamic/pkp/ep07_v1/screen.lua".to_owned(),
//!     parameters: Values::default(),   // `parameters:` of the .mmd
//!     key: "ep07-001:screen01".to_owned(),
//!     frames: 0,                       // `frames:`
//! }).expect("Lua is switched on, and the path stays in the game");
//!
//! // in every frame; nothing here waits for a script
//! screens.next_frame();
//! if screens.is_due(id) {
//!     let mut values = Values::default(); // `CabState::values()` of rsz-pyhost
//!     values.set("velocity", 40.0);
//!     screens.submit(id, values, Vec::new());
//! }
//! for (id, picture) in screens.take_pictures() {
//!     // rsz-render: `resources.paint(canvas, &picture.pixels)`, a canvas of the size of the picture
//! }
//! for command in screens.take_commands() {}  // check them against a list of those a screen may give
//! for line in screens.take_log() {}
//! # }
//! ```

mod board;
pub mod drawing;
mod files;
pub mod kernels;
mod lua;
mod schedule;
pub mod signs;
mod wasm;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use rsz_pyhost::{Value, Values};

use crate::lua::{Budget, Level, LogLine, ScriptError, StopReason};
pub use board::{ScreenCommand, ScreenId, ScreenLine, ScreenRequest, ScreenState, ScriptScreens, Settings};
pub use files::{FolderFiles, ScreenFiles};
pub use kernels::PostStep;
pub use schedule::FrameSchedule;

/// The longest side of an image, in pixels.
pub const MAX_SIDE: usize = 4096;
/// The most commands a call into a screen may give.
pub const MAX_COMMANDS: usize = 64;
/// The longest name of a command.
pub const MAX_COMMAND_NAME: usize = 64;
/// The most lines a call into a screen may add to the log.
pub const MAX_LINES: usize = 32;
/// The longest line of the log, in bytes; a longer one is cut.
pub const MAX_LINE: usize = 1024;
/// The largest file a screen reads: its script or module, a file below its folder.
pub const MAX_FILE: u64 = 16 * 1024 * 1024;

/// Where a screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenKind {
    /// In the cab somebody drives from: it may give commands.
    Cab,
    /// Outside, such as the sign with the destination: it only shows.
    External,
}

/// What a script of a screen is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenLanguage {
    /// Lua 5.1.
    Lua,
    /// A module of WebAssembly.
    Wasm,
}

impl ScreenLanguage {
    /// By the end of the name of the script.
    pub fn of(script: &str) -> Option<Self> {
        let is = |end: &str| script.len() > end.len() && script.to_ascii_lowercase().ends_with(end);
        match () {
            () if is(".lua") => Some(Self::Lua),
            () if is(".wasm") => Some(Self::Wasm),
            () => None,
        }
    }
}

/// How much a screen may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenLimits {
    /// A call into the screen: its loading, a picture.
    pub call: Budget,
    /// Bytes it holds, with the pixels of its images.
    pub memory: usize,
}

impl Default for ScreenLimits {
    fn default() -> Self {
        Self {
            call: Budget {
                instructions: 200_000_000,
                time: Duration::from_secs(5),
            },
            memory: 128 * 1024 * 1024,
        }
    }
}

/// A finished picture: 4 bytes for a pixel (red, green, blue, alpha; sRGB), the top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Pixels in a row.
    pub width: usize,
    /// Rows.
    pub height: usize,
    /// The pixels.
    pub pixels: Vec<u8>,
    /// What is still to be done to it, one after another, before it is shown. Empty unless the renderer asked for it
    /// ([`Settings::leaves_post`]).
    pub steps: Vec<PostStep>,
}

impl Picture {
    /// The size it has after its steps.
    pub fn final_size(&self) -> (usize, usize) {
        self.steps
            .iter()
            .fold((self.width, self.height), |size, step| step.size_after(size))
    }

    /// Does the steps. Nothing when one of them doesn't fit.
    pub fn finished(mut self) -> Option<Self> {
        for step in std::mem::take(&mut self.steps) {
            let (width, height) = step.size_after((self.width, self.height));
            self.pixels = step.apply(&self.pixels, self.width, self.height)?;
            (self.width, self.height) = (width, height);
        }
        Some(self)
    }
}

/// A command a screen gives, by the name the original has for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The name, as `lightsset`. It comes from a stranger: it need not exist.
    pub name: String,
    /// Its two parameters.
    pub parameters: [i32; 2],
}

/// What came of a call into a screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    /// The picture; nothing when the one before stays.
    pub picture: Option<Picture>,
    /// The commands it gave, in their order.
    pub commands: Vec<Command>,
}

/// Why a screen can't be loaded, or doesn't run any more. It is switched off then.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScreenError {
    /// There is no such script, or it is too large.
    #[error("not found, or larger than {MAX_FILE} bytes")]
    Unreadable,
    /// The name of the script tells no language.
    #[error("neither a script in Lua (.lua) nor a module of WebAssembly (.wasm)")]
    NoLanguage,
    /// The script or the module isn't what it should be.
    #[error("{0}")]
    Broken(String),
    /// It failed.
    #[error("{part} failed: {text}")]
    Failed {
        /// The part of it: `render`, `init`, `screen_render`.
        part: &'static str,
        /// What the interpreter says.
        text: String,
    },
    /// It was stopped at a limit.
    #[error("{part} stopped: {reason}")]
    Stopped {
        /// The part of it.
        part: &'static str,
        /// The limit.
        reason: StopReason,
    },
}

impl ScreenError {
    fn of_script(part: &'static str, error: ScriptError) -> Self {
        match error {
            ScriptError::Stopped { reason, .. } => ScreenError::Stopped { part, reason },
            other => ScreenError::Broken(other.to_string()),
        }
    }
}

/// The values in the order in which a later one covers an earlier one of the same name: texts after numbers, as
/// [`Values::get`] has it.
fn in_order(values: &Values) -> Vec<(&str, &Value)> {
    let mut sorted: Vec<_> = values.iter().collect();
    sorted.sort_by_key(|(_, value)| match value {
        Value::Float(_) => 0,
        Value::Integer(_) => 1,
        Value::Bool(_) => 2,
        Value::Text(_) => 3,
        Value::Points(_) => 4,
    });
    sorted
}

/// What a call gives besides its picture, held to the limits of a call.
#[derive(Debug, Default)]
struct Output {
    commands: Vec<Command>,
    lines: Vec<LogLine>,
    in_call: usize,
    /// Each is told once for a screen.
    told_commands: bool,
    told_lines: bool,
    told_outside: bool,
}

impl Output {
    fn start_call(&mut self) {
        self.in_call = 0;
        self.commands.clear();
    }

    fn report(&mut self, text: String) {
        self.lines.push(LogLine {
            level: Level::Error,
            text,
        });
    }

    fn log(&mut self, text: &str) {
        self.in_call += 1;
        if self.in_call > MAX_LINES {
            if !std::mem::replace(&mut self.told_lines, true) {
                self.report(format!("lines over {MAX_LINES} in a call are dropped"));
            }
            return;
        }
        let mut end = text.len().min(MAX_LINE);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let cut = if end < text.len() {
            format!("{} [cut at {end} of {} bytes]", &text[..end], text.len())
        } else {
            text.to_owned()
        };
        self.lines.push(LogLine {
            level: Level::Info,
            text: cut,
        });
    }

    fn command(&mut self, kind: ScreenKind, name: &str, parameters: [i32; 2]) {
        if kind != ScreenKind::Cab {
            if !std::mem::replace(&mut self.told_outside, true) {
                self.report("commands are only taken from screens in a cab".to_owned());
            }
            return;
        }
        if self.commands.len() >= MAX_COMMANDS || name.len() > MAX_COMMAND_NAME {
            if !std::mem::replace(&mut self.told_commands, true) {
                self.report(format!(
                    "commands over {MAX_COMMANDS} in a call, or with names over {MAX_COMMAND_NAME} bytes, are dropped"
                ));
            }
            return;
        }
        self.commands.push(Command {
            name: name.to_owned(),
            parameters,
        });
    }
}

enum Program {
    Lua(Box<lua::LuaScreen>),
    Wasm(Box<wasm::WasmScreen>),
}

/// A screen at work: a script with what it keeps between its pictures.
pub struct ScreenProgram(Program);

impl std::fmt::Debug for ScreenProgram {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self.0 {
            Program::Lua(_) => "ScreenProgram(Lua)",
            Program::Wasm(_) => "ScreenProgram(Wasm)",
        })
    }
}

impl ScreenProgram {
    /// Loads a script by its path from the folder of the game, and runs its setup. `now` is the time in seconds the screens go by,
    /// one for all of them. Set to true, `called_off` stops the call in progress soon, and all later ones; only Lua looks at it, as a
    /// module has little fuel. `lines` gets what the script writes to the log meanwhile.
    pub fn load(
        files: Arc<dyn ScreenFiles>,
        script: &str,
        kind: ScreenKind,
        limits: ScreenLimits,
        now: f64,
        called_off: Arc<AtomicBool>,
        lines: &mut Vec<LogLine>,
    ) -> Result<Self, ScreenError> {
        let language = ScreenLanguage::of(script).ok_or(ScreenError::NoLanguage)?;
        let place = files::ScriptPlace::new(files, script);
        match language {
            ScreenLanguage::Lua => lua::LuaScreen::load(place, kind, limits, now, called_off, lines)
                .map(|screen| Self(Program::Lua(Box::new(screen)))),
            ScreenLanguage::Wasm => wasm::WasmScreen::load(place, kind, limits, now, lines)
                .map(|screen| Self(Program::Wasm(Box::new(screen)))),
        }
    }

    /// Asks for a picture. After an error the screen isn't to be asked again.
    pub fn render(
        &mut self,
        values: &Values,
        now: f64,
        lines: &mut Vec<LogLine>,
    ) -> Result<Drawn, ScreenError> {
        match &mut self.0 {
            Program::Lua(screen) => screen.render(values, now, lines),
            Program::Wasm(screen) => screen.render(values, now, lines),
        }
    }
}
