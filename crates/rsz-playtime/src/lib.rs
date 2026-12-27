// SPDX-License-Identifier: MPL-2.0
//! Steam counts the time in RuSzyna as time in the game whose content is played, shows its friends that it is played, and turns
//! *Play* into *Stop*.
//!
//! Steam takes a program for a game when it speaks to Steam under the number of that game, and as long as it runs. The library to
//! speak with is a part of Steam on the computer of the player, so nothing of Valve is delivered with RuSzyna. It is closed code, and
//! therefore it is loaded in a small process of its own: whatever happens there, the game goes on.
//!
//! ```text
//!  the game ── Hours::count ──► thread ── starts, and holds the standard input of ──► helper::run ── steamclient64.dll ──► Steam
//! ```
//!
//! - [`Hours`] is the side of the game: it waits for Steam, keeps the helper, and tells when the player pressed *Stop*.
//! - [`helper`] is what runs in the other process, until its standard input ends. That happens also when the game crashes.
//! - [`place`] is where Steam is on this computer, and whether it runs.

pub mod helper;
mod hours;
pub mod place;

pub use hours::{Hours, Plan};
