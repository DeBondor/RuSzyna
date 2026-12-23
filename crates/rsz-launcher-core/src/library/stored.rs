// SPDX-License-Identifier: MPL-2.0
//! The files of sceneries which are kept beside the world packages when the files themselves are gone. A file which is there
//! always goes before a kept one.

use std::io;

use rsz_scenery::ScenarioIndex;
use rsz_scenery::world::StoredFiles;
use rsz_text::{FileBytes, Files};
use rsz_vfs::{Vfs, VfsFile, VfsPath};

/// The files of the game as [`Files`], none of them larger than a limit: a list needs no terrain.
struct Small<'v> {
    vfs: &'v Vfs,
    limit: u64,
}

impl Files for Small<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let found = self.vfs.find(path);
        let file = found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, path.to_owned()))?;
        if file.indexed_size() > self.limit {
            return Err(io::Error::other(format!("{path} is too large")));
        }
        file.read_limited(self.limit)
            .map(FileBytes::new)
            .map_err(io::Error::other)
    }
}

/// The path of a file of a scenery, by the name an include has for it.
fn place(name: &str) -> Option<VfsPath> {
    VfsPath::parse("scenery").ok()?.resolve(name).ok()
}

/// The file itself, or the one its text is kept in.
pub(crate) fn find(vfs: &Vfs, name: &str) -> Option<VfsFile> {
    let path = place(name)?;
    vfs.find(path.as_str()).or_else(|| {
        let name = path.key().strip_prefix("scenery/")?;
        vfs.find(&format!("scenery/source/files/{name}.eu07"))
    })
}

/// The text of a file of a scenery: its own, or what is kept of it. `None` when there is nothing, or it is over the limit.
pub(crate) fn read(vfs: &Vfs, name: &str, limit: u64) -> Option<Vec<u8>> {
    let path = place(name)?;
    let files = Small { vfs, limit };
    let bytes = StoredFiles::new(&files).open(path.key()).ok()?;
    Some(bytes.as_slice().to_vec())
}

/// The same for a file a scenario includes, of which its index may have a copy.
pub(crate) fn read_included(vfs: &Vfs, scenario: &str, name: &str, limit: u64) -> Option<Vec<u8>> {
    read(vfs, name, limit).or_else(|| {
        let index = ScenarioIndex::read(&Small { vfs, limit }, scenario).ok()??;
        let wanted = place(name)?;
        let is_it = |file: &str| place(file).is_some_and(|path| path.key() == wanted.key());
        let text = index.texts.into_iter().find(|text| is_it(&text.file))?;
        Some(text.bytes)
    })
}

/// What a list shows of a scenario whose file is gone: its index, or one made from what is kept.
pub(crate) fn index(vfs: &Vfs, scenario: &str, limit: u64) -> Option<ScenarioIndex> {
    let files = Small { vfs, limit };
    // a damaged index, or one of a later version, is as good as none
    if let Ok(Some(index)) = ScenarioIndex::read(&files, scenario) {
        return Some(index);
    }
    // the faults of the content are the business of the check, not of a list
    let faults = rsz_text::Diagnostics::default();
    ScenarioIndex::make(&StoredFiles::new(&files), scenario, &faults).ok()
}
