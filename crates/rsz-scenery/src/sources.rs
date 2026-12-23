// SPDX-License-Identifier: MPL-2.0
//! Where a scenery is read from.

use std::io;

use rsz_text::{FileBytes, Files, MemoryFiles};
use rsz_vfs::Vfs;

use crate::world::{Packages, When};

/// A file open for reading in parts, so that a large one never has to lie in memory as a whole.
pub trait LargeFile: Send {
    /// How many bytes it has.
    fn size(&self) -> u64;

    /// The bytes from the place on. An error if there are fewer than asked for.
    fn read_at(&mut self, offset: u64, size: usize) -> io::Result<Vec<u8>>;
}

/// Opens files to be read in parts. The paths are those [`Files::open`] gets.
pub trait LargeFiles: Sync {
    /// Opens the file.
    fn open_large(&self, path: &str) -> io::Result<Box<dyn LargeFile>>;
}

impl LargeFile for rsz_vfs::VfsReader {
    fn size(&self) -> u64 {
        self.size()
    }

    fn read_at(&mut self, offset: u64, size: usize) -> io::Result<Vec<u8>> {
        self.read_range(offset, size).map_err(io::Error::other)
    }
}

impl LargeFiles for Vfs {
    fn open_large(&self, path: &str) -> io::Result<Box<dyn LargeFile>> {
        match self.open(path) {
            Ok(file) => Ok(Box::new(file)),
            Err(error) if error.is_missing() => Err(io::Error::new(io::ErrorKind::NotFound, error)),
            Err(error) => Err(io::Error::other(error)),
        }
    }
}

impl LargeFile for FileBytes {
    fn size(&self) -> u64 {
        self.len() as u64
    }

    fn read_at(&mut self, offset: u64, size: usize) -> io::Result<Vec<u8>> {
        let start = usize::try_from(offset).ok();
        start
            .and_then(|start| self.as_slice().get(start..start.checked_add(size)?))
            .map(<[u8]>::to_vec)
            .ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }
}

impl LargeFiles for MemoryFiles {
    fn open_large(&self, path: &str) -> io::Result<Box<dyn LargeFile>> {
        self.open(path)
            .map(|bytes| Box::new(bytes) as Box<dyn LargeFile>)
    }
}

/// Where a scenery is read from.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    /// The files, whole.
    pub files: &'a dyn Files,
    /// The same files in parts. Without them files of terrain are read whole, up to 400 MB each, and no terrain in the binary
    /// formats of the original.
    pub large: Option<&'a dyn LargeFiles>,
    /// Reads the maps from their packages, see [`world`](crate::world).
    pub packages: Option<Packages<'a>>,
}

impl<'a> Sources<'a> {
    /// All a [`Vfs`] can give: the files whole and in parts, and the packages where they are up to date.
    pub fn of_vfs(vfs: &'a Vfs) -> Self {
        Self {
            files: vfs,
            large: Some(vfs),
            packages: Some(Packages {
                listing: vfs,
                when: When::Current,
            }),
        }
    }

    /// Only whole files.
    pub fn whole(files: &'a dyn Files) -> Self {
        Self {
            files,
            large: None,
            packages: None,
        }
    }
}

/// The bytes of a file from the place on.
pub(crate) fn read_rest(file: &mut dyn LargeFile, offset: u64) -> io::Result<Vec<u8>> {
    let size = usize::try_from(file.size().saturating_sub(offset)).map_err(io::Error::other)?;
    file.read_at(offset, size)
}
