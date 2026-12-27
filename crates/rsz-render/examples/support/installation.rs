// SPDX-License-Identifier: MPL-2.0
//! Brings models of an installation of MaSzyna to the renderer: for the example `view-model` and for the tests. The game does it
//! on other threads and with its virtual file system.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rsz_model::eu07m::Rigged;
use rsz_model::{
    Conditions, LoadOptions, Material, MaterialFile, MaterialName, Model, Skins, Surface, TEXTURE_EXTENSIONS,
    material_name, search_paths,
};
use rsz_render::material::{MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::PrepareOptions;
use rsz_render::{MaterialId, ModelId, PreparedModel, PreparedTexture, Resources, Wanted};
use rsz_text::{Diagnostics, FileBytes, Files};

/// The folder of an installation. It is only read.
struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> std::io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// Loads models with their materials and textures.
pub struct Loader {
    disk: Disk,
    diagnostics: Diagnostics,
    /// Season and weather.
    pub conditions: Conditions,
    materials: HashMap<(String, String), Option<MaterialId>>,
    /// Names nothing was found for.
    pub missing: HashSet<String>,
    /// Time spent reading and decoding.
    pub reading: Duration,
}

impl Loader {
    /// For the installation in a folder.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            disk: Disk(root.into()),
            diagnostics: Diagnostics::default(),
            conditions: Conditions {
                snow_textures: false,
                ..Conditions::default()
            },
            materials: HashMap::new(),
            missing: HashSet::new(),
            reading: Duration::ZERO,
        }
    }

    /// Where the file of a texture is, without the installation.
    fn texture_file(&self, folder: &str, name: &str) -> Option<String> {
        let name = rsz_texture::TextureName::parse(name)?.path.replace('\\', "/");
        let MaterialName::File(name) = material_name(&name) else {
            return None;
        };
        search_paths(folder, &name)
            .iter()
            .flat_map(|path| {
                TEXTURE_EXTENSIONS
                    .iter()
                    .map(move |extension| format!("{path}.{extension}"))
            })
            .find(|path| self.disk.0.join(path).is_file())
    }

    /// The material of a name found in a model or given as a skin.
    pub fn material(&mut self, resources: &mut Resources, folder: &str, name: &str) -> Option<MaterialId> {
        let key = (folder.to_owned(), name.to_owned());
        if let Some(known) = self.materials.get(&key) {
            return *known;
        }
        let found = self.read_material(resources, folder, name);
        if found.is_none() {
            self.missing.insert(name.to_owned());
        }
        self.materials.insert(key, found);
        found
    }

    fn read_material(&mut self, resources: &mut Resources, folder: &str, name: &str) -> Option<MaterialId> {
        let MaterialName::File(name) = material_name(name) else {
            return None;
        };
        let material = match MaterialFile::find(&self.disk, folder, &name, &self.diagnostics).ok()? {
            Some((_, file)) => file.resolve(&self.conditions, None),
            None => Material::of_texture(self.texture_file(folder, &name)?),
        };
        let mut lost = Vec::new();
        let desc = MaterialDesc::from_file(&material, 0, |name: &str, role: Role| {
            let file = self.texture_file(folder, name);
            if file.is_none() {
                lost.push(name.to_owned());
            }
            Some(resources.texture(&file?, role))
        });
        self.missing.extend(lost);
        match desc {
            Ok(desc) => Some(resources.material(desc)),
            Err(error) => {
                self.missing.insert(error.to_string());
                None
            }
        }
    }

    /// The materials of the replaceable skins.
    pub fn skins(&mut self, resources: &mut Resources, folder: &str, name: &str) -> [Option<MaterialId>; 4] {
        let skins = Skins::find(folder, name, |path| self.disk.0.join(path).is_file());
        let mut result = [None; 4];
        for (place, name) in result.iter_mut().zip(&skins.names) {
            *place = self.material(resources, folder, name);
        }
        result
    }

    /// Reads a vehicle or a part of it: `path` is that of the file from the installation, without the extension, `folder` the one its
    /// materials are looked for in, with a slash at the end.
    pub fn model(
        &mut self,
        resources: &mut Resources,
        path: &str,
        folder: &str,
    ) -> Result<(ModelId, Model), rsz_model::LoadError> {
        let start = Instant::now();
        let model = Model::load(
            &self.disk,
            path,
            &LoadOptions::vehicle(&|_| false),
            &self.diagnostics,
        )?;
        let materials = self.materials_of(resources, &model, folder);
        let prepared = PreparedModel::new(
            &model,
            &materials,
            &PrepareOptions {
                // but for what a game shows and hides
                join: Some(&|_, submodel| {
                    let name = submodel.name.to_ascii_lowercase();
                    name.ends_with("_on") || name.ends_with("_off")
                }),
            },
        );
        let id = resources.model(path);
        resources.supply_model(id, prepared);
        self.reading += start.elapsed();
        Ok((id, model))
    }

    fn materials_of(&mut self, resources: &mut Resources, model: &Model, folder: &str) -> ModelMaterials {
        let mut materials = ModelMaterials::default();
        for (_, submodel) in model.iter() {
            if let Surface::Material(name) = &submodel.surface
                && !materials.named.contains_key(name)
                && let Some(id) = self.material(resources, folder, name)
            {
                materials.named.insert(name.clone(), id);
            }
        }
        materials
    }

    /// Reads a model as it is.
    #[allow(dead_code)]
    pub fn read(&self, path: &str) -> Result<Model, rsz_model::LoadError> {
        Model::load(
            &self.disk,
            path,
            &LoadOptions::vehicle(&|_| false),
            &self.diagnostics,
        )
    }

    /// Takes a model with bones which was made of others.
    #[allow(dead_code)]
    pub fn rigged(
        &mut self,
        resources: &mut Resources,
        name: &str,
        rigged: &Rigged,
        folder: &str,
    ) -> ModelId {
        let materials = self.materials_of(resources, &rigged.model, folder);
        let id = resources.model(name);
        let prepared = PreparedModel::rigged(rigged, &materials, &PrepareOptions::default());
        resources.supply_model(id, prepared);
        id
    }

    /// Reads the textures the last frame asked for. Gives how many there were.
    pub fn serve(&mut self, resources: &mut Resources) -> usize {
        let start = Instant::now();
        let requests = resources.take_requests();
        let count = requests.len();
        let compressed = resources.compressed();
        for request in requests {
            match request.wanted {
                Wanted::Texture(id, colour) => {
                    let options = rsz_texture::Options {
                        color: colour,
                        ..rsz_texture::Options::default()
                    };
                    let path: &Path = &self.disk.0.join(&*request.name);
                    let texture = rsz_texture::load_file(path, &options)
                        .map_err(|error| error.to_string())
                        .and_then(|loaded| {
                            PreparedTexture::new(loaded.texture, compressed, colour)
                                .map_err(|error| error.to_string())
                        });
                    match texture {
                        Ok(texture) => resources.supply_texture(id, texture),
                        Err(error) => {
                            self.missing.insert(format!("{}: {error}", request.name));
                            resources.texture_missing(id);
                        }
                    }
                }
                Wanted::Model(id) => resources.model_missing(id),
            }
        }
        self.reading += start.elapsed();
        count
    }
}
