// SPDX-License-Identifier: MPL-2.0

//! The Python screens of cabs and signs, run in a process of their own without rights.
//!
//! The game uses [`Screens`]; the program `rsz-pyhost`, which it starts, is the other side and runs the scripts.
#![warn(missing_docs)]

pub mod content;
#[doc(hidden)]
pub mod host;
mod kept;
pub mod led;
mod pictures;
mod protocol;
mod runtime;
mod screens;
pub mod signs;
pub mod state;
mod sys;
mod values;

pub use content::Content;
pub use kept::KeptFiles;
pub use pictures::Picture;
pub use runtime::{Interpreter, InterpreterError};
pub use screens::{
    Cause, Darkness, HostState, HostStatus, Language, Limits, LogLine, Refresh, ScreenCommand, ScreenId, ScreenRequest,
    ScreenState, Screens, Settings, Timing,
};
pub use sys::{SandboxError, Usage};
pub use values::{Value, Values};

#[cfg(test)]
mod tests {
    /// An empty folder beside the program of the tests, so on the disk of the build.
    pub(crate) fn folder() -> tempfile::TempDir {
        let program = std::env::current_exe().unwrap();
        tempfile::tempdir_in(program.parent().unwrap()).unwrap()
    }
}
