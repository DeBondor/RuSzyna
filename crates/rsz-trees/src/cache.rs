// SPDX-License-Identifier: MPL-2.0
//! The generated trees kept in a folder of the player, never in the installation: a [`UserDir`] sees to that.
//!
//! The files are what [`crate::write_variant`] would make, with the model in its binary form: `.e3d` models with the `.tga` textures of
//! their species beside them, under `treegenx/<season>_<share>_g<version>[d]/`. A species which has a profile of its own gets a
//! folder of its own too, named by what is in the profile, so a changed profile never meets the trees of the one before.
//! The folder is kept within a size: the oldest files go first, as `rsz-scenery` does with its caches.

use std::io;
use std::time::{Duration, SystemTime};

use rsz_model::e3d::Precision;
use rsz_model::{LoadOptions, Model};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vfs::{UserDir, WHOLE_FILE_LIMIT};
use thiserror::Error;

use crate::math::hash_text;
use crate::pool::{MadeAs, POOL_FOLDER, Variant, made_folder};
use crate::resolve::TreeMaterial;
use crate::species::{Species, builtin_species_by_id};

/// The size a cache is kept within unless told otherwise, bytes.
pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// No tree takes so long to write: what isn't whole after that never will be.
const LONGEST_WRITING: Duration = Duration::from_secs(60 * 60);

