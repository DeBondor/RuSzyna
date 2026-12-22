// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/wholefile.cpp
//! Reading the files of the layers.

use std::fmt;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use crate::error::{Error, Result};
use crate::layer::Layer;
use crate::path::{VfsPath, on_disk};

/// The largest file read whole unless asked otherwise: 1 GiB. Larger ones are for [`VfsFile::open`].
pub const WHOLE_FILE_LIMIT: u64 = 1 << 30;
/// Terrains are read through in one go, where the usual 8 KiB would mean many small reads.
const BUFFER: usize = 256 * 1024;

/// A file one of the layers has. Cheap to clone and to send to another thread.
#[derive(Clone)]
pub struct VfsFile {
    layer: Arc<Layer>,
    folder: u32,
    file: u32,
}

/// The size and the time of the last change of a file, asked of the system: what a cache made from the file is checked by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    /// In bytes.
    pub size: u64,
    /// When it was changed, if the file system knows.
    pub modified: Option<SystemTime>,
}

impl VfsFile {
    pub(crate) fn new(layer: Arc<Layer>, folder: u32, file: u32) -> Self {
        Self { layer, folder, file }
    }

    /// Its path in the case it has on the disk.
    pub fn path(&self) -> VfsPath {
        VfsPath::trusted(self.layer.file(self.folder, self.file).0)
    }

    /// The layer it is in.
    pub fn layer(&self) -> &Arc<Layer> {
        &self.layer
    }

    /// Its size when the layer was listed, in bytes. For totals and progress; [`VfsFile::stamp`] is exact.
    pub fn indexed_size(&self) -> u64 {
        self.layer.file(self.folder, self.file).1
    }

    /// Where it is on the disk, for messages and for libraries which open files themselves. To be read only.
    pub fn disk_path(&self) -> PathBuf {
        on_disk(self.layer.root(), &self.layer.file(self.folder, self.file).0)
    }

    /// Its size and time as they are now.
    pub fn stamp(&self) -> Result<FileStamp> {
        let path = self.disk_path();
        let data = fs::metadata(&path).map_err(Error::io(path))?;
        Ok(FileStamp {
            size: data.len(),
            modified: data.modified().ok(),
        })
    }

    /// The whole file. One larger than [`WHOLE_FILE_LIMIT`] is refused.
    pub fn read(&self) -> Result<Vec<u8>> {
        self.read_limited(WHOLE_FILE_LIMIT)
    }

    /// The whole file, refused when it's larger than `limit` bytes.
    pub fn read_limited(&self, limit: u64) -> Result<Vec<u8>> {
        read_whole(&self.disk_path(), limit)
    }

    /// Opens the file for reading piece by piece.
    pub fn open(&self) -> Result<VfsReader> {
        VfsReader::open(self.disk_path())
    }

    /// Whether both have the same bytes, in which case it doesn't matter which one hides the other.
    pub fn same_content(&self, other: &VfsFile) -> Result<bool> {
        let (mut a, mut b) = (self.open()?, other.open()?);
        if a.size() != b.size() {
            return Ok(false);
        }
        loop {
            let left = a.fill_buf().map_err(Error::io(self.disk_path()))?;
            let right = b.fill_buf().map_err(Error::io(other.disk_path()))?;
            let count = left.len().min(right.len());
            if count == 0 {
                return Ok(left.len() == right.len());
            }
            if left[..count] != right[..count] {
                return Ok(false);
            }
            a.consume(count);
            b.consume(count);
        }
    }
}

impl PartialEq for VfsFile {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.layer, &other.layer) && (self.folder, self.file) == (other.folder, other.file)
    }
}

impl Eq for VfsFile {}

impl fmt::Debug for VfsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.layer.id(), self.path())
    }
}

/// Reads a file whole with one large read, refused when it's larger than `limit` bytes.
pub(crate) fn read_whole(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let too_large = || Error::TooLarge {
        path: path.to_owned(),
        limit,
    };
    let file = open_file(path)?;
    let size = file.metadata().map_err(Error::io(path))?.len();
    if size > limit {
        return Err(too_large());
    }
    let mut content = Vec::new();
    let wanted = usize::try_from(size).map_err(|_| too_large())?;
    content.try_reserve_exact(wanted).map_err(|_| too_large())?;
    // the file may have grown since it was measured
    file.take(limit.saturating_add(1))
        .read_to_end(&mut content)
        .map_err(Error::io(path))?;
    if content.len() as u64 > limit {
        return Err(too_large());
    }
    Ok(content)
}

fn open_file(path: &Path) -> Result<fs::File> {
    let file = fs::File::open(path).map_err(Error::io(path))?;
    // Linux opens a folder as a file
    if !file.metadata().map_err(Error::io(path))?.is_file() {
        return Err(Error::io(path)(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a file",
        )));
    }
    Ok(file)
}

/// A file opened for reading through a buffer. Doesn't give out the file itself, whose permissions and times could be
/// changed even though it's opened for reading only.
#[derive(Debug)]
pub struct VfsReader {
    path: PathBuf,
    size: u64,
    inner: BufReader<fs::File>,
}

impl VfsReader {
    pub(crate) fn open(path: PathBuf) -> Result<Self> {
        let file = open_file(&path)?;
        let size = file.metadata().map_err(Error::io(&path))?.len();
        let buffer = usize::try_from(size).unwrap_or(BUFFER).clamp(1, BUFFER);
        Ok(Self {
            path,
            size,
            inner: BufReader::with_capacity(buffer, file),
        })
    }

    /// The size of the file when it was opened, in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The `size` bytes from `offset` on. A range the file doesn't have is an error, found before any memory is taken.
    pub fn read_range(&mut self, offset: u64, size: usize) -> Result<Vec<u8>> {
        let end = offset.checked_add(size as u64);
        if end.is_none_or(|end| end > self.size) {
            let what = format!("no {size} bytes at {offset}, the file has {}", self.size);
            return Err(Error::io(&self.path)(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                what,
            )));
        }
        let mut content = Vec::new();
        content.try_reserve_exact(size).map_err(|_| Error::TooLarge {
            path: self.path.clone(),
            limit: size as u64,
        })?;
        content.resize(size, 0);
        self.inner
            .seek(SeekFrom::Start(offset))
            .map_err(Error::io(&self.path))?;
        self.inner
            .read_exact(&mut content)
            .map_err(Error::io(&self.path))?;
        Ok(content)
    }
}

impl Read for VfsReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buffer)
    }
}

impl BufRead for VfsReader {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.inner.fill_buf()
    }
    fn consume(&mut self, count: usize) {
        self.inner.consume(count);
    }
}

impl Seek for VfsReader {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.inner.seek(position)
    }
}
