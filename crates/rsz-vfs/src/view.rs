// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.cpp
//! The layers put on each other.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use rayon::prelude::*;

use crate::error::{Error, Result};
use crate::file::{VfsFile, VfsReader};
use crate::layer::{Issue, IssueKind, Layer, LayerKind, Refresh};
use crate::path::{VfsPath, fold, join, split_name};

/// One read-only folder made of layers. It never changes and is cheap to clone, so that every thread can have its own:
/// a change of the layers makes a new one. Files made on the disk later are seen after a refresh.
#[derive(Clone)]
pub struct Vfs(Arc<View>);

struct View {
    /// From the bottom to the top.
    layers: Vec<Arc<Layer>>,
    folders: Vec<Merged>,
    /// The places in `folders`, by the key of the path.
    by_path: HashMap<Box<str>, u32>,
    files: usize,
    /// Files hidden by one of the same layer, with the place of the layer.
    twins: Vec<(u32, Issue)>,
}

/// A folder as all the layers together have it.
struct Merged {
    path: VfsPath,
    folders: Vec<u32>,
    /// Sorted by the key.
    files: Vec<Entry>,
}

struct Entry {
    /// The name in lowercase.
    key: Box<str>,
    visible: Slot,
    /// The same file of the layers below, the higher first. Mostly empty.
    hidden: Vec<Slot>,
}

#[derive(Clone, Copy)]
struct Slot {
    layer: u32,
    folder: u32,
    file: u32,
}

/// A file more than one layer has.
#[derive(Clone, Debug)]
pub struct Conflict {
    /// The one which is used.
    pub visible: VfsFile,
    /// Those it hides, the higher layer first.
    pub hidden: Vec<VfsFile>,
}

impl Vfs {
    /// Puts layers on each other, from the bottom to the top. An installation can only be the bottom one, and every layer
    /// needs an id of its own.
    pub fn new(layers: Vec<Arc<Layer>>) -> Result<Self> {
        let mut ids = HashSet::new();
        for (place, layer) in layers.iter().enumerate() {
            if !ids.insert(layer.id()) {
                return Err(Error::Layers(format!("the id \"{}\" is there twice", layer.id())));
            }
            if place > 0 && layer.kind() == LayerKind::Installation {
                return Err(Error::Layers(format!(
                    "the installation \"{}\" isn't at the bottom",
                    layer.id()
                )));
            }
        }
        Ok(Self(Arc::new(View::new(layers))))
    }

    /// The view with every layer brought up to date.
    pub fn refresh(&self, how: Refresh) -> Result<Self> {
        let layers = self.0.layers.iter().map(|layer| layer.refresh(how).map(Arc::new));
        Self::new(layers.collect::<Result<_>>()?)
    }

    /// The layers from the bottom to the top.
    pub fn layers(&self) -> &[Arc<Layer>] {
        &self.0.layers
    }

    /// The layer of this id.
    pub fn layer(&self, id: &str) -> Option<&Arc<Layer>> {
        self.0.layers.iter().find(|layer| layer.id() == id)
    }

    /// How many files are visible.
    pub fn file_count(&self) -> usize {
        self.0.files
    }

    /// The file of this path, from the highest layer which has it. Says what is wrong when there's none.
    pub fn file(&self, path: &str) -> Result<VfsFile> {
        let path = VfsPath::parse(path)?;
        self.at(&path).ok_or_else(|| Error::NotFound(path.into()))
    }

    /// The file of this path if there's one; a path which isn't taken has none.
    pub fn find(&self, path: &str) -> Option<VfsFile> {
        self.at(&VfsPath::parse(path).ok()?)
    }

    fn at(&self, path: &VfsPath) -> Option<VfsFile> {
        let (folder, name) = split_name(path.key());
        Some(self.give(self.0.folder(folder)?.file(name)?.visible))
    }

    /// The file named `name` with the first of the extensions it has one with. The extensions are given with their dot or
    /// without, and an empty one stands for the name as it is.
    ///
    /// The order of the extensions counts more than that of the layers, as it does when an add-on is copied into the game: a
    /// `.dds` of the installation is found before a `.png` of an add-on.
    pub fn find_with_extension(&self, name: &str, extensions: &[&str]) -> Option<VfsFile> {
        self.with_extension(&VfsPath::parse(name).ok()?, extensions)
    }

    /// The same for a name written in the content, looked for in each of the folders in turn; see [`VfsPath::resolve`].
    /// MaSzyna looks for a texture in the folder of the vehicle, in the game folder, then in `textures`.
    pub fn find_in(&self, folders: &[&str], name: &str, extensions: &[&str]) -> Option<VfsFile> {
        folders.iter().find_map(|folder| {
            let path = VfsPath::parse(folder).ok()?.resolve(name).ok()?;
            self.with_extension(&path, extensions)
        })
    }

