// SPDX-License-Identifier: MPL-2.0
//! RuSzyna as it is installed in the invented world: a package of one small file. The registry and the menu of the system aren't touched.

use std::path::{Path, PathBuf};

use rsz_launcher_core::program::{Places, Program};
use rsz_launcher_core::text::Result;

use super::say;

/// Where things are installed there.
pub fn places(home: &Path) -> Places {
    Places {
        folder: Some(home.join("Programs").join("RuSzyna")),
        ..Places::default()
    }
}

/// Installs it, unless it is there already, and gives its folder.
pub fn installed(home: &Path) -> Result<PathBuf> {
    let folder = home.join("Programs").join("RuSzyna");
    if folder.is_dir() {
        return Ok(folder);
    }
    let package = home.join("package");
    write(&package).map_err(|error| say("Nie można zapisać paczki na niby.", &error.to_string()))?;
    Program::at(&package, places(home)).install(None, None, false, &mut |_, _, _| true)?;
    Ok(folder)
}

fn write(package: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(package)?;
    std::fs::write(package.join("CZYTAJ.txt"), "abc")?;
    let list = serde_json::json!({
        "schema": "ruszyna.package/1", "version": "0.1.0", "commit": "8aa919600000",
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "files": [{"path": "CZYTAJ.txt", "bytes": 3,
            "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}],
    });
    std::fs::write(package.join("package.json"), list.to_string())
}
