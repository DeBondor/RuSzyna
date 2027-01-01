// SPDX-License-Identifier: MPL-2.0
//! The game: its window and its loop, the loading of a scenery, what of it is drawn and heard, the player on foot, the cameras and the
//! interface.
//!
//! [`world`] is the line between all of this and what runs behind it. Read its documentation first to put a simulation there.
#![warn(missing_docs)]

pub mod apart;
pub mod camera;
pub mod clipboard;
pub mod content;
pub mod devices;
pub mod discord;
pub mod displays;
pub mod fireworks;
pub mod game;
pub mod lesson;
pub mod live;
pub mod loader;
pub mod pace;
pub mod phone;
pub mod play;
pub mod portrait;
pub mod screens;
pub mod session;
pub mod settings;
pub mod shell;
pub mod sound;
pub mod stage;
pub mod text;
pub mod ui;
pub mod world;
pub mod xr;
