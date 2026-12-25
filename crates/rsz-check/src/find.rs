// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/MdlMngr.cpp, model/material.cpp, model/Texture.cpp,
// audio/audio.cpp, world/trees/treepool.cpp, world/trees/treemodels.cpp
//! Looks for the files the content names, in the places and the order the original does.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use rsz_model::eu07m::{Rigged, RiggedError};
use rsz_model::{LoadOptions, MaterialName, Model, Surface, TEXTURE_EXTENSIONS, material_name, search_paths};
use rsz_text::{Diagnostic, Diagnostics};
use rsz_vfs::{Vfs, VfsFile, VfsPath};

use crate::report::lock;

/// The folder textures are looked for in when nothing else is said.
pub(crate) const TEXTURES: &str = "textures/";
/// The recordings the game plays, in the order they are looked for.
const SOUND_EXTENSIONS: [&str; 5] = ["ogg", "flac", "wav", "opus", "mp3"];
/// The trees made by the program itself; they needn't be on the disk.
const TREES: &str = "treegenx/";

/// The name stands for nothing, also when a parameter put it behind a folder, as `components/none`.
pub(crate) fn is_nothing(name: &str) -> bool {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = last.split('.').next().unwrap_or_default();
    last.is_empty() || stem.eq_ignore_ascii_case("none")
}

/// What a check has to know of a model.
#[derive(Debug, Default)]
pub(crate) struct ModelInfo {
    /// The file.
    pub file: Arc<str>,
    /// The submodels, in lower case, sorted.
    submodels: Vec<Box<str>>,
    /// The materials, as written, each of them once.
    pub materials: Vec<String>,
}

impl ModelInfo {
    fn new(file: Arc<str>, model: &Model) -> Self {
        let mut submodels: Vec<Box<str>> = Vec::with_capacity(model.len());
        let mut materials = Vec::new();
        for (_, submodel) in model.iter() {
            submodels.push(submodel.name.to_lowercase().into());
            if let Surface::Material(name) = &submodel.surface {
                materials.push(name.clone());
            }
        }
        submodels.sort_unstable();
        submodels.dedup();
        materials.sort_unstable();
        materials.dedup();
        Self {
            file,
            submodels,
            materials,
        }
    }

    pub fn has(&self, submodel: &str) -> bool {
        let submodel = submodel.to_lowercase();
        self.submodels
            .binary_search_by(|known| (**known).cmp(&submodel))
            .is_ok()
    }

    pub fn submodels(&self) -> impl Iterator<Item = &str> {
        self.submodels.iter().map(|name| &**name)
    }
}

/// How the reading of a model went.
pub(crate) struct Loaded {
    pub info: Option<ModelInfo>,
    /// Why there is none.
    pub error: Option<RiggedError>,
    /// What the parser says.
    pub said: Mutex<Vec<Diagnostic>>,
}

/// What a name of a material stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Material {
    /// Made by a script or by the program: there is no file to look for.
    Generated,
    /// A `.mat` file.
    File(Arc<str>),
    Texture(Arc<str>),
    /// Neither: this is the name which was looked for.
    Missing(String),
}

type Slot = Arc<OnceLock<Arc<Loaded>>>;

pub(crate) struct Finder {
    pub vfs: Vfs,
    models: Mutex<HashMap<String, Slot>>,
    materials: Mutex<HashMap<(String, String), Material>>,
}

/// Where a model of the scenery is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ModelPlace {
    /// The path without the extension.
    File(String),
    /// A tree the program makes.
    Made,
    Missing,
}

impl Finder {
    pub fn new(vfs: Vfs) -> Self {
        Self {
            vfs,
            models: Mutex::default(),
            materials: Mutex::default(),
        }
    }

    /// The file of a path as the content writes it: of any case, with `..` and either slash.
    pub fn file(&self, path: &str) -> Option<VfsFile> {
        let path = VfsPath::default().resolve(path).ok()?;
        self.vfs.find(path.as_str())
    }

