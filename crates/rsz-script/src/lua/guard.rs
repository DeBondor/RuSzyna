// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luaprogram.cpp
//! What stops a script: its instructions, its time and its memory.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, VmState};

/// How many instructions of Lua pass between two looks at the limits.
pub const HOOK_INTERVAL: u32 = 1000;

/// How much one call into the scripts may take: the load of a script, or a run of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    /// Instructions of Lua. The functions which take long on large data count as many as fit the size.
    pub instructions: u64,
    /// Time by the clock, for what the count doesn't see. A slow computer should reach the count first.
    pub time: Duration,
}

/// Which limit a script was stopped at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StopReason {
    #[error("instruction limit exceeded")]
    Instructions,
    #[error("time limit exceeded")]
    Time,
    #[error("memory limit exceeded")]
    Memory,
}

#[derive(Debug)]
struct State {
    left: u64,
    deadline: Instant,
    stopped: Option<StopReason>,
    memory: usize,
    /// What the scripts hold when they are looked at next with a full collection.
    collect_at: usize,
}

/// Does work of Rust which was called from a script, without a step of the collector on the way.
///
/// The collector calls the finalizers of the library's own objects. When the script is so many calls deep that Lua takes
/// no more, that raises an error, and the library calls some functions of Lua where an error jumps over the frames of
/// Rust: what they hold is never given back. The step is made up for once Lua runs again, where the error is one of the
/// script.
pub fn collector_off<T>(lua: &Lua, work: impl FnOnce() -> T) -> T {
    lua.gc_stop();
    let result = work();
    lua.gc_restart();
    result
}

/// Shared by the hook, the functions which charge for their work, and the owner of the scripts.
#[derive(Clone, Debug)]
pub struct Guard(Arc<Mutex<State>>);

impl Guard {
    pub fn new(memory: usize) -> Self {
        Self(Arc::new(Mutex::new(State {
            left: 0,
            deadline: Instant::now(),
            stopped: None,
            memory,
            collect_at: memory,
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a call.
    pub fn start(&self, budget: Budget) {
        let mut state = self.state();
        state.left = budget.instructions;
        state.deadline = Instant::now() + budget.time;
        state.stopped = None;
    }

    /// Why the call in progress is being stopped, if it is.
    pub fn stopped(&self) -> Option<StopReason> {
        self.state().stopped
    }

    /// Counts instructions, and looks at the clock. Once a call is stopped it stays so until the next one starts.
    pub fn charge(&self, instructions: u64) -> Option<StopReason> {
        let mut state = self.state();
        if state.stopped.is_none() {
            if state.left < instructions {
                state.stopped = Some(StopReason::Instructions);
            } else if Instant::now() > state.deadline {
                state.stopped = Some(StopReason::Time);
            } else {
                state.left -= instructions;
            }
        }
        state.stopped
    }

    /// Whether the scripts hold more than they may once the garbage is gone. Looked at with a full collection when they
    /// made a quarter of the limit since the last one, so that scripts near the limit aren't collected over and over.
    fn check_memory(&self, lua: &Lua) -> Option<StopReason> {
        let (limit, collect_at) = {
            let state = self.state();
            (state.memory, state.collect_at)
        };
        if lua.used_memory() <= collect_at {
            return None;
        }
        // an error here is a finalizer's, and only the host has any
        let _ = collector_off(lua, || lua.gc_collect());
        let held = lua.used_memory();
        let mut state = self.state();
        state.collect_at = limit.max(held + limit / 4);
        if held > limit {
            state.stopped = Some(StopReason::Memory);
        }
        state.stopped
    }

    /// Has the state call the guard as its scripts run. The hook goes on raising the error once a call is stopped; the
    /// prelude has `pcall` and its like raise it again, so that it comes out of every level of the script.
    ///
    /// Lua refuses what would take the state over twice the limit as it is asked for; what the scripts hold with the
    /// garbage between the collections stays below.
    pub fn install(&self, lua: &Lua) -> mlua::Result<()> {
        lua.set_memory_limit(self.state().memory.saturating_mul(2))?;
        let guard = self.clone();
        lua.set_global_hook(
            HookTriggers::new().every_nth_instruction(HOOK_INTERVAL),
            move |lua, _| {
                let stopped = guard
                    .charge(u64::from(HOOK_INTERVAL))
                    .or_else(|| guard.check_memory(lua));
                match stopped {
                    Some(reason) => Err(mlua::Error::external(reason)),
                    None => Ok(VmState::Continue),
                }
            },
        )
    }
}
