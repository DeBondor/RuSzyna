// SPDX-License-Identifier: MPL-2.0
//! The launcher of RuSzyna. Everything is in the library beside it, where the tests can reach it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rsz_launcher::app::{FOR_DEVELOPMENT, read, run};

fn main() {
    let cli = read(std::env::args_os(), FOR_DEVELOPMENT).unwrap_or_else(|error| error.exit());
    run(cli);
}