    fn with_extension(&self, path: &str, extensions: &[&str]) -> Option<VfsFile> {
        let path = VfsPath::default().resolve(path).ok()?;
        self.vfs.find_with_extension(path.as_str(), extensions)
    }

    /// The path of a model without its extension. A vehicle gives its folder.
    pub fn model(&self, folder: &str, name: &str) -> ModelPlace {
        let name = name.replace('\\', "/").to_lowercase();
        let name = strip_extension(&name).trim_start_matches('/');
        if name.is_empty() {
            return ModelPlace::Missing;
        }
        let name = format!("{folder}{name}");
        if folder.is_empty() && name.strip_prefix("models/").unwrap_or(&name).starts_with(TREES) {
            return ModelPlace::Made;
        }
        for extension in ["ng3d", "e3d", "t3d"] {
            for path in [name.clone(), format!("models/{name}")] {
                if self.with_extension(&path, &[extension]).is_some() {
                    return ModelPlace::File(path);
                }
            }
        }
        ModelPlace::Missing
    }

    /// Reads a model, once for all who ask.
    pub fn load(&self, path: &str) -> Arc<Loaded> {
        let resolved = VfsPath::default().resolve(path);
        let path = resolved.map_or_else(|_| path.to_lowercase(), |path| path.key().to_owned());
        let slot = lock(&self.models).entry(path.clone()).or_default().clone();
        slot.get_or_init(|| {
            let diagnostics = Diagnostics::default();
            let loaded = Rigged::load(&self.vfs, &path, &LoadOptions::scenery(), &diagnostics);
            let file = self.with_extension(&path, &["ng3d", "e3d", "t3d"]);
            let file = file.map_or_else(|| path.as_str().into(), |file| file.path().as_str().into());
            let (info, error) = match loaded {
                Ok(rigged) => (Some(ModelInfo::new(file, &rigged.model)), None),
                Err(error) => (None, Some(error)),
            };
            Arc::new(Loaded {
                info,
                error,
                said: Mutex::new(diagnostics.take()),
            })
        })
        .clone()
    }

    /// What a name of a material stands for, looked for from the folder of the vehicle or of the textures of the model.
    pub fn material(&self, folder: &str, name: &str) -> Material {
        let MaterialName::File(name) = material_name(name) else {
            return Material::Generated;
        };
        let key = (folder.to_lowercase(), name);
        if let Some(known) = lock(&self.materials).get(&key) {
            return known.clone();
        }
        let name = &key.1;
        let paths = search_paths(folder, name);
        let mat = paths.iter().find_map(|path| self.with_extension(path, &["mat"]));
        let found = match mat {
            Some(file) => Material::File(file.path().as_str().into()),
            None => self.texture(folder, name).map_or_else(
                || Material::Missing(name.clone()),
                |file| Material::Texture(file.path().as_str().into()),
            ),
        };
        lock(&self.materials).insert(key, found.clone());
        found
    }

    /// The file of a texture; the name may have an extension, which doesn't count, and letters after a colon.
    pub fn texture(&self, folder: &str, name: &str) -> Option<VfsFile> {
        let name = texture_path(name)?;
        let paths = search_paths(folder, &name);
        let (dds, others) = TEXTURE_EXTENSIONS.split_at(1);
        let find = |extensions: &[&str]| {
            paths
                .iter()
                .find_map(|path| self.with_extension(path, extensions))
        };
        find(dds).or_else(|| find(others))
    }

    /// The file of a sound. Outside of vehicles there is no folder.
    pub fn sound(&self, folder: Option<&str>, name: &str) -> Option<VfsFile> {
        let name = name.replace('\\', "/").to_lowercase();
        let name = strip_extension(&name).trim_start_matches('/');
        if name.is_empty() {
            return None;
        }
        let find = |path: &str| self.with_extension(path, &SOUND_EXTENSIONS);
        folder
            .and_then(|folder| find(&format!("{folder}{name}")))
            .or_else(|| name.contains('/').then(|| find(name)).flatten())
            .or_else(|| find(&format!("sounds/{name}")))
    }
}

