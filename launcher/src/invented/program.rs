// SPDX-License-Identifier: MPL-2.0
//! RuSzyna as it is installed in the invented world: a package of one small file. The registry and the menu of the system aren't touched.

use std::path::{Path, PathBuf};

use rsz_launcher_core::program::{Places, Program};
use rsz_launcher_core::text::Result;
use rsz_launcher_core::updates::ReleaseSource;
use sha2::{Digest as _, Sha256};

use super::{say, zip};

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

/// A folder in the place of GitHub.
pub fn releases(home: &Path) -> ReleaseSource {
    let folder = home.join("releases");
    ReleaseSource {
        list: folder.join("list.json").display().to_string(),
        files: folder.display().to_string(),
    }
}

/// Publishes a version there, as the only one.
pub fn publish(home: &Path, version: &str) -> Result<()> {
    write_release(&home.join("releases"), version)
        .map_err(|error| say("Nie można zapisać wydania na niby.", &error.to_string()).into())
}

fn write_release(releases: &Path, version: &str) -> std::io::Result<()> {
    let (system, processor) = (std::env::consts::OS, std::env::consts::ARCH);
    let name = format!("ruszyna-{version}-{system}-{processor}.zip");
    let list = manifest(version);
    let package = zip(&[
        ("ruszyna/package.json", list.as_bytes()),
        ("ruszyna/CZYTAJ.txt", TEXT.as_bytes()),
    ]);
    let sum: String = Sha256::digest(&package)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let folder = releases.join(format!("v{version}"));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join(&name), &package)?;
    let list = serde_json::json!([{
        "tag_name": format!("v{version}"), "draft": false, "prerelease": true,
        "assets": [{"name": name, "size": package.len(), "digest": format!("sha256:{sum}")}],
    }]);
    std::fs::write(releases.join("list.json"), list.to_string())
}

/// What is in the one file of a package.
const TEXT: &str = "abc";

fn write(package: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(package)?;
    std::fs::write(package.join("CZYTAJ.txt"), TEXT)?;
    std::fs::write(package.join("package.json"), manifest("0.1.0"))
}

fn manifest(version: &str) -> String {
    let list = serde_json::json!({
        "schema": "ruszyna.package/1", "version": version, "commit": "8aa919600000",
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "files": [{"path": "CZYTAJ.txt", "bytes": TEXT.len(),
            "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}],
    });
    list.to_string()
}
