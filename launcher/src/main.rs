// SPDX-License-Identifier: MPL-2.0
//! The launcher of RuSzyna. Everything is in the library beside it, where the tests can reach it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser as _;

fn main() {
    rsz_launcher::app::run(rsz_launcher::app::Cli::parse());
}
