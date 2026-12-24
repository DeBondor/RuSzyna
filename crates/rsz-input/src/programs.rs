// SPDX-License-Identifier: MPL-2.0
//! Whether other programs on this computer may read the state of the game and send commands. The door itself is in the application.

/// The port when the player chose no other.
pub const PROGRAMS_PORT: u16 = 40_755;

/// The settings of the interface for other programs. The word they have to know is kept apart from the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProgramSettings {
    /// Whether they are let in. Off until the player allows it.
    pub enabled: bool,
    /// The port on this computer.
    pub port: u16,
}

impl Default for ProgramSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: PROGRAMS_PORT,
        }
    }
}
