// SPDX-License-Identifier: MPL-2.0
//! The game which lets others in tells the launcher its code and its link, and the launcher shows them.

use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::store::{read_json, write_json};
use crate::text::Result;

const FILE: &str = "session.json";

/// How to get into the session of the game which runs here.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Announcement {
    /// The process of the game.
    pub process: u32,
    /// The code to read aloud, if the directory of the codes knows it.
    pub code: Option<String>,
    /// The `ruszyna://` link.
    pub link: String,
}

/// Neither codes nor addresses belong in a log.
impl std::fmt::Debug for Announcement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Announcement")
            .field("process", &self.process)
            .finish_non_exhaustive()
    }
}

/// Called by the game once its session is open, and again when the ways into it change.
pub fn announce(logs: &UserDir, announcement: &Announcement) -> Result<()> {
    write_json(logs, FILE, announcement)
}

/// What the game with this process has told. One of a game which crashed long ago doesn't count.
pub fn announcement(logs: &UserDir, process: u32) -> Option<Announcement> {
    read_json::<Announcement>(logs, FILE)
        .ok()
        .flatten()
        .filter(|one| one.process == process)
}

/// Called by the game at the end of the session, and by the launcher after the end of the game.
pub fn withdraw(logs: &UserDir) {
    if logs.exists(FILE) {
        let _ = logs.remove_file(FILE);
    }
}
