// SPDX-License-Identifier: MPL-2.0
//! Where Steam is on this computer.

use std::path::PathBuf;

/// A Steam which runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Steam {
    /// Its process. Another one is another Steam, to which nothing was said yet.
    pub process: u32,
    /// The library with which games speak to it.
    pub library: PathBuf,
}

/// The Steam of the player, if it runs.
#[cfg(windows)]
pub fn running() -> Option<Steam> {
    let key = windows_registry::CURRENT_USER
        .open(r"Software\Valve\Steam\ActiveProcess")
        .ok()?;
    // it is 0 once Steam was closed
    let process = key.get_u32("pid").ok().filter(|process| *process != 0)?;
    let library = PathBuf::from(key.get_string("SteamClientDll64").ok()?);
    (library.is_absolute() && library.is_file()).then_some(Steam { process, library })
}

/// The Steam of the player, if it runs.
#[cfg(target_os = "linux")]
pub fn running() -> Option<Steam> {
    let folder = PathBuf::from(std::env::var_os("HOME")?).join(".steam");
    let process: u32 = std::fs::read_to_string(folder.join("steam.pid"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let library = folder.join("sdk64/steamclient.so");
    let is_there = PathBuf::from(format!("/proc/{process}")).is_dir();
    (is_there && library.is_file()).then_some(Steam { process, library })
}

/// The Steam of the player, if it runs. Not looked for on this system.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn running() -> Option<Steam> {
    None
}
