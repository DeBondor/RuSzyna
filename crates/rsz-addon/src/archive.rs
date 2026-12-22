// SPDX-License-Identifier: MPL-2.0
//! Reading a `.zip` or a `.7z`. The names, sizes and kinds it gives are what the archive claims; who unpacks has to check
//! them.

use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::rc::Rc;

use sevenz_rust2::{BlockDecoder, Password};
use zip::ZipArchive;
use zip::result::ZipError;

use crate::error::{Error, Result};
use crate::limits::Limits;
use crate::names::{RawName, decode_all};

/// What an entry of an archive is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EntryKind {
    File,
    Folder,
    Link,
    /// Anything else a file system may have, and the order of a 7z to delete a file.
    Special,
}

/// An entry of an archive, as the archive describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub name: String,
    pub kind: EntryKind,
    /// Unpacked, in bytes.
    pub size: u64,
    pub crc: Option<u32>,
    pub encrypted: bool,
}

/// Who gets the content of an archive.
pub(crate) trait Visitor {
    /// A file which was asked for, by its index. Not all of it has to be read.
    fn file(&mut self, index: usize, content: &mut dyn Read) -> Result<()>;

    /// So many bytes were unpacked only to get to the next file, as in a 7z. An error stops the reading.
    fn skipped(&mut self, bytes: u64) -> Result<()>;
}

/// An open archive.
pub(crate) struct Archive {
    inner: Inner,
    pub entries: Vec<Entry>,
    /// Its own size, in bytes.
    pub packed: u64,
    /// Whether several entries have the very same name. A zip then gives only the last of them.
    pub repeated: bool,
    /// Whether several entries share their packed bytes.
    pub overlapping: bool,
}

enum Inner {
    Zip(ZipArchive<BufReader<Source>>),
    SevenZip {
        source: BufReader<Source>,
        archive: Box<sevenz_rust2::Archive>,
        memory_kb: usize,
    },
}

/// The file of the archive. While its list of files is read only so many bytes are given, or a hostile one could have
/// tens of millions of names.
struct Source {
    file: File,
    budget: Rc<Cell<u64>>,
}

const BUDGET_MESSAGE: &str = "the list of files is too long";

impl Read for Source {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read(buffer)?;
        let Some(left) = self.budget.get().checked_sub(count as u64) else {
            return Err(io::Error::other(BUDGET_MESSAGE));
        };
        self.budget.set(left);
        Ok(count)
    }
}

impl Seek for Source {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file.seek(position)
    }
}

/// The libraries which unpack are fed with hostile files, and a panic in them shouldn't take the launcher along.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(Error::Damaged("the unpacker couldn't make sense of it".into())))
}

