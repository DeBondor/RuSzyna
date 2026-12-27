// SPDX-License-Identifier: MPL-2.0
//! What the friends of a player see in Discord, and the way from there into a session.
//!
//! Discord listens at a named pipe (a socket elsewhere) on the computer of the player. A program tells it there what its player does,
//! and is told when they click *Join* or when a friend asks to come. Nothing goes over the network from here, no account and no
//! password is asked for, and a computer without Discord is no fault: [`Discord`] looks for it again now and then.
//!
//! ```text
//!  the game or the launcher ── Discord::show(Activity) ──► thread ── frames of JSON ──► Discord
//!                           ◄── Discord::events() ────────        ◄───────────────────
//! ```
//!
//! - [`activity`] is what is shown, within the limits of Discord.
//! - [`client`] is the thread which holds the line, and says no more than Discord wants to hear.
//! - [`config`] is `content/discord.toml`: the number of our application there, the links and the pictures.
//! - [`frame`] is the form of the messages.
//! - [`presence`] is the line as the player wants it: with a switch, and with friends who may come or not.

pub mod activity;
pub mod client;
pub mod config;
pub mod frame;
mod pace;
pub mod presence;

pub use activity::{Activity, Button, Kind, Line, Party, Picture, Shown};
pub use client::{Discord, Event, Options, User};
pub use config::Config;
pub use presence::Presence;
