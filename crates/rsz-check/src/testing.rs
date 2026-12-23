// SPDX-License-Identifier: MPL-2.0
//! A small game on the disk for the tests.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use rsz_vfs::{Layer, LayerSource, Vfs};

pub struct Game(tempfile::TempDir);

fn write(root: &Path, files: &[(&str, &str)]) {
    for (path, content) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
}

impl Game {
    pub fn new(files: &[(&str, &str)]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir_all(folder.path().join("game")).unwrap();
        write(&folder.path().join("game"), files);
        Self(folder)
    }

    /// Puts an add-on on top.
    pub fn with_addon(self, files: &[(&str, &str)]) -> Self {
        write(&self.0.path().join("addon"), files);
        self
    }

    pub fn vfs(&self) -> Vfs {
        let mut sources = vec![LayerSource::installation(self.0.path().join("game"))];
        let addon = self.0.path().join("addon");
        if addon.is_dir() {
            sources.push(LayerSource::addon("addon", addon));
        }
        let layers = sources.into_iter().map(|source| Arc::new(Layer::scan(source).unwrap()));
        Vfs::new(layers.collect()).unwrap()
    }
}