impl Archive {
    pub fn open(path: &Path, limits: &Limits) -> Result<Self> {
        let mut file = File::open(path).map_err(Error::io(path))?;
        let data = file.metadata().map_err(Error::io(path))?;
        if !data.is_file() {
            return Err(Error::NotAnArchive);
        }
        let mut start = Vec::new();
        Read::by_ref(&mut file)
            .take(8)
            .read_to_end(&mut start)
            .map_err(Error::io(path))?;
        file.rewind().map_err(Error::io(path))?;

        let part = path.extension().is_some_and(is_part);
        let budget = Rc::new(Cell::new(u64::MAX));
        let source = |file| {
            let source = Source {
                file,
                budget: budget.clone(),
            };
            BufReader::with_capacity(64 << 10, source)
        };
        let opened = match start.as_slice() {
            _ if part => Err(Error::Part),
            // the second is that of an archive without files
            [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => {
                // a name of 60 letters and the 46 bytes of its entry, with some to spare
                budget.set((1 << 20) + limits.files as u64 * 250);
                let source = source(file);
                guarded(|| Self::open_zip(source, data.len(), &budget, limits))
            }
            // the mark of an archive cut into parts
            [b'P', b'K', 7, 8, ..] => Err(Error::Part),
            [b'7', b'z', 0xbc, 0xaf, 0x27, 0x1c, ..] => {
                let source = source(file);
                guarded(|| Self::open_7z(source, data.len(), limits))
            }
            [b'R', b'a', b'r', b'!', ..] => Err(Error::Rar),
            [b'M', b'Z', ..] => Err(Error::Program),
            _ => Err(Error::NotAnArchive),
        }?;
        if opened.entries.len() > limits.files {
            return Err(Error::TooManyFiles { limit: limits.files });
        }
        Ok(opened)
    }

    fn open_zip(source: BufReader<Source>, packed: u64, budget: &Cell<u64>, limits: &Limits) -> Result<Self> {
        let mut archive = ZipArchive::new(source).map_err(|error| match error {
            ZipError::Io(error) if error.to_string() == BUDGET_MESSAGE => {
                Error::TooManyFiles { limit: limits.files }
            }
            other => zip_error(other),
        })?;
        budget.set(u64::MAX);
        let mut entries = Vec::with_capacity(archive.len());
        let mut names = Vec::with_capacity(archive.len());
        for index in 0..archive.len() {
            let entry = archive.by_index_data(index).map_err(zip_error)?;
            let name = entry.name_raw();
            let kind = match file_type(entry.external_attributes()) {
                EntryKind::File if name.ends_with(b"/") || name.ends_with(b"\\") => EntryKind::Folder,
                other => other,
            };
            names.push(RawName::Bytes(name.to_vec()));
            entries.push(Entry {
                name: String::new(),
                kind,
                size: entry.size(),
                crc: Some(entry.crc32()),
                encrypted: entry.encrypted(),
            });
        }
        for (entry, name) in entries.iter_mut().zip(decode_all(names)) {
            entry.name = name;
        }
        // needs every local header, of which there are none too many by now
        let overlapping =
            entries.len() <= limits.files && archive.has_overlapping_files().map_err(zip_error)?;
        Ok(Self {
            entries,
            packed,
            repeated: archive.has_duplicate_names(),
            overlapping,
            inner: Inner::Zip(archive),
        })
    }

    fn open_7z(mut source: BufReader<Source>, packed: u64, limits: &Limits) -> Result<Self> {
        /// For the list of files. That of the whole game takes a tenth of it.
        const HEADER_KB: usize = 512 << 10;
        let archive =
            sevenz_rust2::Archive::read_with_memory_limit(&mut source, &Password::empty(), HEADER_KB)
                .map_err(seven_error)?;
        let names = archive.files.iter().map(|file| RawName::Text(file.name.clone()));
        let names = decode_all(names.collect());
        let mut entries = Vec::with_capacity(names.len());
        for (index, (file, name)) in archive.files.iter().zip(names).enumerate() {
            let attributes = if file.has_windows_attributes {
                file.windows_attributes
            } else {
                0
            };
            let kind = match file_type(attributes) {
                _ if file.is_anti_item => EntryKind::Special,
                EntryKind::File if file.is_directory => EntryKind::Folder,
                other => other,
            };
            entries.push(Entry {
                name,
                kind,
                size: file.size,
                crc: file.has_crc.then_some(file.crc as u32),
                encrypted: archive.is_file_encrypted(index),
            });
        }
        let mut names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        names.sort_unstable();
        Ok(Self {
            repeated: names.windows(2).any(|pair| pair[0] == pair[1]),
            entries,
            packed,
            overlapping: false,
            inner: Inner::SevenZip {
                source,
                archive: Box::new(archive),
                memory_kb: usize::try_from(limits.memory >> 10).unwrap_or(usize::MAX >> 10),
            },
        })
    }

    /// Whether getting to a file takes unpacking those before it.
    pub fn is_solid(&self) -> bool {
        matches!(&self.inner, Inner::SevenZip { archive, .. } if archive.is_solid)
    }

    /// Gives the content of the entries `wanted` says yes to, in the order they are packed in, which is the quickest.
    pub fn read(&mut self, wanted: &dyn Fn(usize) -> bool, visitor: &mut dyn Visitor) -> Result<()> {
        let entries = &self.entries;
        let wanted = |index: usize| {
            wanted(index)
                && entries
                    .get(index)
                    .is_some_and(|entry| entry.kind == EntryKind::File && !entry.encrypted)
        };
        match &mut self.inner {
            Inner::Zip(archive) => guarded(|| read_zip(archive, &wanted, visitor)),
            Inner::SevenZip {
                source,
                archive,
                memory_kb,
            } => guarded(|| read_7z(source, archive, *memory_kb, &wanted, visitor)),
        }
    }
}

fn read_zip(
    archive: &mut ZipArchive<BufReader<Source>>,
    wanted: &dyn Fn(usize) -> bool,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let mut order = Vec::new();
    for index in (0..archive.len()).filter(|&index| wanted(index)) {
        let entry = archive.by_index_data(index).map_err(zip_error)?;
        order.push((entry.header_start(), index));
    }
    order.sort_unstable();
    for (_, index) in order {
        let mut file = archive.by_index(index).map_err(zip_error)?;
        visitor.file(index, &mut file)?;
    }
    Ok(())
}

fn read_7z(
    source: &mut BufReader<Source>,
    archive: &sevenz_rust2::Archive,
    memory_kb: usize,
    wanted: &dyn Fn(usize) -> bool,
    visitor: &mut dyn Visitor,
) -> Result<()> {
    let password = Password::empty();
    // files packed together form a block, which can only be unpacked from its beginning
    for block in 0..archive.blocks.len() {
        let of_block = |index: &usize| archive.stream_map.file_block_index.get(*index) == Some(&Some(block));
        let first = archive.stream_map.block_first_file_index.get(block);
        let Some(&first) = first else { continue };
        let last = (first..archive.files.len())
            .take_while(|index| of_block(index))
            .filter(|&index| wanted(index))
            .last();
        let Some(last) = last else { continue };

        let mut index = first;
        let mut failure = None;
        let decoder = BlockDecoder::new_with_memory_limit(1, memory_kb, block, archive, &password, source);
        let result = decoder.for_each_entries(&mut |_, content| {
            let this = index;
            index += 1;
            let visited = if wanted(this) {
                visitor.file(this, content)
            } else {
                skip(content, visitor)
            };
            if let Err(error) = visited {
                failure = Some(error);
                return Err(sevenz_rust2::Error::Other("stopped".into()));
            }
            Ok(this < last)
        });
        if let Some(error) = failure {
            return Err(error);
        }
        result.map_err(seven_error)?;
    }
    // empty files are in no block
    for index in (0..archive.files.len()).filter(|&index| wanted(index)) {
        if archive.stream_map.file_block_index.get(index) == Some(&None) {
            visitor.file(index, &mut io::empty())?;
        }
    }
    Ok(())
}

fn skip(content: &mut dyn Read, visitor: &mut dyn Visitor) -> Result<()> {
    let mut buffer = vec![0; 64 << 10];
    loop {
        match content.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => visitor.skipped(count as u64)?,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(damaged("", &error)),
        }
    }
}

