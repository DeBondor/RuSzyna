// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, scripting/luasandbox.cpp
//! The Lua scripts of a scenery (`lua <file>` in the `.scn`).
//!
//! A scenery has one [`SceneryScripts`]: its scripts share their globals. A script is run while the scenery loads; it makes
//! events, whose functions the owner of the simulation calls when the events run.

mod api;
pub(crate) mod arguments;
mod clock;
mod full;
pub(crate) mod guard;
pub(crate) mod host;
mod journal;
mod jumps;
pub(crate) mod number;
pub(crate) mod source;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mlua::chunk::ChunkMode;
use mlua::{Function, IntoLuaMulti, Lua, LuaOptions, MultiValue, StdLib, Table, Value};
use rsz_core::Rng;

pub use api::{MAX_EVENT_NAMES, MAX_EVENTS};
pub use arguments::MAX_TEXT;
pub use guard::{Budget, HOOK_INTERVAL, StopReason};
pub use journal::{RestoreError, SaveError};

use crate::files::{self, Folders, MAX_SCRIPT_FILE};
use crate::world::{Cause, HandlerCall, World};
use api::Api;
use guard::{Guard, collector_off};
use journal::{Journal, Outside, Print, Recorder, Replay, Saved, Work};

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
    /// The events which run in one step of the simulation, all together. No event is stopped by it, but once they took so much the
    /// others wait for the next step: see [`SceneryScripts::begin_step`].
    pub step: Budget,
    /// Bytes all the scripts of the scenery hold. Together with garbage not collected yet they stay below twice as much.
    pub memory: usize,
    /// Bytes of what the scripts were told, kept for [`SceneryScripts::save`]. With more the scripts go on, but can't be saved.
    /// 0: nothing is kept.
    pub journal: usize,
    /// How long [`SceneryScripts::restore`] may take.
    pub restore: Duration,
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
            // thousands of events as they are written; a step is 0.02 s
            step: Budget {
                instructions: 5_000_000,
                time: Duration::from_millis(100),
            },
            memory: 64 * 1024 * 1024,
            journal: 64 * 1024 * 1024,
            restore: Duration::from_secs(60),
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
pub(crate) struct Log {
    pub lines: Vec<LogLine>,
    pub in_call: usize,
}

impl Log {
    pub fn add(&mut self, level: Level, text: &str) {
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

/// The text of a script as Lua is to get it, made into a function.
pub(crate) fn compile(
    lua: &Lua,
    power: &Function,
    name: &str,
    source: &[u8],
) -> Result<Function, ScriptError> {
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
    let (text, wants_power) = source::portable(&text);
    let failed = |error| ScriptError::Failed(host::error_text(&error));
    let chunk = lua
        .load(text.as_ref())
        .set_name(format!("@{name}"))
        .set_mode(ChunkMode::Text)
        .into_function()
        .map_err(failed)?;
    if wants_power {
        chunk.call(power).map_err(failed)
    } else {
        Ok(chunk)
    }
}

/// A new state of Lua with the libraries a script may have, and what `sandbox.lua` gives.
pub(crate) fn sandbox(
    guard: &Guard,
    log: &Arc<Mutex<Log>>,
    rng: &Arc<Mutex<Rng>>,
    memory: usize,
) -> mlua::Result<(Lua, Table)> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH,
        LuaOptions::default(),
    )?;
    let host = host::functions(&lua, guard, log, rng, memory)?;
    let kit = lua
        .load(include_str!("sandbox.lua"))
        .set_name("=eu07")
        .call(host)?;
    Ok((lua, kit))
}

/// The scripts of a scenery and all they hold.
pub struct SceneryScripts {
    lua: Lua,
    /// Holds the function which reaches the world, while a script runs.
    slot: Table,
    run: Function,
    call_handler: Function,
    switch_off: Function,
    /// What `^` is in the scripts.
    power: Function,
    api: Api,
    guard: Guard,
    log: Arc<Mutex<Log>>,
    /// What `math.random` draws from.
    rng: Arc<Mutex<Rng>>,
    folders: Folders,
    limits: Limits,
    seed: u64,
    journal: Journal,
    step_began: Instant,
}

impl SceneryScripts {
    /// Starts Lua, with no script yet. `seed` is the one of the session: what the scripts draw follows from it.
    pub fn new(folders: Folders, limits: Limits, seed: u64) -> Result<Self, ScriptError> {
        Self::start(folders, limits, seed).map_err(|error| ScriptError::Setup(host::error_text(&error)))
    }

