// SPDX-License-Identifier: MPL-2.0
//! The files a screen reads: its script, and what is in the folder of the script and below.

use std::path::PathBuf;
use std::sync::Arc;

use rsz_vfs::Vfs;

use super::MAX_FILE;
use crate::files::{is_safe_relative_path, read_file};
use crate::lua::host::decode;

/// Where the files of the screens come from: the folder of the game with its add-ons.
pub trait ScreenFiles: Send + Sync {
    /// The file of the path from the folder of the game, which has been checked: it is relative and doesn't lead out. Nothing
    /// for one which isn't there, isn't a file, or is larger than `limit` bytes.
    fn read(&self, path: &str, limit: u64) -> Option<Vec<u8>>;
}

impl ScreenFiles for Vfs {
    fn read(&self, path: &str, limit: u64) -> Option<Vec<u8>> {
        self.find(path)
            .filter(|file| file.indexed_size() <= limit)?
            .read_limited(limit)
            .ok()
    }
}

/// The files of a folder on the disk.
#[derive(Clone, Debug)]
pub struct FolderFiles(PathBuf);

impl FolderFiles {
    /// Those of this folder.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self(folder.into())
    }
}

impl ScreenFiles for FolderFiles {
    fn read(&self, path: &str, limit: u64) -> Option<Vec<u8>> {
        read_file(&self.0, path, limit)
    }
}

/// A script and the folder it reads from.
#[derive(Clone)]
pub(super) struct ScriptPlace {
    files: Arc<dyn ScreenFiles>,
    /// The path of the script.
    pub script: String,
    /// The path of its folder, with the `/` at its end.
    pub folder: String,
}

impl ScriptPlace {
    pub fn new(files: Arc<dyn ScreenFiles>, script: &str) -> Self {
        let folder = script.rfind(['/', '\\']).map_or("", |at| &script[..=at]);
        Self {
            files,
            script: script.to_owned(),
            folder: folder.to_owned(),
        }
    }

    pub fn read_script(&self) -> Option<Vec<u8>> {
        self.checked(&self.script)
    }

    /// A file below the folder of the script.
    pub fn read(&self, path: &[u8]) -> Option<Vec<u8>> {
        let path = decode(path);
        if !is_safe_relative_path(&path) {
            return None;
        }
        self.checked(&format!("{}{path}", self.folder))
    }

    fn checked(&self, path: &str) -> Option<Vec<u8>> {
        is_safe_relative_path(path)
            .then(|| self.files.read(path, MAX_FILE))
            .flatten()
    }
}
