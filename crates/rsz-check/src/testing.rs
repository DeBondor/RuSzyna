// SPDX-License-Identifier: MPL-2.0
//! A small game on the disk for the tests.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use rsz_vfs::{Layer, LayerSource, Vfs};

use crate::{Fault, Options, Stage, Watch, check};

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

    /// Adds a file which isn't a text.
    pub fn with_bytes(self, path: &str, content: &[u8]) -> Self {
        fs::write(self.0.path().join("game").join(path), content).unwrap();
        self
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
        let layers = sources
            .into_iter()
            .map(|source| Arc::new(Layer::scan(source).unwrap()));
        Vfs::new(layers.collect()).unwrap()
    }
}

/// What a check of these stages finds.
pub fn faults_of(game: &Game, stages: &[Stage]) -> Vec<Fault> {
    let options = Options {
        stages: stages.to_vec(),
        threads: 2,
        ..Options::default()
    };
    check(&game.vfs(), &options, &Watch::default()).unwrap().faults
}

/// A model of the text format with a submodel for each pair of a name and a material.
pub fn model(submodels: &[(&str, &str)]) -> String {
    submodels
        .iter()
        .map(|(name, material)| {
            format!(
                "Parent: none Type: Mesh Name: {name} Anim: false
                 Ambient: 255 255 255 Diffuse: 255 255 255 Specular: 0 0 0 SelfIllum: false
                 Wire: false WireSize: 1 Opacity: 100 Map: {material} MaxDistance: 500 MinDistance: 0
                 Transform: 1 0 0 0  0 1 0 0  0 0 1 0  0 0 0 1
                 NumVerts: 3  1  0 0 0  0 0   1 0 0  1 0   0 1 0  0 1\n"
            )
        })
        .collect()
}