/// The path of a texture without its extension and the letters of its traits. Nothing for one which isn't in a file.
pub(crate) fn texture_path(name: &str) -> Option<String> {
    let name = rsz_texture::TextureName::parse(name)?;
    Some(name.path)
}

/// A dot in a folder, and one the name begins with, isn't that of an extension.
pub(crate) fn strip_extension(name: &str) -> &str {
    let start = name.rfind('/').map_or(0, |slash| slash + 1);
    match name.rfind('.') {
        Some(dot) if dot > start => &name[..dot],
        _ => name,
    }
}

/// The folder the textures of a model of the scenery are looked for from: that of its name, in `textures/`.
pub(crate) fn texture_folder(model: &str) -> String {
    let model = model.replace('\\', "/").to_lowercase();
    match model.trim_start_matches('/').rfind('/') {
        Some(slash) => format!("{TEXTURES}{}/", &model.trim_start_matches('/')[..slash]),
        None => TEXTURES.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Game;

    #[test]
    fn models_are_found_as_named_and_in_their_folder() {
        let game = Game::new(&[
            ("models/houses/one.t3d", ""),
            ("dynamic/car/body.e3d", ""),
            ("models/both.t3d", ""),
            ("both.e3d", ""),
            ("models/town/crane.ng3d", ""),
        ]);
        let finder = Finder::new(game.vfs());
        let file = |path: &str| ModelPlace::File(path.into());
        assert_eq!(finder.model("", "Houses\\One.T3D"), file("models/houses/one"));
        assert_eq!(
            finder.model("", "houses/x/../one"),
            file("models/houses/x/../one")
        );
        assert_eq!(finder.model("dynamic/Car/", "/body"), file("dynamic/Car/body"));
        assert_eq!(finder.model("", "both"), file("both"));
        assert_eq!(finder.model("", "town/crane.t3d"), file("models/town/crane"));
        assert_eq!(finder.model("", "body"), ModelPlace::Missing);
        assert_eq!(finder.model("", ""), ModelPlace::Missing);
        assert_eq!(finder.model("", "treegenx/oak_12"), ModelPlace::Made);
        assert!(finder.load("models/houses/one").error.is_some());
    }

    #[test]
    fn materials_textures_and_sounds_are_found() {
        let game = Game::new(&[
            ("dynamic/car/red.mat", ""),
            ("textures/red.dds", ""),
            ("textures/grass.png", ""),
            ("sounds/horn.ogg", ""),
            ("dynamic/car/horn.wav", ""),
            ("dynamic/bus/bell.wav", ""),
        ]);
        let finder = Finder::new(game.vfs());
        let car = "dynamic/car/";
        assert_eq!(
            finder.material(car, "RED.tga"),
            Material::File("dynamic/car/red.mat".into())
        );
        assert_eq!(
            finder.material(TEXTURES, "red"),
            Material::Texture("textures/red.dds".into())
        );
        assert_eq!(finder.material(car, "make:sign?a=1"), Material::Generated);
        assert_eq!(finder.material(car, "blue|red"), Material::Missing("blue".into()));
        assert!(finder.texture(car, "grass:st").is_some());
        assert!(finder.texture(car, "grass.bmp").is_some());
        let sound = |folder, name| {
            finder
                .sound(folder, name)
                .map(|file| file.path().as_str().to_owned())
        };
        assert_eq!(sound(Some(car), "Horn.wav").unwrap(), "dynamic/car/horn.wav");
        assert_eq!(sound(None, "horn.wav").unwrap(), "sounds/horn.ogg");
        assert_eq!(sound(None, "dynamic/bus/bell").unwrap(), "dynamic/bus/bell.wav");
        assert_eq!(sound(None, "bell"), None);
        assert_eq!(texture_folder("a\\b\\c"), "textures/a/b/");
        assert_eq!(texture_folder("c"), "textures/");
    }
}