/// The kind of a file by the attributes a zip and a 7z have: those of Windows below, the mode of Unix above.
fn file_type(attributes: u32) -> EntryKind {
    const REPARSE_POINT: u32 = 0x400;
    const FOLDER: u32 = 0x10;
    match (attributes >> 16) & 0xf000 {
        0xa000 => EntryKind::Link,
        0x4000 => EntryKind::Folder,
        0 if attributes & REPARSE_POINT != 0 => EntryKind::Link,
        0 if attributes & FOLDER != 0 => EntryKind::Folder,
        0 | 0x8000 => EntryKind::File,
        _ => EntryKind::Special,
    }
}

/// `.001` and the like.
fn is_part(extension: &std::ffi::OsStr) -> bool {
    let extension = extension.to_string_lossy().to_ascii_lowercase();
    let number = extension.strip_prefix('z').unwrap_or(&extension);
    (2..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
}

/// What reading a packed file failed with, as an error of the archive.
pub(crate) fn damaged(name: &str, error: &io::Error) -> Error {
    match error.get_ref().and_then(|inner| inner.downcast_ref()) {
        Some(sevenz_rust2::Error::MaxMemLimited { .. }) => Error::Memory,
        _ if name.is_empty() => Error::Damaged(error.to_string()),
        _ => Error::Damaged(format!("{}: {error}", crate::names::shown(name))),
    }
}

fn zip_error(error: ZipError) -> Error {
    match error {
        ZipError::UnsupportedArchive(what) => Error::Unsupported(what.into()),
        ZipError::CompressionMethodNotSupported(method) => Error::Unsupported(format!("method {method}")),
        ZipError::InvalidPassword => Error::Encrypted,
        other => Error::Damaged(other.to_string()),
    }
}

fn seven_error(error: sevenz_rust2::Error) -> Error {
    use sevenz_rust2::Error as Seven;
    match error {
        Seven::MaxMemLimited { .. } => Error::Memory,
        Seven::PasswordRequired | Seven::MaybeBadPassword(_) => Error::Encrypted,
        Seven::UnsupportedCompressionMethod(method) => Error::Unsupported(method),
        Seven::Unsupported(what) => Error::Unsupported(what.into()),
        Seven::ExternalUnsupported => Error::Unsupported("external streams".into()),
        Seven::UnsupportedVersion { major, minor } => Error::Unsupported(format!("version {major}.{minor}")),
        Seven::EntryLimitExceeded { max, .. } => Error::TooManyFiles { limit: max },
        Seven::Io(error, _) => Error::Damaged(error.to_string()),
        Seven::ChecksumVerificationFailed | Seven::NextHeaderCrcMismatch => {
            Error::Damaged("wrong checksum".into())
        }
        Seven::Other(what) => Error::Damaged(what.into()),
        other => Error::Damaged(format!("{other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_by_attributes() {
        for (attributes, kind) in [
            (0, EntryKind::File),
            (0x20, EntryKind::File),
            (0x10, EntryKind::Folder),
            (0x400, EntryKind::Link),
            (0o100_644 << 16, EntryKind::File),
            (0o040_755 << 16, EntryKind::Folder),
            (0o120_777 << 16, EntryKind::Link),
            // p7zip sets both halves
            ((0o120_777 << 16) | 0x8000 | 0x20, EntryKind::Link),
            (0o010_644 << 16, EntryKind::Special),
            (0o020_644 << 16, EntryKind::Special),
        ] {
            assert_eq!(file_type(attributes), kind, "{attributes:x}");
        }
    }

    #[test]
    fn parts_of_archives() {
        for (extension, part) in [
            ("001", true),
            ("z01", true),
            ("Z12", true),
            ("zip", false),
            ("7z", false),
        ] {
            assert_eq!(is_part(extension.as_ref()), part, "{extension}");
        }
    }
}
