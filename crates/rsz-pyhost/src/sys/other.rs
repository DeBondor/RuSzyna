// SPDX-License-Identifier: MPL-2.0
//! A system without a sandbox we know: the screens stay dark, and say why.

use std::alloc::{Layout, dealloc};
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::ptr::NonNull;
use std::time::Duration;

use super::{Canary, Inherited, ProcessLimits, SandboxError, SharedMemory, Started, Usage};

const NONE: SandboxError = SandboxError::Unsupported("scripts are only run on Windows and Linux");
/// What a mapping begins at a multiple of.
const PAGE: usize = 4096;

/// There is never one.
pub(crate) enum Process {}

impl Process {
    pub fn end(&self) {
        match *self {}
    }

    pub fn allow_time(&self, _more: Duration, _used: Usage) -> Result<(), SandboxError> {
        match *self {}
    }

    pub fn usage(&self) -> Usage {
        match *self {}
    }

    pub fn ending(&self, _wait: Duration) -> Option<String> {
        match *self {}
    }
}

pub(crate) fn start(
    _program: &Path,
    _arguments: &[&OsStr],
    _limits: ProcessLimits,
    _pictures: usize,
) -> Result<Started, SandboxError> {
    Err(NONE)
}

pub(crate) fn open_to_sandbox(_folder: &Path) -> Result<(), SandboxError> {
    Err(NONE)
}

pub(crate) fn inherit(_arguments: &mut dyn Iterator<Item = String>) -> Result<Inherited, SandboxError> {
    Err(NONE)
}

pub(crate) fn seal(_runtime: &Path) -> Result<(), SandboxError> {
    Err(NONE)
}

pub(crate) fn seal_for_good(_canary: Canary) -> Result<(), SandboxError> {
    Err(NONE)
}

pub(super) fn unmap(base: NonNull<u8>, size: usize) {
    if let Ok(layout) = Layout::from_size_align(size, PAGE) {
        // SAFETY: only `private` makes such memory here, with this layout, and its owner is being dropped.
        unsafe { dealloc(base.as_ptr(), layout) };
    }
}

impl SharedMemory {
    /// Memory no other process has.
    #[cfg(test)]
    pub(crate) fn private(size: usize) -> Result<Self, SandboxError> {
        let layout = Layout::from_size_align(size.max(1), PAGE);
        let layout = layout.map_err(|error| SandboxError::system("memory", io::Error::other(error)))?;
        // SAFETY: a layout which isn't empty.
        let base = NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) });
        let base = base.ok_or_else(|| SandboxError::system("memory", io::ErrorKind::OutOfMemory.into()))?;
        // SAFETY: just made, of that size, for this owner only.
        Ok(unsafe { Self::from_mapping(base, layout.size()) })
    }

    /// Makes sure that there is memory behind a place.
    pub(crate) fn provide(&self, offset: usize, size: usize) -> io::Result<()> {
        if self.holds(offset, size) {
            Ok(())
        } else {
            Err(io::ErrorKind::InvalidInput.into())
        }
    }
}