    fn start(folders: Folders, limits: Limits, seed: u64) -> mlua::Result<Self> {
        let guard = Guard::new(limits.memory, Arc::default());
        let log = Arc::new(Mutex::new(Log::default()));
        let rng = Arc::new(Mutex::new(Rng::named(seed, "lua math.random")));
        // the prelude counts some of its own work already
        guard.start(limits.load);
        let (lua, kit) = sandbox(&guard, &log, &rng, limits.memory)?;
        let slot = lua.create_table()?;
        let names = lua.create_sequence_from(api::operation_names())?;
        // in Lua the functions which ask by a request have two lists: their names, and where the function of the script stands
        let (functions, places): (Vec<_>, Vec<_>) = api::function_names().unzip();
        let functions = lua.create_sequence_from(functions)?;
        let places = lua.create_sequence_from(places)?;
        let prelude = lua.load(include_str!("scenery.lua")).set_name("=eu07");
        let (call_handler, switch_off) = prelude.call((&kit, slot.clone(), names, functions, places))?;
        guard.install(&lua)?;
        Ok(Self {
            run: kit.raw_get("run")?,
            power: kit.raw_get("power")?,
            lua,
            slot,
            call_handler,
            switch_off,
            api: Api::new(guard.clone(), log.clone(), seed),
            guard,
            log,
            rng,
            folders,
            limits,
            seed,
            journal: Journal::new(limits.journal),
            step_began: Instant::now(),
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
        // a script which isn't Lua isn't a call: it leaves nothing behind
        self.guard.start(self.limits.load);
        let chunk = compile(&self.lua, &self.power, name, source)?;
        let work = Work::Script {
            name: name.to_owned(),
            source: self.journal.source(source),
        };
        self.record(name, work, Some(chunk), world)
    }

    /// A step of the simulation begins: what its events take together counts from here, against [`Limits::step`].
    pub fn begin_step(&mut self) {
        self.guard.begin_step();
        self.step_began = Instant::now();
    }

    /// Whether the events took all they may in this step. To be asked after each: those left are for the next one
    /// ([`ScriptEvents::put_off`](crate::ScriptEvents::put_off)). At least one runs in a step so, however long it takes.
    pub fn is_step_over(&self) -> bool {
        let most = self.limits.step;
        self.guard.spent() >= most.instructions || self.step_began.elapsed() >= most.time
    }

    /// Calls the function of an event which came out of the queue. A function which is stopped at a limit isn't called
    /// again: the event does nothing from then on.
    pub fn call_handler(&mut self, call: HandlerCall, world: &mut dyn World) -> Result<(), ScriptError> {
        let name = match call.by {
            Cause::Event(event) => format!("event {}", world.event_name(event).as_deref().unwrap_or("?")),
            Cause::Launcher(launcher) => format!("launcher {}", launcher.0),
        };
        self.guard.start(self.limits.event);
        self.record(&name, Work::Handler(call), None, world)
            .map_err(|error| match error {
                ScriptError::Failed(text) => ScriptError::Failed(format!("{name}: {text}")),
                other => other,
            })
    }

    /// Does the work with every answer of the world noted. The guard has been started; `chunk` is the script to run.
    fn record(
        &mut self,
        name: &str,
        work: Work,
        chunk: Option<Function>,
        world: &mut dyn World,
    ) -> Result<(), ScriptError> {
        let folders = std::mem::take(&mut self.folders);
        let mut journal = std::mem::replace(&mut self.journal, Journal::new(0));
        let mut recorder = Recorder::new(world, &folders, &mut journal);
        let result = self.enter(&work, chunk, &mut recorder);
        let stop = self.guard.stop();
        self.clean_up(&work);
        recorder.end(work, stop);
        (self.folders, self.journal) = (folders, journal);
        if let Some(stop) = stop {
            return Err(ScriptError::Stopped {
                script: name.to_owned(),
                reason: stop.reason,
            });
        }
        match result {
            Ok(None) => Ok(()),
            Ok(Some(text)) => Err(ScriptError::Failed(host::decode(&text.as_bytes()))),
            Err(error) => Err(ScriptError::Failed(host::error_text(&error))),
        }
    }

    /// After a call which was stopped.
    fn clean_up(&mut self, work: &Work) {
        if self.guard.stop().is_none() {
            return;
        }
        // what the call left behind, a heap run over the limit
        let _ = self.lua.gc_collect();
        if let Work::Handler(call) = work {
            // the budget of the call is spent, so in one of its own
            self.guard.start(self.limits.event);
            let _ = self.switch_off.call::<()>(call.handler.0);
        }
    }

    /// Bytes the scripts take now, garbage included.
    pub fn used_memory(&self) -> usize {
        self.lua.used_memory()
    }

    /// Bytes of what is kept of the past for [`Self::save`].
    pub fn journal_size(&self) -> usize {
        self.journal.size()
    }

    /// All the scripts are and hold, for a saved game or for another machine. The simulation saves its side by itself: the
    /// events the scripts made, with the numbers of their handlers, and the queue ([`crate::ScriptEvents`] does).
    pub fn save(&self) -> Result<Vec<u8>, SaveError> {
        self.journal.save(self.seed, self.print())
    }

    /// The scripts as they were when they were saved, from then on the same. They do all they did once more, with the
    /// answers they got then: this takes as long as they ran, up to [`Limits::restore`]. The simulation isn't asked, and no file
    /// is read or written.
    pub fn restore(folders: Folders, limits: Limits, saved: &[u8]) -> Result<Self, RestoreError> {
        let deadline = Instant::now() + limits.restore;
        let saved = Saved::read(saved)?;
        let print = saved.print;
        let mut scripts =
            Self::new(folders, limits, saved.seed).map_err(|error| RestoreError::Setup(error.to_string()))?;
        let (calls, order, journal) = saved.calls(limits.journal)?;
        for number in order {
            let Some(call) = calls.get(number as usize) else {
                return Err(RestoreError::Broken);
            };
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(RestoreError::TooSlow);
            }
            let instructions = match &call.work {
                Work::Script { .. } => limits.load.instructions,
                Work::Handler(_) => limits.event.instructions,
            };
            let budget = Budget {
                instructions,
                time: left,
            };
            scripts.guard.start_replay(budget, call.stop);
            let chunk = match &call.work {
                Work::Handler(_) => None,
                Work::Script { name, source } => {
                    let source = journal::source(&journal, *source).ok_or(RestoreError::Broken)?;
                    let chunk = compile(&scripts.lua, &scripts.power, name, &source);
                    Some(chunk.map_err(|_| RestoreError::Broken)?)
                }
            };
            let mut replay = Replay::new(call, &journal);
            // an error of a script is a part of what it did
            let _ = scripts.enter(&call.work, chunk, &mut replay);
            if scripts.guard.stop() != call.stop {
                return Err(match scripts.guard.stopped() {
                    Some(StopReason::Time) => RestoreError::TooSlow,
                    _ => RestoreError::Diverged,
                });
            }
            if !replay.is_same() {
                return Err(RestoreError::Diverged);
            }
            scripts.clean_up(&call.work);
            scripts.take_log();
        }
        if scripts.print() != print {
            return Err(RestoreError::Diverged);
        }
        scripts.journal = journal;
        Ok(scripts)
    }

    fn print(&self) -> Print {
        // the generators show where they are by what they would give next
        let next = |rng: &Rng| rng.clone().next_u64();
        let rng = self.rng.lock().unwrap_or_else(PoisonError::into_inner);
        Print {
            asked: self.guard.asked(),
            random: [next(&self.api.rng), next(&rng)],
            handlers: self.api.handlers,
        }
    }

    /// A call into Lua, with the world within reach. The functions called are of the prelude: they give the text of the error
    /// of the script, if there was one.
    fn enter(
        &mut self,
        work: &Work,
        chunk: Option<Function>,
        outside: &mut dyn Outside,
    ) -> mlua::Result<Option<mlua::LuaString>> {
        self.log().in_call = 0;
        match (work, chunk) {
            (Work::Handler(call), _) => {
                let (event, activator) = Api::handler_arguments(call);
                let function = self.call_handler.clone();
                self.with_world(outside, &function, (call.handler.0, event, activator))
            }
            (Work::Script { .. }, chunk) => {
                let function = self.run.clone();
                self.with_world(outside, &function, chunk)
            }
        }
    }

    fn with_world(
        &mut self,
        outside: &mut dyn Outside,
        function: &Function,
        arguments: impl IntoLuaMulti,
    ) -> mlua::Result<Option<mlua::LuaString>> {
        let (slot, api) = (&self.slot, &mut self.api);
        self.lua.scope(|scope| {
            let reach = scope.create_function_mut(|lua, mut arguments: MultiValue| {
                let number = match arguments.pop_front() {
                    Some(Value::Integer(number)) => usize::try_from(number).unwrap_or(0),
                    Some(Value::Number(number)) => number as usize,
                    _ => 0,
                };
                collector_off(lua, || api.call(lua, outside, number, arguments))
            })?;
            slot.raw_set("world", reach)?;
            let result = function.call::<Option<mlua::LuaString>>(arguments);
            slot.raw_set("world", Value::Nil)?;
            result
        })
    }
}
