// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/materialdata.cpp, model/material.cpp in where files are looked for
//! What the names of materials stand for: `.mat` files and bare textures, found on any thread and each read once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_model::{
    Conditions, Material, MaterialFile, MaterialName, Skins, TEXTURE_EXTENSIONS, material_name, search_paths,
};
use rsz_text::Diagnostics;
use rsz_texture::TextureName;
use rsz_vfs::Vfs;

/// The side of the small picture holes are looked for in, pixels.
const SMALL: u32 = 32;

/// A material with the files of its textures.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialSpec {
    /// What it is known by.
    pub name: String,
    /// What it says.
    pub material: Material,
    /// The file of each texture, by the name the material has for it. Nothing for one which isn't there.
    pub textures: HashMap<String, Option<String>>,
}

impl MaterialSpec {
    /// The file of the first texture, that of the colour.
    pub fn colour_texture(&self) -> Option<&str> {
        let binding = self
            .material
            .texture(0, "diffuse")
            .or_else(|| self.material.textures.first())?;
        let name = self.material.texture_name(binding, 0);
        self.textures.get(name)?.as_deref()
    }
}

type Found = Option<Arc<MaterialSpec>>;

/// Finds materials. Shared by all threads which load.
pub struct Materials {
    files: Vfs,
    conditions: Conditions,
    diagnostics: Arc<Diagnostics>,
    known: Mutex<HashMap<(String, String), Found>>,
    /// Whether the texture of a file has holes one sees through.
    holes: Mutex<HashMap<String, bool>>,
    missing: Mutex<Vec<String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a name is the word for nothing, or made by a script, so that no file is missing.
fn needs_no_file(name: &str) -> bool {
    match material_name(name) {
        MaterialName::File(name) => name.is_empty() || name == "none",
        MaterialName::Generated(_) => true,
    }
}

/// Where the file of a texture is.
pub fn texture_file(files: &Vfs, folder: &str, name: &str) -> Option<String> {
    let name = TextureName::parse(name)?.path.replace('\\', "/");
    let MaterialName::File(name) = material_name(&name) else {
        return None;
    };
    search_paths(folder, &name).iter().find_map(|path| {
        let extensions = TEXTURE_EXTENSIONS.iter();
        let mut paths = extensions.map(|extension| format!("{path}.{extension}"));
        paths.find(|path| files.find(path).is_some())
    })
}

impl Materials {
    /// For a season and a weather.
    pub fn new(files: Vfs, conditions: Conditions, diagnostics: Arc<Diagnostics>) -> Self {
        Self {
            files,
            conditions,
            diagnostics,
            known: Mutex::default(),
            holes: Mutex::default(),
            missing: Mutex::default(),
        }
    }

    /// The material of a name found in a model, a scenery or a skin. `folder` is where it is looked for first, with a slash at
    /// the end.
    pub fn find(&self, folder: &str, name: &str) -> Option<Arc<MaterialSpec>> {
        let key = (folder.to_owned(), name.to_owned());
        if let Some(found) = lock(&self.known).get(&key) {
            return found.clone();
        }
        // two threads may read the same file at once, which does no harm
        let found = self.read(folder, name).map(Arc::new);
        if found.is_none() && !needs_no_file(name) {
            lock(&self.missing).push(name.to_owned());
        }
        lock(&self.known).insert(key, found.clone());
        found
    }

    fn read(&self, folder: &str, name: &str) -> Option<MaterialSpec> {
        if name.starts_with("make:") {
            return Some(crate::displays::made::material(name));
        }
        if needs_no_file(name) {
            return None;
        }
        let MaterialName::File(name) = material_name(name) else {
            return None;
        };
        let (path, material) = match MaterialFile::find(&self.files, folder, &name, &self.diagnostics).ok()? {
            Some((path, file)) => (path, file.resolve(&self.conditions, None)),
            None => {
                let file = texture_file(&self.files, folder, &name)?;
                (file.clone(), Material::of_texture(file))
            }
        };
        // the textures of a file are looked for beside it, too
        let beside = path.rfind('/').map_or("", |slash| &path[..=slash]);
        let mut textures = HashMap::new();
        for name in material.textures.iter().flat_map(|binding| &binding.names) {
            let file =
                texture_file(&self.files, folder, name).or_else(|| texture_file(&self.files, beside, name));
            if file.is_none() && !needs_no_file(name) {
                lock(&self.missing).push(name.clone());
            }
            textures.insert(name.clone(), file);
        }
        Some(MaterialSpec {
            name: path,
            material,
            textures,
        })
    }

    /// The materials of a skin, for the up to four places a model has for them.
    pub fn skins(&self, folder: &str, name: &str) -> [Option<Arc<MaterialSpec>>; 4] {
        let mut found = [const { None }; 4];
        if needs_no_file(name) && !name.contains('|') && !name.starts_with("make:") {
            return found;
        }
        let skins = Skins::find(folder, name, |path| self.files.find(path).is_some());
        for (place, name) in found.iter_mut().zip(&skins.names) {
            *place = self.find(folder, name);
        }
        found
    }

    /// Whether one can see through a good part of what a material covers: leaves, wire fences, painted figures.
    pub fn has_holes(&self, spec: &MaterialSpec) -> bool {
        let Some(path) = spec.colour_texture() else {
            return false;
        };
        if let Some(known) = lock(&self.holes).get(path) {
            return *known;
        }
        let small = self.files.find(path).and_then(|file| {
            rsz_texture::thumbnail_file(&file.disk_path(), SMALL, &rsz_texture::Options::default()).ok()
        });
        let holes = small.is_some_and(|image| {
            let texels = image.rgba.as_chunks::<4>().0;
            let clear = texels.iter().filter(|texel| texel[3] < 100).count();
            clear * 6 > texels.len()
        });
        lock(&self.holes).insert(path.to_owned(), holes);
        holes
    }

    /// Names nothing was found for, since this was asked last.
    pub fn take_missing(&self) -> Vec<String> {
        let mut missing = std::mem::take(&mut *lock(&self.missing));
        missing.sort();
        missing.dedup();
        missing
    }
}
