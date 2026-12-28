// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/luaprogram.cpp
//! What stops a script: its instructions, its time and its memory.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, VmState};
use serde::{Deserialize, Serialize};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum StopReason {
    /// Too many instructions.
    #[error("instruction limit exceeded")]
    Instructions,
    /// Too long by the clock.
    #[error("time limit exceeded")]
    Time,
    /// Too much memory held.
    #[error("memory limit exceeded")]
    Memory,
    /// Whoever runs the script doesn't want it any more.
    #[error("called off")]
    CalledOff,
}

/// Where a call was stopped. The script is asked at the same places whenever it does the same, so that a replay can be stopped
/// at the very same one, whatever the clock says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    /// Why.
    pub reason: StopReason,
    /// How many times it was asked in the call.
    pub at: u64,
}

#[derive(Debug)]
struct State {
    left: u64,
    /// The instructions of all calls since the step of the simulation began.
    spent: u64,
    deadline: Instant,
    stopped: Option<Stop>,
    /// How many times the call was asked, and all calls.
    asked: u64,
    asked_before: u64,
    /// A replay: where the call was stopped then, and no clock and no memory of our own.
    replay: Option<Option<Stop>>,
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
pub struct Guard {
    state: Arc<Mutex<State>>,
    memory: usize,
    /// Bytes of the objects which keep their data outside of Lua.
    objects: Arc<AtomicUsize>,
    called_off: Arc<AtomicBool>,
}

/// Bytes an object holds outside of Lua, counted for as long as it is there.
#[derive(Debug)]
pub struct Held {
    objects: Arc<AtomicUsize>,
    bytes: usize,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.objects.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

impl Guard {
    /// Nothing runs yet; the scripts may hold so many bytes. Whoever runs them sets `called_off` to have the call in progress and
    /// all later ones stopped.
    pub fn new(memory: usize, called_off: Arc<AtomicBool>) -> Self {
        Self {
            state: Arc::new(Mutex::new(State {
                left: 0,
                spent: 0,
                deadline: Instant::now(),
                stopped: None,
                asked: 0,
                asked_before: 0,
                replay: None,
                collect_at: memory,
            })),
            memory,
            objects: Arc::default(),
            called_off,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a call.
    pub fn start(&self, budget: Budget) {
        let mut state = self.state();
        state.left = budget.instructions;
        state.deadline = Instant::now() + budget.time;
        state.stopped = None;
        state.asked_before += std::mem::take(&mut state.asked);
        state.replay = None;
    }

    /// Starts a call which was made before, and was stopped there, or wasn't.
    pub fn start_replay(&self, budget: Budget, stop: Option<Stop>) {
        self.start(budget);
        self.state().replay = Some(stop);
    }

    /// Counts from here what the calls of a step of the simulation take together.
    pub fn begin_step(&self) {
        self.state().spent = 0;
    }

    /// The instructions of all calls since [`Self::begin_step`].
    pub fn spent(&self) -> u64 {
        self.state().spent
    }

    /// Bytes the objects outside of Lua hold.
    pub fn objects(&self) -> usize {
        self.objects.load(Ordering::Relaxed)
    }

    /// Why the call in progress is being stopped, if it is.
    pub fn stopped(&self) -> Option<StopReason> {
        self.state().stopped.map(|stop| stop.reason)
    }

    /// The same, with the place.
    pub fn stop(&self) -> Option<Stop> {
        self.state().stopped
    }

    /// How many times the scripts were asked in all their calls: two runs which did the same have the same number.
    pub fn asked(&self) -> u64 {
        let state = self.state();
        state.asked_before + state.asked
    }

    /// Counts instructions, and looks at the clock. Once a call is stopped it stays so until the next one starts.
    pub fn charge(&self, instructions: u64) -> Option<StopReason> {
        let mut state = self.state();
        if state.stopped.is_none() {
            state.asked += 1;
            let at = state.asked;
            let reason = if let Some(Some(stop)) = state.replay {
                (stop.at <= at).then_some(stop.reason)
            } else if state.left < instructions {
                Some(StopReason::Instructions)
            } else if Instant::now() > state.deadline {
                Some(StopReason::Time)
            } else if self.called_off.load(Ordering::Relaxed) {
                Some(StopReason::CalledOff)
            } else {
                None
            };
            match reason {
                Some(reason) => state.stopped = Some(Stop { reason, at }),
                None => {
                    state.left = state.left.saturating_sub(instructions);
                    state.spent = state.spent.saturating_add(instructions);
                }
            }
        }
        state.stopped.map(|stop| stop.reason)
    }

    /// Bytes the scripts hold, garbage included.
    pub fn used(&self, lua: &Lua) -> usize {
        lua.used_memory() + self.objects.load(Ordering::Relaxed)
    }

    /// Whether the scripts would hold more than they may with so much more, once the garbage is gone. Looked at with a full
    /// collection when they made a quarter of the limit since the last one, so that scripts near the limit aren't collected
    /// over and over.
    fn is_over(&self, lua: &Lua, more: usize) -> bool {
        let collect_at = self.state().collect_at;
        if self.used(lua).saturating_add(more) <= collect_at {
            return false;
        }
        // an error here is a finalizer's, and only the host has any
        let _ = collector_off(lua, || lua.gc_collect());
        let held = self.used(lua);
        self.state().collect_at = self.memory.max(held + self.memory / 4);
        self.limit_heap(lua);
        held.saturating_add(more) > self.memory
    }

    /// Lua refuses what would take the scripts over twice the limit as it is asked for; what they hold with the garbage
    /// between the collections stays below.
    fn limit_heap(&self, lua: &Lua) {
        let objects = self.objects.load(Ordering::Relaxed);
        // never 0, which is no limit at all
        let heap = self.memory.saturating_mul(2).saturating_sub(objects).max(1);
        let _ = lua.set_memory_limit(heap);
    }

    /// Makes room for an object which holds so many bytes outside of Lua, or says why there is none.
    pub fn hold(&self, lua: &Lua, bytes: usize) -> Result<Held, String> {
        if self.is_over(lua, bytes) {
            return Err(format!("memory limit exceeded ({} MB)", self.memory >> 20));
        }
        self.objects.fetch_add(bytes, Ordering::Relaxed);
        self.limit_heap(lua);
        Ok(Held {
            objects: self.objects.clone(),
            bytes,
        })
    }

    fn check_memory(&self, lua: &Lua) -> Option<StopReason> {
        if !self.is_over(lua, 0) {
            return None;
        }
        let mut state = self.state();
        // in a replay the limit was looked at then
        if state.replay.is_none() {
            state.stopped = Some(Stop {
                reason: StopReason::Memory,
                at: state.asked,
            });
        }
        state.stopped.map(|stop| stop.reason)
    }

    /// Has the state call the guard as its scripts run. The hook goes on raising the error once a call is stopped; the
    /// prelude has `pcall` and its like raise it again, so that it comes out of every level of the script.
    pub fn install(&self, lua: &Lua) -> mlua::Result<()> {
        self.limit_heap(lua);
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
