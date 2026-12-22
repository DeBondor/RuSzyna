// SPDX-License-Identifier: MPL-2.0
//! `content-generator [folder]` writes Testowo into a folder, `../testowo` when none is given.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let folder = std::env::args_os().nth(1).map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../testowo"),
        PathBuf::from,
    );
    match content_generator::write_to(&folder) {
        Ok((files, bytes)) => {
            println!("{files} files, {bytes} bytes in {}", folder.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}: {e}", folder.display());
            ExitCode::FAILURE
        }
    }
}
