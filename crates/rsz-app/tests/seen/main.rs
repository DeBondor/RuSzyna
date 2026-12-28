// SPDX-License-Identifier: MPL-2.0
//! What is really seen: the game does something, and the picture has to change where it happens. Whatever the simulation says of a lever,
//! a lamp or a door, only the pixels count here.
//!
//! Without a card the tests pass with a word. `RSZ_APP_PICTURES` names a folder which gets the pictures. For the vehicles of an installation:
//! `cargo test -p rsz-app --test seen -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`.

mod cab;
mod drive;
mod eye;
mod installation;
mod kept;
mod nose;
mod parts;
mod settings;
mod switches;
mod tail;
mod wipers;
mod world;
