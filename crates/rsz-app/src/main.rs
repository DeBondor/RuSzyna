// SPDX-License-Identifier: MPL-2.0
//! The game.
// Windows opens a terminal beside every other program, and whoever closes it ends the game
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    rsz_app::shell::console::join();
    rsz_app::shell::start::run(rsz_app::shell::args::Args::parse_from(
        rsz_app::shell::args::classic(std::env::args_os()),
    ))
}
