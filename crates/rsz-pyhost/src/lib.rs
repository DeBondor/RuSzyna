// SPDX-License-Identifier: MPL-2.0

//! The Python screens of cabs and signs, run in a process of their own without rights.
//!
//! The game uses [`Screens`]; the program `rsz-pyhost`, which it starts, is the other side and runs the scripts.
//!
//! ```no_run
//! use std::{sync::Arc, time::{Duration, Instant}};
//! use rsz_pyhost::{KeptFiles, Refresh, ScreenRequest, Screens, Settings, Values, state::CabState};
//!
//! # fn game(vfs: rsz_vfs::Vfs, user: rsz_vfs::UserDir, installation: &str, cache: &str) {
//! let screens = Screens::new(Settings::new(installation, cache), Arc::new(vfs), KeptFiles::in_folder(user));
//! let id = screens.add(ScreenRequest {
//!     script: "scripts/rozklad_ente".to_owned(),
//!     parameters: Values::default(),               // `parameters:` of the .mmd
//!     owner: "en57-1001".to_owned(),               // the vehicle; its screens stay in one process
//!     refresh: Refresh::Every(Duration::from_millis(200)),
//!     priority: 1.0,                               // the part of the view it takes; 0: it isn't drawn
//! });
//!
//! // in every frame; nothing here waits
//! let now = Instant::now();
//! let due = screens.due(now);
//! if !due.is_empty() {
//!     let values = Arc::new(CabState::default().values());
//!     due.into_iter().for_each(|id| screens.submit(id, Arc::clone(&values), now));
//! }
//! for (id, picture) in screens.take_pictures() {
//!     let mut staging = vec![0; picture.size()];   // the memory of the graphics card
//!     picture.copy_into(&mut staging, picture.width() as usize * 4);
//! }
//! screens.touch(id, [0.4, 0.7]);
//! for command in screens.take_commands() {}        // check them against a list of those a screen may give
//! for line in screens.take_log() {}
//! # }
//! ```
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
    Cause, Darkness, HostState, HostStatus, Language, Limits, LogLine, Refresh, ScreenCommand, ScreenId,
    ScreenRequest, ScreenState, Screens, Settings, Timing,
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
