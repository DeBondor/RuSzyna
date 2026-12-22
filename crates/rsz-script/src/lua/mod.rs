// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luasandbox.cpp
//! The Lua scripts of a scenery (`lua <file>` in the `.scn`).
//!
//! A scenery has one [`SceneryScripts`]: its scripts share their globals. A script is run while the scenery loads; it makes
//! events, whose functions the owner of the simulation calls when the events run.

mod api;
mod guard;
mod host;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mlua::chunk::ChunkMode;
use mlua::{Function, IntoLuaMulti, Lua, LuaOptions, MultiValue, StdLib, Table, Value};

pub use api::{MAX_EVENTS, MAX_TEXT};
pub use guard::{Budget, HOOK_INTERVAL, StopReason};

use crate::files::{self, Folders, MAX_SCRIPT_FILE};
use crate::world::{HandlerCall, World};
use api::Api;
use guard::{Guard, collector_off};

/// The most lines the scripts add to the log in one call.
pub const MAX_LOG_LINES: usize = 200;
/// The longest line of the log, in bytes; a longer one is cut.
pub const MAX_LOG_LINE: usize = 4096;

/// What scripts may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The load of a script.
    pub load: Budget,
    /// A run of an event, with the events it runs at once.
    pub event: Budget,
    /// Bytes all the scripts of the scenery hold. Together with garbage not collected yet they stay below twice as much.
    pub memory: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            load: Budget {
                instructions: 200_000_000,
                time: Duration::from_secs(10),
            },
            event: Budget {
                instructions: 20_000_000,
                time: Duration::from_secs(2),
            },
            memory: 64 * 1024 * 1024,
        }
    }
}

/// How important a line of the log is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Error,
}

/// Something a script wrote, or did wrong without being stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub level: Level,
    pub text: String,
}

/// Why a script, or the function of an event, didn't run to its end. The scripts stay usable after any of these.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ScriptError {
    /// Lua itself couldn't be started.
    #[error("Lua can't be started: {0}")]
    Setup(String),
    #[error(
        "{0}: not found, not a file, larger than {MAX_SCRIPT_FILE} bytes, or outside the scenery folder (an \
         absolute path, a drive or '..')"
    )]
    Unreadable(String),
    #[error("{0}: precompiled scripts aren't loaded")]
    Precompiled(String),
    /// Not Lua, or an error while it ran; the text names the file and the line.
    #[error("{0}")]
    Failed(String),
    /// Stopped at a limit. An event whose function was stopped does nothing from then on.
    #[error("{script}: {reason}")]
    Stopped { script: String, reason: StopReason },
}

/// The lines of the log since they were taken, and how many of them the call in progress wrote.
#[derive(Default)]
struct Log {
    lines: Vec<LogLine>,
    in_call: usize,
}

impl Log {
    fn add(&mut self, level: Level, text: &str) {
        self.in_call += 1;
        if self.in_call > MAX_LOG_LINES {
            if self.in_call == MAX_LOG_LINES + 1 {
                let text = format!("lines over {MAX_LOG_LINES} in a call are dropped");
                self.lines.push(LogLine {
                    level: Level::Error,
                    text,
                });
            }
            return;
        }
        let mut end = text.len().min(MAX_LOG_LINE);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        self.lines.push(LogLine {
            level,
            text: text[..end].to_owned(),
        });
    }
}

/// The scripts of a scenery and all they hold.
pub struct SceneryScripts {
    lua: Lua,
    /// Holds the function which reaches the world, while a script runs.
    slot: Table,
    run: Function,
    call_handler: Function,
    switch_off: Function,
    api: Api,
    guard: Guard,
    log: Arc<Mutex<Log>>,
    folders: Folders,
    limits: Limits,
}

impl SceneryScripts {
    /// Starts Lua, with no script yet. `seed` is the one of the session: what the scripts draw follows from it.
    pub fn new(folders: Folders, limits: Limits, seed: u64) -> Result<Self, ScriptError> {
        Self::start(folders, limits, seed).map_err(|error| ScriptError::Setup(host::error_text(&error)))
    }

    fn start(folders: Folders, limits: Limits, seed: u64) -> mlua::Result<Self> {
        let libraries = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::OS;
        let lua = Lua::new_with(libraries, LuaOptions::default())?;
        let guard = Guard::new(limits.memory);
        let log = Arc::new(Mutex::new(Log::default()));
        let slot = lua.create_table()?;
        let names = lua.create_sequence_from(api::operation_names())?;
        let host = host::functions(&lua, &guard, &log, seed)?;
        let prelude = lua.load(include_str!("prelude.lua")).set_name("=eu07");
        let (run, call_handler, switch_off) = prelude.call((host, slot.clone(), names))?;
        let api = Api::new(&lua, guard.clone(), log.clone(), folders.clone(), seed)?;
        guard.install(&lua)?;
        Ok(Self {
            lua,
            slot,
            run,
            call_handler,
            switch_off,
            api,
            guard,
            log,
            folders,
            limits,
        })
    }

    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the scripts wrote since the last time, and what they did wrong without being stopped. To be asked after every
    /// call.
    pub fn take_log(&mut self) -> Vec<LogLine> {
        std::mem::take(&mut self.log().lines)
    }

