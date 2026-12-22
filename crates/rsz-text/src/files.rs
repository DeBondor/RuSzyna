// SPDX-License-Identifier: MPL-2.0
//! Where the reader gets its files from.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::ops::Range;
use std::sync::Arc;

/// The bytes of a file, or a part of them: a vector, a memory map, or anything else which gives a slice. Clones share them.
#[derive(Clone)]
pub struct FileBytes {
    data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    range: Range<usize>,
}

impl FileBytes {
    /// Wraps whatever holds the bytes. A file of hundreds of megabytes is best given as a memory map.
    pub fn new(data: impl AsRef<[u8]> + Send + Sync + 'static) -> Self {
        let range = 0..data.as_ref().len();
        Self {
            data: Arc::new(data),
            range,
        }
    }

    /// The bytes.
    pub fn as_slice(&self) -> &[u8] {
        (*self.data).as_ref().get(self.range.clone()).unwrap_or_default()
    }

    /// A part of the bytes, cut to what there is.
    pub fn slice(&self, part: Range<usize>) -> Self {
        let start = self.range.start.saturating_add(part.start).min(self.range.end);
        let end = self
            .range
            .start
            .saturating_add(part.end)
            .clamp(start, self.range.end);
        Self {
            data: Arc::clone(&self.data),
            range: start..end,
        }
    }

    /// The number of the bytes.
    pub fn len(&self) -> usize {
        self.range.len()
    }

    /// There are none.
    pub fn is_empty(&self) -> bool {
        self.range.is_empty()
    }
}

impl fmt::Debug for FileBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileBytes({} bytes)", self.len())
    }
}

/// Opens the files for a reader. The virtual file system implements it.
pub trait Files {
    /// The bytes of the file. The path is the folder given to the reader and the name of the file as the text has it, with
    /// `/` between the folders. It comes from a file somebody else wrote: it may be of any case, hold `..` or be absolute, and
    /// what of that is allowed is for the implementation to say.
    fn open(&self, path: &str) -> io::Result<FileBytes>;
}

impl<F: Files + ?Sized> Files for &F {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        (**self).open(path)
    }
}

/// No files at all, for a text which includes nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoFiles;

impl Files for NoFiles {
    fn open(&self, _path: &str) -> io::Result<FileBytes> {
        Err(io::ErrorKind::NotFound.into())
    }
}

/// Files kept in memory, for tests and for texts made by the program. Names are compared without regard to case.
#[derive(Clone, Debug, Default)]
pub struct MemoryFiles(HashMap<String, FileBytes>);

impl MemoryFiles {
    /// Adds a file, or replaces the one of that name.
    pub fn insert(&mut self, path: &str, content: impl AsRef<[u8]>) {
        self.0
            .insert(path.to_lowercase(), FileBytes::new(content.as_ref().to_vec()));
    }
}

impl Files for MemoryFiles {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        self.0
            .get(&path.to_lowercase())
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_never_leave_the_bytes() {
        let bytes = FileBytes::new(b"0123456789".to_vec());
        let middle = bytes.slice(2..6);
        assert_eq!(middle.as_slice(), b"2345");
        assert_eq!(middle.slice(1..100).as_slice(), b"345");
        assert_eq!(middle.slice(50..usize::MAX).as_slice(), b"");
        let backwards = std::ops::Range { start: 3, end: 1 };
        assert!(middle.slice(backwards).is_empty());
    }

    #[test]
    fn memory_files_ignore_case() {
        let mut files = MemoryFiles::default();
        files.insert("Dir/Łódź.INC", "x");
        assert_eq!(files.open("dir/łódź.inc").unwrap().as_slice(), b"x");
        assert_eq!(files.open("other").unwrap_err().kind(), io::ErrorKind::NotFound);
    }
}
