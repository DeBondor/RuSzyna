// SPDX-License-Identifier: MPL-2.0
//! The game.

use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    rsz_app::shell::start::run(rsz_app::shell::args::Args::parse())
}