    fn with_extension(&self, path: &VfsPath, extensions: &[&str]) -> Option<VfsFile> {
        let (folder, stem) = split_name(path.key());
        let folder = self.0.folder(folder)?;
        if stem.is_empty() {
            return None;
        }
        let mut name = String::with_capacity(stem.len() + 8);
        let entry = extensions.iter().find_map(|extension| {
            name.clear();
            name.push_str(stem);
            let extension = extension.strip_prefix('.').unwrap_or(extension);
            if !extension.is_empty() {
                name.push('.');
                name.push_str(&fold(extension));
            }
            folder.file(&name)
        })?;
        Some(self.give(entry.visible))
    }

    /// The file of this path in every layer which has it, the visible one first. For files whose content is put together
    /// from all the layers, as `textures.txt`.
    pub fn providers(&self, path: &str) -> Vec<VfsFile> {
        let Ok(path) = VfsPath::parse(path) else {
            return Vec::new();
        };
        let (folder, name) = split_name(path.key());
        let entry = self.0.folder(folder).and_then(|folder| folder.file(name));
        entry.map_or_else(Vec::new, |entry| {
            std::iter::once(&entry.visible)
                .chain(&entry.hidden)
                .map(|&slot| self.give(slot))
                .collect()
        })
    }

    /// Whether any layer has a folder of this path.
    pub fn is_folder(&self, path: &str) -> bool {
        VfsPath::parse(path).is_ok_and(|path| self.0.folder(path.key()).is_some())
    }

    /// The visible files of a folder, without those of the folders in it, by name. The game folder is `""`.
    pub fn files_in(&self, folder: &str) -> Result<impl Iterator<Item = VfsFile> + '_> {
        let folder = self.listed(folder)?;
        Ok(folder.files.iter().map(|entry| self.give(entry.visible)))
    }

    /// The folders of a folder, by name.
    pub fn folders_in(&self, folder: &str) -> Result<impl Iterator<Item = &VfsPath> + '_> {
        let folder = self.listed(folder)?;
        Ok(folder
            .folders
            .iter()
            .map(|&place| &self.0.folders[place as usize].path))
    }

    /// The visible files of a folder and of all the folders in it.
    pub fn walk(&self, folder: &str) -> Result<impl Iterator<Item = VfsFile> + '_> {
        let mut left = vec![self.listed(folder)?];
        let folders = std::iter::from_fn(move || {
            let folder = left.pop()?;
            left.extend(
                folder
                    .folders
                    .iter()
                    .rev()
                    .map(|&place| &self.0.folders[place as usize]),
            );
            Some(folder)
        });
        Ok(folders.flat_map(|folder| folder.files.iter().map(|entry| self.give(entry.visible))))
    }

    fn listed(&self, folder: &str) -> Result<&Merged> {
        let path = VfsPath::parse(folder)?;
        self.0
            .folder(path.key())
            .ok_or_else(|| Error::NoFolder(path.into()))
    }

    /// The files more than one layer has. [`VfsFile::same_content`] tells those which only repeat each other.
    pub fn conflicts(&self) -> impl Iterator<Item = Conflict> + '_ {
        let entries = self.0.folders.iter().flat_map(|folder| &folder.files);
        entries
            .filter(|entry| !entry.hidden.is_empty())
            .map(|entry| Conflict {
                visible: self.give(entry.visible),
                hidden: entry.hidden.iter().map(|&slot| self.give(slot)).collect(),
            })
    }

    /// What the disk has but the view hasn't, with the id of the layer.
    pub fn issues(&self) -> impl Iterator<Item = (&str, &Issue)> {
        let twins = self.0.twins.iter();
        let layers = self.0.layers.iter();
        layers
            .flat_map(|layer| layer.issues().map(|issue| (layer.id(), issue)))
            .chain(twins.map(|(layer, issue)| (self.0.layers[*layer as usize].id(), issue)))
    }

    /// Reads a file whole, see [`VfsFile::read`].
    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        self.file(path)?.read()
    }

    /// Opens a file for reading piece by piece.
    pub fn open(&self, path: &str) -> Result<VfsReader> {
        self.file(path)?.open()
    }

    fn give(&self, slot: Slot) -> VfsFile {
        VfsFile::new(self.0.layers[slot.layer as usize].clone(), slot.folder, slot.file)
    }
}

impl fmt::Debug for Vfs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let layers: Vec<_> = self.0.layers.iter().map(|layer| layer.id()).collect();
        f.debug_struct("Vfs")
            .field("layers", &layers)
            .field("files", &self.0.files)
            .finish()
    }
}