    /// Runs a script of the scenery folder, as `lua <file>` of a scenery does. What it did until an error stays done.
    pub fn run_file(&mut self, path: &str, world: &mut dyn World) -> Result<(), ScriptError> {
        let folder = self.folders.scenery.as_deref();
        let source = folder
            .and_then(|folder| files::read_file(folder, path, MAX_SCRIPT_FILE))
            .ok_or_else(|| ScriptError::Unreadable(path.to_owned()))?;
        self.run_source(path, &source, world)
    }

    /// Runs a script from its text: UTF-8, or else Windows-1250. `name` is how errors call it.
    pub fn run_source(
        &mut self,
        name: &str,
        source: &[u8],
        world: &mut dyn World,
    ) -> Result<(), ScriptError> {
        if source.first() == Some(&0x1b) {
            return Err(ScriptError::Precompiled(name.to_owned()));
        }
        let text = host::decode(source);
        // as LuaJIT: a mark of UTF-8 and a first line for a shell aren't part of the script
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let text = if text.starts_with('#') {
            format!("--{text}")
        } else {
            text.to_owned()
        };
        let chunk = self
            .lua
            .load(text)
            .set_name(format!("@{name}"))
            .set_mode(ChunkMode::Text);
        let chunk = match chunk.into_function() {
            Ok(chunk) => chunk,
            Err(error) => return Err(ScriptError::Failed(host::error_text(&error))),
        };
        let run = self.run.clone();
        self.enter(self.limits.load, name, world, &run, chunk)
    }

    /// Calls the function of an event which came out of the queue. A function which is stopped at a limit isn't called
    /// again: the event does nothing from then on.
    pub fn call_handler(&mut self, call: HandlerCall, world: &mut dyn World) -> Result<(), ScriptError> {
        let name = format!("event {}", world.event_name(call.event).as_deref().unwrap_or("?"));
        let function = self.call_handler.clone();
        let (event, activator) = self
            .api
            .handler_arguments(&self.lua, &call)
            .map_err(|error| ScriptError::Failed(format!("{name}: {}", host::error_text(&error))))?;
        let arguments = (call.handler.0, event, activator);
        let result = self.enter(self.limits.event, &name, world, &function, arguments);
        if let Err(ScriptError::Stopped { .. }) = &result {
            // the budget of the call is spent, so in one of its own
            self.guard.start(self.limits.event);
            let _ = self.switch_off.call::<()>(call.handler.0);
        }
        result.map_err(|error| match error {
            ScriptError::Failed(text) => ScriptError::Failed(format!("{name}: {text}")),
            other => other,
        })
    }

    /// Bytes the scripts take now, garbage included.
    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }

    /// A call into Lua, with the world within reach. `function` is of the prelude: it gives the text of the error of the
    /// script, if there was one.
    fn enter(
        &mut self,
        budget: Budget,
        name: &str,
        world: &mut dyn World,
        function: &Function,
        arguments: impl IntoLuaMulti,
    ) -> Result<(), ScriptError> {
        self.log().in_call = 0;
        self.guard.start(budget);
        let (slot, api) = (&self.slot, &mut self.api);
        let result = self.lua.scope(|scope| {
            let reach = scope.create_function_mut(|lua, mut arguments: MultiValue| {
                let number = match arguments.pop_front() {
                    Some(Value::Integer(number)) => usize::try_from(number).unwrap_or(0),
                    Some(Value::Number(number)) => number as usize,
                    _ => 0,
                };
                collector_off(lua, || api.call(lua, world, number, arguments))
            })?;
            slot.raw_set("world", reach)?;
            let result = function.call::<Option<mlua::LuaString>>(arguments);
            slot.raw_set("world", Value::Nil)?;
            result
        });
        if let Some(reason) = self.guard.stopped() {
            // what the call left behind, a heap run over the limit
            let _ = self.lua.gc_collect();
            return Err(ScriptError::Stopped {
                script: name.to_owned(),
                reason,
            });
        }
        match result {
            Ok(None) => Ok(()),
            Ok(Some(text)) => Err(ScriptError::Failed(host::decode(&text.as_bytes()))),
            Err(error) => Err(ScriptError::Failed(host::error_text(&error))),
        }
    }
}
