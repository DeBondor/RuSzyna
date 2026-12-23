// SPDX-License-Identifier: MPL-2.0
//! What there is on the disk, beyond the content of files.

use rsz_vfs::{Vfs, VfsFile};

use super::hash::file_time;

/// A file as the system knows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileState {
    /// In bytes.
    pub size: u64,
    /// When it was changed, as [`file_time`] counts. Without it the content is compared, which takes reading the file.
    pub time: Option<u64>,
}

/// Tells what files there are. Paths are from the folder of the game, with `/`, and their case doesn't matter.
pub trait Listing: Sync {
    /// The names of the folders in a folder. None if there is no such folder.
    fn folders(&self, folder: &str) -> Vec<String>;
    /// The names of the files in a folder.
    fn files(&self, folder: &str) -> Vec<String>;
    /// The size and the time of a file. `None` if it isn't there.
    fn state(&self, path: &str) -> Option<FileState>;
}

impl Listing for Vfs {
    fn folders(&self, folder: &str) -> Vec<String> {
        let folders = self.folders_in(folder).into_iter().flatten();
        folders.map(|folder| folder.file_name().to_owned()).collect()
    }

    fn files(&self, folder: &str) -> Vec<String> {
        let name = |file: VfsFile| file.path().file_name().to_owned();
        self.files_in(folder).into_iter().flatten().map(name).collect()
    }

    fn state(&self, path: &str) -> Option<FileState> {
        let stamp = self.file(path).ok()?.stamp().ok()?;
        Some(FileState {
            size: stamp.size,
            time: stamp.modified.map(file_time),
        })
    }
}
