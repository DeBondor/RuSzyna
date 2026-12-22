// SPDX-License-Identifier: MPL-2.0
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::path::{PathFault, VfsPath, join};
use crate::scan;

/// What a layer is, which decides how its folder is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LayerKind {
    /// The MaSzyna installation. Links in it are followed, since players keep parts of the game on other drives.
    Installation,
    /// An add-on. Links in it are left out: they could make any file of the computer a part of the game.
    Addon,
}

/// A folder to make a layer of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerSource {
    /// The name of the layer, unique among the layers of a view.
    pub id: String,
    /// What it is.
    pub kind: LayerKind,
    /// The folder on the disk which has `dynamic`, `scenery` and the others.
    pub root: PathBuf,
    /// Files and folders of the root to leave out.
    pub exclude: Vec<VfsPath>,
}

impl LayerSource {
    /// The installation of MaSzyna, under the id `maszyna`.
    pub fn installation(root: impl Into<PathBuf>) -> Self {
        Self {
            id: "maszyna".into(),
            kind: LayerKind::Installation,
            root: root.into(),
            exclude: Vec::new(),
        }
    }

    /// An installed add-on. Its description, `ruszyna.toml`, is left out: every add-on has its own, and none hides another.
    pub fn addon(id: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        let exclude = vec![VfsPath::trusted("ruszyna.toml".into())];
        Self {
            id: id.into(),
            kind: LayerKind::Addon,
            root: root.into(),
            exclude,
        }
    }
}

/// How to bring the index of a layer up to date.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// List only the folders the system says have changed. Finds files added, removed and renamed on NTFS and the file
    /// systems of Linux and macOS, but not on FAT and exFAT, which don't note it. Files changed in place keep their old size.
    Changed,
    /// List everything again.
    All,
}

/// Why a file or folder on the disk isn't in the index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueKind {
    /// No path of the game can name it.
    Name(PathFault),
    /// Its name isn't Unicode.
    NotUnicode,
    /// The system refused to list it; this is what it said.
    Unreadable(String),
    /// A link in an add-on.
    Link,
    /// A link to a folder it is in.
    LinkLoop,
    /// Another file of the same layer has the same name in another case. Only that one is visible.
    CaseTwin,
}

/// Something on the disk which isn't in the index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    /// Its path in the layer, for people to read.
    pub path: String,
    /// What is wrong.
    pub kind: IssueKind,
}

/// A folder as it was listed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Folder {
    /// The path in the layer as it is on the disk, with `/` between the parts.
    pub path: String,
    /// When the folder was last changed, nanoseconds since 1970; `None` when the listing is not to be used again.
    pub changed: Option<i64>,
    /// When it was listed, by the same clock.
    pub listed: i64,
    pub folders: Vec<SubFolder>,
    pub files: Vec<File>,
    pub issues: Vec<Issue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SubFolder {
    pub name: Box<str>,
    pub link: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct File {
    pub name: Box<str>,
    pub size: u64,
}

/// The index of one folder on the disk: what files it had when it was listed. It never changes; [`Layer::refresh`]
/// makes a new one.
#[derive(Debug)]
pub struct Layer {
    source: LayerSource,
    folders: Vec<Folder>,
    files: usize,
    listed: usize,
}

impl Layer {
    /// Lists the whole folder, on all the processors.
    pub fn scan(source: LayerSource) -> Result<Self> {
        scan::scan(source, None)
    }

    /// The index brought up to date.
    pub fn refresh(&self, how: Refresh) -> Result<Self> {
        let known = match how {
            Refresh::Changed => Some(self.folders.as_slice()),
            Refresh::All => None,
        };
        scan::scan(self.source.clone(), known)
    }

    pub(crate) fn new(source: LayerSource, folders: Vec<Folder>, listed: usize) -> Self {
        let files = folders.iter().map(|folder| folder.files.len()).sum();
        Self {
            source,
            folders,
            files,
            listed,
        }
    }

    /// The name of the layer.
    pub fn id(&self) -> &str {
        &self.source.id
    }

    /// What it is.
    pub fn kind(&self) -> LayerKind {
        self.source.kind
    }

    /// The folder on the disk. To be read only.
    pub fn root(&self) -> &Path {
        &self.source.root
    }

    /// What it was made of.
    pub fn source(&self) -> &LayerSource {
        &self.source
    }

    /// How many files it has.
    pub fn file_count(&self) -> usize {
        self.files
    }

    /// How many folders it has, itself among them.
    pub fn folder_count(&self) -> usize {
        self.folders.len()
    }

    /// The size of all its files, in bytes.
    pub fn total_size(&self) -> u64 {
        let files = self.folders.iter().flat_map(|folder| &folder.files);
        files.fold(0, |sum, file| sum.saturating_add(file.size))
    }

    /// How many folders had to be listed to make this index; the others were known from the one before.
    pub fn folders_listed(&self) -> usize {
        self.listed
    }

    /// What was found on the disk but left out of the index.
    pub fn issues(&self) -> impl Iterator<Item = &Issue> {
        self.folders.iter().flat_map(|folder| &folder.issues)
    }

    pub(crate) fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// The path of a file as it is on the disk, and its size when listed.
    pub(crate) fn file(&self, folder: u32, file: u32) -> (String, u64) {
        let folder = &self.folders[folder as usize];
        let file = &folder.files[file as usize];
        (join(&folder.path, &file.name), file.size)
    }
}
