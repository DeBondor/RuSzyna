// SPDX-License-Identifier: MPL-2.0
//! Where the unit tests find the sources of the original, for the definitions of its own tests and the ones it proposes.

use std::path::PathBuf;

/// The folder of `RSZ_CPP_DIR`. Without it a test which needs them says that it tested nothing.
pub(crate) fn sources() -> Option<PathBuf> {
    let folder = std::env::var_os("RSZ_CPP_DIR").map(PathBuf::from);
    let folder = folder.filter(|folder| folder.is_dir());
    if folder.is_none() {
        eprintln!("SKIPPED: RSZ_CPP_DIR isn't set, or is no folder: this test did nothing");
    }
    folder
}