impl View {
    fn new(layers: Vec<Arc<Layer>>) -> Self {
        // the folders of each layer by their place in the view
        let mut folders: Vec<Merged> = Vec::new();
        let mut parts: Vec<Vec<(u32, u32)>> = Vec::new();
        let mut by_path: HashMap<Box<str>, u32> = HashMap::new();
        for (place, layer) in layers.iter().enumerate() {
            for (number, folder) in layer.folders().iter().enumerate() {
                let path = VfsPath::trusted(folder.path.clone());
                let at = *by_path.entry(path.key().into()).or_insert_with(|| {
                    folders.push(Merged {
                        path,
                        folders: Vec::new(),
                        files: Vec::new(),
                    });
                    parts.push(Vec::new());
                    // no more than MAX_FILES in each layer
                    (folders.len() - 1) as u32
                });
                parts[at as usize].push((place as u32, number as u32));
            }
        }
        // a layer lists a folder after the one it is in, so the parent is always there
        for at in 0..folders.len() as u32 {
            let path = &folders[at as usize].path;
            if !path.is_empty() {
                let parent = by_path.get(split_name(path.key()).0).copied();
                if let Some(parent) = parent {
                    folders[parent as usize].folders.push(at);
                }
            }
        }
        let keys: Vec<Box<str>> = folders.iter().map(|folder| folder.path.key().into()).collect();
        for folder in &mut folders {
            folder
                .folders
                .sort_by(|&a, &b| keys[a as usize].cmp(&keys[b as usize]));
        }

        let merged: Vec<_> = parts.par_iter().map(|parts| merge(&layers, parts)).collect();
        let mut twins = Vec::new();
        for (folder, (files, found)) in folders.iter_mut().zip(merged) {
            folder.files = files;
            twins.extend(found);
        }
        let files = folders.iter().map(|folder| folder.files.len()).sum();
        Self {
            layers,
            folders,
            by_path,
            files,
            twins,
        }
    }

    fn folder(&self, key: &str) -> Option<&Merged> {
        self.by_path.get(key).map(|&place| &self.folders[place as usize])
    }
}

impl Merged {
    fn file(&self, key: &str) -> Option<&Entry> {
        let place = self.files.binary_search_by(|entry| (*entry.key).cmp(key)).ok()?;
        self.files.get(place)
    }
}

/// The files of one folder, given as the layers (from the bottom) and their folders which make it.
fn merge(layers: &[Arc<Layer>], parts: &[(u32, u32)]) -> (Vec<Entry>, Vec<(u32, Issue)>) {
    let mut found: Vec<(Box<str>, Slot)> = Vec::new();
    for &(layer, folder) in parts {
        let files = &layers[layer as usize].folders()[folder as usize].files;
        found.extend(files.iter().enumerate().map(|(file, entry)| {
            (
                fold(&entry.name).into_boxed_str(),
                Slot {
                    layer,
                    folder,
                    file: file as u32,
                },
            )
        }));
    }
    // the highest layer first; within one the order of the listing, which doesn't depend on the disk
    found.sort_by(|(a, x), (b, y)| a.cmp(b).then(y.layer.cmp(&x.layer)));

    let mut files: Vec<Entry> = Vec::with_capacity(found.len());
    let mut twins = Vec::new();
    for (key, slot) in found {
        match files.last_mut().filter(|entry| entry.key == key) {
            None => files.push(Entry {
                key,
                visible: slot,
                hidden: Vec::new(),
            }),
            Some(entry) if entry.hidden.last().unwrap_or(&entry.visible).layer == slot.layer => {
                let folder = &layers[slot.layer as usize].folders()[slot.folder as usize];
                let path = join(&folder.path, &folder.files[slot.file as usize].name);
                twins.push((
                    slot.layer,
                    Issue {
                        path,
                        kind: IssueKind::CaseTwin,
                    },
                ));
            }
            Some(entry) => entry.hidden.push(slot),
        }
    }
    (files, twins)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layer::{File, Folder, LayerSource};

    fn folder(path: &str, files: &[&str]) -> Folder {
        Folder {
            path: path.into(),
            changed: None,
            listed: 0,
            folders: Vec::new(),
            files: files
                .iter()
                .map(|&name| File {
                    name: name.into(),
                    size: 1,
                })
                .collect(),
            issues: Vec::new(),
        }
    }

    // what only a file system which tells the cases apart can have
    #[test]
    fn names_differing_in_case_only_are_one_file() {
        let folders = vec![
            folder("", &[]),
            folder("Textures", &["A.dds", "B.dds", "b.dds"]),
            folder("textures", &["a.DDS", "c.dds"]),
        ];
        let base = Layer::new(LayerSource::installation("x"), folders, 0);
        let addon = vec![folder("", &[]), folder("TEXTURES", &["a.dds"])];
        let addon = Layer::new(LayerSource::addon("mod", "y"), addon, 0);
        let vfs = Vfs::new(vec![Arc::new(base), Arc::new(addon)]).unwrap();

        let names: Vec<_> = vfs
            .files_in("textures")
            .unwrap()
            .map(|file| format!("{file:?}"))
            .collect();
        assert_eq!(
            names,
            [
                "mod:\"TEXTURES/a.dds\"",
                "maszyna:\"Textures/B.dds\"",
                "maszyna:\"textures/c.dds\""
            ]
            .map(|name| name.replace('"', ""))
        );
        assert_eq!(vfs.providers("textures/a.dds").len(), 2);
        assert_eq!(vfs.folders_in("").unwrap().count(), 1);
        let twins: Vec<_> = vfs
            .issues()
            .map(|(layer, issue)| (layer, issue.path.as_str()))
            .collect();
        assert_eq!(
            twins,
            [("maszyna", "textures/a.DDS"), ("maszyna", "Textures/b.dds")]
        );
    }
}
