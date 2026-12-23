// SPDX-License-Identifier: MPL-2.0
//! The process which runs the Python screens. The game starts it (`rsz_pyhost::Screens`); it does nothing when
//! started by hand.
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(rsz_pyhost::host::run());
}