/// Why a tree couldn't be kept.
#[derive(Debug, Error)]
pub enum CacheError {
    /// The folder doesn't take or give a file.
    #[error(transparent)]
    Folder(#[from] rsz_vfs::Error),
    /// The model has no binary form.
    #[error(transparent)]
    Model(#[from] rsz_model::e3d::WriteError),
}

/// Generated trees in a folder of the player, kept within a size.
#[derive(Clone, Debug)]
pub struct TreeCache {
    folder: UserDir,
    max_bytes: u64,
}

impl TreeCache {
    /// A cache in this folder, which should be its own, of at most so many bytes ([`DEFAULT_MAX_BYTES`]).
    #[must_use]
    pub fn new(folder: UserDir, max_bytes: u64) -> Self {
        Self { folder, max_bytes }
    }

    /// Its files, as `rsz-model` reads files: `models/treegenx/...` and `treegenx/...` alike.
    #[must_use]
    pub fn as_files(&self) -> UserDirFiles<'_> {
        UserDirFiles { dir: &self.folder }
    }

    /// The folder the trees of a species are kept in, within that of the cache and with a slash at its end.
    #[must_use]
    pub fn folder_of(species: &Species, made_as: MadeAs) -> String {
        let folder = made_folder(made_as.time, made_as.share, made_as.detailed);
        if builtin_species_by_id(&species.id).as_ref() == Some(species) {
            return folder;
        }
        let profile = hash_text(&format!("{species:?}"));
        format!("{}_p{profile:016x}/", folder.trim_end_matches('/'))
    }

    /// Where the model of a variant is kept.
    #[must_use]
    pub fn model_path(species: &Species, variant: &Variant, made_as: MadeAs) -> String {
        format!("{}{}.e3d", Self::folder_of(species, made_as), variant.name())
    }

    /// The model of a variant, if it is there and sound.
    #[must_use]
    pub fn model(&self, species: &Species, variant: &Variant, made_as: MadeAs) -> Option<Model> {
        let path = Self::model_path(species, variant, made_as);
        let bytes = self.folder.read(&path, WHOLE_FILE_LIMIT).ok()?;
        let faults = Diagnostics::default();
        let model = rsz_model::e3d::read(&bytes, &path, &LoadOptions::scenery(), &faults).ok()?;
        (faults.is_empty() && !model.is_empty()).then_some(model)
    }

    /// Keeps the model of a variant, and the textures of its species which aren't there yet. The size is seen to by
    /// [`TreeCache::tidy`], once after all trees of a scenery.
    pub fn keep(
        &self,
        species: &Species,
        variant: &Variant,
        made_as: MadeAs,
        model: &Model,
        materials: &[TreeMaterial],
    ) -> Result<(), CacheError> {
        let folder = Self::folder_of(species, made_as);
        for material in materials {
            let write = |name: &str, bytes: Option<Vec<u8>>| {
                let path = format!("{folder}{name}");
                match bytes {
                    Some(bytes) if !self.folder.exists(&path) => self.folder.write(&path, &bytes),
                    _ => Ok(()),
                }
            };
            let name = &material.name;
            let picture = material.diffuse_texture.as_ref();
            write(
                &format!("{name}.tga"),
                picture.and_then(crate::Image::to_tga_bytes),
            )?;
            let relief = material.normal_texture.as_ref();
            write(
                &format!("{name}_normal.tga"),
                relief.and_then(crate::Image::to_tga_bytes),
            )?;
            let text = material.material_text.as_ref();
            write(&format!("{name}.mat"), text.map(|text| text.clone().into_bytes()))?;
        }
        let bytes = rsz_model::e3d::write(model, Precision::Full)?;
        self.folder
            .write(&Self::model_path(species, variant, made_as), &bytes)?;
        Ok(())
    }

    /// The bytes of all files of the cache.
    pub fn total_bytes(&self) -> Result<u64, CacheError> {
        Ok(self.files()?.iter().map(|file| file.size).sum())
    }

    /// Removes the oldest files until those left have no more bytes than the cache may have, and what is left of files which were never
    /// finished. Returns how many were removed.
    pub fn tidy(&self) -> Result<usize, CacheError> {
        let mut files = self.files()?;
        let mut removed = 0;
        files.retain(|file| {
            if !is_unfinished(&file.path) {
                return true;
            }
            // another program may be writing one now, so a new one stays
            let age = file.modified.and_then(|modified| modified.elapsed().ok());
            if age.is_some_and(|age| age > LONGEST_WRITING) && self.folder.remove_file(&file.path).is_ok() {
                removed += 1;
            }
            false
        });
        files.retain(|file| {
            [".e3d", ".tga", ".mat"]
                .iter()
                .any(|end| file.path.ends_with(end))
        });
        files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
        let mut size = 0_u64;
        for file in files {
            size = size.saturating_add(file.size);
            if size > self.max_bytes {
                self.folder.remove_file(&file.path)?;
                removed += 1;
            }
        }
        Ok(removed)
    }

    /// The files two folders deep: `treegenx/<made as>/<file>`. Nothing else is of the cache.
    fn files(&self) -> Result<Vec<CachedFile>, CacheError> {
        let mut files = Vec::new();
        let pool = POOL_FOLDER.trim_end_matches('/');
        if !self.folder.exists(pool) {
            return Ok(files);
        }
        for folder in self.folder.list(pool)? {
            if !folder.is_folder {
                continue;
            }
            let folder = format!("{pool}/{}", folder.name);
            for file in self.folder.list(&folder)? {
                if !file.is_folder {
                    files.push(CachedFile {
                        path: format!("{folder}/{}", file.name),
                        size: file.size,
                        modified: file.modified,
                    });
                }
            }
        }
        Ok(files)
    }
}

struct CachedFile {
    path: String,
    size: u64,
    modified: Option<SystemTime>,
}

/// Whether the file is one as [`UserDir::create`] writes it before it's whole: with a number and `.tmp` behind its name.
fn is_unfinished(path: &str) -> bool {
    let number = path.strip_suffix(".tmp").and_then(|path| path.rsplit_once('.'));
    number.is_some_and(|(_, number)| number.parse::<u16>().is_ok())
}

/// The files of a [`TreeCache`] for the readers of `rsz-model`.
#[derive(Clone, Copy, Debug)]
pub struct UserDirFiles<'a> {
    dir: &'a UserDir,
}

impl Files for UserDirFiles<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let path = path.replace('\\', "/");
        let path = path.trim_start_matches('/');
        let path = path.strip_prefix("models/").unwrap_or(path);
        let bytes = self
            .dir
            .read(path, WHOLE_FILE_LIMIT)
            .map_err(|error| io::Error::new(io::ErrorKind::NotFound, error))?;
        Ok(FileBytes::new(bytes))
    }
}
