// SPDX-License-Identifier: MPL-2.0
//! What the operating system does for us: a process without rights, its limits, and memory shared with it.
//!
//! This is the one place, beside the calls into Python (`host::python`), where the crate needs `unsafe`: a sandbox is
//! made of calls to the system, and shared memory is a pointer.
#![allow(unsafe_code)]
// there nothing is ever started, so little of this is used
#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;
#[cfg(not(any(windows, target_os = "linux")))]
mod other;
#[cfg(not(any(windows, target_os = "linux")))]
use other as platform;

mod shared;

// the parts of the sandbox of Linux which can be tried out anywhere
#[cfg(all(test, not(target_os = "linux")))]
#[path = "linux/account.rs"]
mod linux_account;
#[cfg(all(test, not(target_os = "linux")))]
#[path = "linux/filter.rs"]
mod linux_filter;

pub(crate) use platform::{Process, inherit, open_to_sandbox, seal, seal_for_good, start};
pub(crate) use shared::SharedMemory;

/// Why there is no process without rights. Nothing is ever started with rights instead.
#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
    /// A call to the system failed.
    #[error("{step}: {error}")]
    System {
        /// What was being done.
        step: &'static str,
        /// What the system said.
        error: io::Error,
    },
    /// The system has nothing to build a sandbox of.
    #[error("there is no sandbox for this system: {0}")]
    Unsupported(&'static str),
    /// The process runs, but not as confined as asked for.
    #[error("the process isn't confined: {0}")]
    Leaky(String),
}

impl SandboxError {
    fn last(step: &'static str) -> Self {
        Self::System {
            step,
            error: io::Error::last_os_error(),
        }
    }

    fn system(step: &'static str, error: io::Error) -> Self {
        Self::System { step, error }
    }
}

/// What the system holds a process to.
#[derive(Clone, Copy, Debug)]
// Linux can't hold a process to a share of the processor, and other systems start none
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct ProcessLimits {
    /// Bytes of memory of its own.
    pub memory: u64,
    /// Processor time it may use altogether, until [`Process::allow_time`] gives it more.
    pub time: Duration,
    /// Processor time it may use of every second of all processors, in thousandths of one of them.
    pub processor: u32,
}

/// A process which runs without rights, with what connects us to it.
pub(crate) struct Started {
    /// Orders go here.
    pub input: File,
    /// Reports come from here.
    pub output: File,
    /// The pictures.
    pub pictures: SharedMemory,
    pub process: Process,
}

/// What a process has used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// Its own memory now, bytes.
    pub memory: u64,
    /// The most memory of its own it has had, bytes.
    pub memory_peak: u64,
    /// Processor time, all threads.
    pub time: Duration,
}

/// What the process finds when it starts.
pub(crate) struct Inherited {
    pub input: File,
    pub output: File,
    pub pictures: SharedMemory,
}

/// A place the process must not be able to read, though the player can: it tries at the start.
pub(crate) type Canary<'a> = &'a Path;
