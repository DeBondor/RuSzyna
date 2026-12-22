// SPDX-License-Identifier: MPL-2.0
#![allow(dead_code, reason = "each test file uses a part")]
use std::fs;
use std::path::Path;
use std::sync::Arc;

use rsz_vfs::{Layer, LayerSource};

/// A folder in the target directory, removed afterwards.
pub fn scratch() -> tempfile::TempDir {
    tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap()
}

pub fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A layer of the given files, each with its own path as its content unless one is given after `=`.
pub fn layer(root: &Path, id: &str, files: &[&str]) -> Arc<Layer> {
    let folder = root.join(id);
    fs::create_dir_all(&folder).unwrap();
    for file in files {
        let (path, content) = file.split_once('=').unwrap_or((file, file));
        write(&folder, path, content);
    }
    let source = if id == "maszyna" {
        LayerSource::installation(folder)
    } else {
        LayerSource::addon(id, folder)
    };
    Arc::new(Layer::scan(source).unwrap())
}

/// A link to a folder. On Windows a junction, which needs no rights.
pub fn link(at: &Path, to: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    {
        // mklink takes a forward slash for a switch
        let [at, to] = [at, to].map(|path| path.components().collect::<std::path::PathBuf>());
        let mut command = std::process::Command::new("cmd");
        let made = command
            .args(["/c", "mklink", "/J"])
            .arg(at)
            .arg(to)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}
