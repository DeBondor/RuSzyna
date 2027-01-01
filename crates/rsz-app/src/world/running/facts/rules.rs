// SPDX-License-Identifier: MPL-2.0
//! What was chosen of the difficulty. [`crate::session::rules`] makes the rules of the simulation of it.

use rsz_launcher_core::settings::Rules as Chosen;

/// The rules a world runs by, for the player to see.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RulesFacts {
    /// As the settings have them.
    pub chosen: Chosen,
    /// Somebody else chose them: the host of the session.
    pub locked: bool,
    /// The debug mode: the clock can be moved on by keys, trains are shifted and pushed, and nothing fails by chance.
    pub debug: bool,
}
