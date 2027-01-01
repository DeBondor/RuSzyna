// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/utilities.cpp
//! The one place the program writes to.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use directories::ProjectDirs;

use crate::error::{Error, Result};
use crate::file::{VfsReader, read_whole};
use crate::path::{VfsPath, fold};

/// Where the system wants the files of RuSzyna to be. Nothing is made by asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserLocations {
    /// Add-ons, saves, logs, pictures: large, and kept on this computer.
    pub data: PathBuf,
    /// Settings, which may follow the player to another computer.
    pub settings: PathBuf,
    /// What can be made again.
    pub cache: PathBuf,
}

impl UserLocations {
    /// The folders of the player who runs the program, `None` when the system doesn't say.
    pub fn of_player() -> Option<Self> {
        let folders = ProjectDirs::from("", "", "RuSzyna")?;
        let data = folders.data_local_dir().to_owned();
        let settings = folders.config_dir().to_owned();
        // macOS has one folder for both
        let settings = if settings == data {
            data.join("settings")
        } else {
            settings
        };
        Some(Self {
            data,
            settings,
            cache: folders.cache_dir().to_owned(),
        })
    }
}

/// A folder the program may write to, and the only way of writing this crate has. It can't overlap the installation, takes
/// the same checked names as [`Vfs`](crate::Vfs) and goes through no links, so no name leads a write out of it.
#[derive(Clone, Debug)]
pub struct UserDir {
    root: PathBuf,
}

/// Something in a [`UserDir`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserEntry {
    /// The name, without the folder.
    pub name: String,
    /// Whether it's a folder.
    pub is_folder: bool,
    /// The size in bytes, 0 for a folder.
    pub size: u64,
    /// When it was changed, if the file system knows.
    pub modified: Option<SystemTime>,
}

impl UserDir {
    /// Opens the folder, making it if it isn't there. `protected` are the folders nothing may be written to, first of all
    /// the installation of MaSzyna: the folder may neither lie in one of them nor contain one.
    pub fn open(root: &Path, protected: &[&Path]) -> Result<Self> {
        let folder = Self {
            root: std::path::absolute(root).map_err(Error::io(root))?,
        };
        for protected in protected {
            folder.check_apart_from(protected)?;
        }
        fs::create_dir_all(&folder.root).map_err(Error::io(&folder.root))?;
        Ok(folder)
    }

    /// An error if this folder overlaps `protected`.
    pub(crate) fn check_apart_from(&self, protected: &Path) -> Result<()> {
        let (ours, theirs) = (real_parts(&self.root)?, real_parts(protected)?);
        if ours.iter().zip(&theirs).all(|(a, b)| a == b) {
            return Err(Error::Protected {
                path: self.root.clone(),
                protected: protected.to_owned(),
            });
        }
        Ok(())
    }

    /// A folder in this one as a place of its own, made if it isn't there.
    pub fn subfolder(&self, path: &str) -> Result<Self> {
        Ok(Self {
            root: self.create_folder(path)?,
        })
    }

    /// The folder on the disk.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Where a file is on the disk, or would be, for libraries which open files themselves.
    pub fn disk_path(&self, path: &str) -> Result<PathBuf> {
        self.place(path, false)
    }

    /// Makes a folder and those it is in, and says where it is on the disk.
    pub fn create_folder(&self, path: &str) -> Result<PathBuf> {
        let place = self.place(path, true)?;
        match fs::create_dir(&place) {
            Err(error) if !place.is_dir() => Err(Error::io(place)(error)),
            _ => Ok(place),
        }
    }

    /// Whether the file or folder is there.
    pub fn exists(&self, path: &str) -> bool {
        self.place(path, false).is_ok_and(|place| place.exists())
    }

    /// The whole file, refused when it's larger than `limit` bytes.
    pub fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>> {
        read_whole(&self.place(path, false)?, limit)
    }

    /// Opens a file for reading piece by piece.
    pub fn open_file(&self, path: &str) -> Result<VfsReader> {
        VfsReader::open(self.place(path, false)?)
    }

    /// Writes a file, making the folders it is in. The new content takes the place of the old one only once it's all on the
    /// disk: a write which fails leaves the file as it was.
    pub fn write(&self, path: &str, content: &[u8]) -> Result<()> {
        let mut file = self.create(path)?;
        file.write_all(content).map_err(Error::io(&file.temporary))?;
        file.commit()
    }

    /// The same for a file written piece by piece. Without [`NewFile::commit`] nothing comes of it.
    pub fn create(&self, path: &str) -> Result<NewFile> {
        let target = self.file_place(path)?;
        for number in 0..1000 {
            let mut name = OsString::from(&target);
            name.push(format!(".{number}.tmp"));
            let temporary = PathBuf::from(name);
            match fs::File::create_new(&temporary) {
                Ok(file) => {
                    return Ok(NewFile {
                        file: Some(BufWriter::new(file)),
                        temporary,
                        target,
                    });
                }
                // another write of the same file, or what is left of one which was stopped
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(Error::io(temporary)(error)),
            }
        }
        Err(Error::io(target)(io::ErrorKind::AlreadyExists.into()))
    }

    /// Opens a file to write at its end, as a log is, making it and its folders if they aren't there.
    pub fn append(&self, path: &str) -> Result<fs::File> {
        let place = self.file_place(path)?;
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&place)
            .map_err(Error::io(place))
    }

    /// Deletes a file.
    pub fn remove_file(&self, path: &str) -> Result<()> {
        let place = self.place(path, false)?;
        fs::remove_file(&place).map_err(Error::io(place))
    }

    /// Deletes a folder with all it has. Links in it are deleted, not what they lead to.
    pub fn remove_folder(&self, path: &str) -> Result<()> {
        let place = self.file_place_known(path, false)?;
        fs::remove_dir_all(&place).map_err(Error::io(place))
    }

    /// What a folder has, by name. Links and names which aren't Unicode are left out.
    pub fn list(&self, path: &str) -> Result<Vec<UserEntry>> {
        let place = self.place(path, false)?;
        let mut entries = Vec::new();
        for entry in fs::read_dir(&place).map_err(Error::io(&place))? {
            let entry = entry.map_err(Error::io(&place))?;
            // a file deleted meanwhile
            let Ok(data) = entry.metadata() else {
                continue;
            };
            if let (Ok(name), false) = (entry.file_name().into_string(), data.is_symlink()) {
                let size = if data.is_dir() { 0 } else { data.len() };
                entries.push(UserEntry {
                    name,
                    is_folder: data.is_dir(),
                    size,
                    modified: data.modified().ok(),
                });
            }
        }
        entries.sort_by_cached_key(|entry| (fold(&entry.name), entry.name.clone()));
        Ok(entries)
    }

    fn file_place(&self, path: &str) -> Result<PathBuf> {
        self.file_place_known(path, true)
    }

    /// As `place`, for what can't be this folder itself.
    fn file_place_known(&self, path: &str, make: bool) -> Result<PathBuf> {
        let place = self.place(path, make)?;
        if place == self.root {
            let error = io::Error::new(
                io::ErrorKind::InvalidInput,
                "a name is expected, not the folder itself",
            );
            return Err(Error::io(place)(error));
        }
        Ok(place)
    }

    /// Where a path is on the disk: its parts as they are named there in any case, those missing as given. Makes the
    /// folders on the way if asked to.
    fn place(&self, path: &str, make: bool) -> Result<PathBuf> {
        let path = VfsPath::parse(path)?;
        let mut place = self.root.clone();
        let mut parts = path.split('/').filter(|part| !part.is_empty()).peekable();
        while let Some(part) = parts.next() {
            let folder = place.clone();
            place.push(part);
            let found = match fs::symlink_metadata(&place) {
                Ok(data) => Some(data),
                Err(error) if error.kind() == io::ErrorKind::NotFound => named_in_another_case(&folder, part)
                    .and_then(|cased| {
                        place = cased;
                        fs::symlink_metadata(&place).ok()
                    }),
                Err(error) => return Err(Error::io(place)(error)),
            };
            match found {
                Some(data) if data.is_symlink() => return Err(Error::Link(place)),
                Some(_) => {}
                None if make && parts.peek().is_some() => match fs::create_dir(&place) {
                    Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
                        return Err(Error::io(place)(error));
                    }
                    _ => {}
                },
                None => {}
            }
        }
        Ok(place)
    }
}

/// Where the file systems of Linux tell the cases apart, a file written as `Log.txt` is still found as `log.txt`.
fn named_in_another_case(folder: &Path, name: &str) -> Option<PathBuf> {
    let wanted = fold(name);
    let entries = fs::read_dir(folder).ok()?.flatten();
    let mut found: Vec<_> = entries
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| fold(name) == wanted)
        })
        .collect();
    found.sort_by_key(fs::DirEntry::file_name);
    found.first().map(fs::DirEntry::path)
}

/// The parts of a path without links and in lowercase, also when the end of it doesn't exist yet.
fn real_parts(path: &Path) -> Result<Vec<String>> {
    let whole = std::path::absolute(path).map_err(Error::io(path))?;
    let mut missing = Vec::new();
    let mut at = whole.as_path();
    let real = loop {
        match fs::canonicalize(at) {
            Ok(real) => break real,
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(Error::io(at)(error)),
            Err(error) => match (at.parent(), at.components().next_back()) {
                (Some(parent), Some(Component::Normal(name))) => {
                    missing.push(name.to_owned());
                    at = parent;
                }
                _ => return Err(Error::io(path)(error)),
            },
        }
    };
    let parts = real
        .components()
        .map(|part| part.as_os_str().to_owned())
        .chain(missing.into_iter().rev());
    Ok(parts.map(|part| fold(&part.to_string_lossy())).collect())
}

/// A file being written beside the one it will replace. Dropped without [`NewFile::commit`], it leaves nothing behind.
#[derive(Debug)]
pub struct NewFile {
    /// `None` once closed.
    file: Option<BufWriter<fs::File>>,
    temporary: PathBuf,
    target: PathBuf,
}

impl NewFile {
    /// Puts the file in its place, once it's whole on the disk.
    pub fn commit(mut self) -> Result<()> {
        if let Some(file) = self.file.take() {
            let file = file
                .into_inner()
                .map_err(|error| Error::io(&self.temporary)(error.into_error()))?;
            file.sync_all().map_err(Error::io(&self.temporary))?;
        }
        fs::rename(&self.temporary, &self.target).map_err(Error::io(&self.target))?;
        // nothing left to delete
        self.temporary.clear();
        Ok(())
    }

    fn file(&mut self) -> io::Result<&mut BufWriter<fs::File>> {
        self.file.as_mut().ok_or_else(|| io::ErrorKind::BrokenPipe.into())
    }
}

impl Write for NewFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file()?.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file()?.flush()
    }
}

impl Seek for NewFile {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.file()?.seek(position)
    }
}

impl Drop for NewFile {
    fn drop(&mut self) {
        // closed first: Windows doesn't delete an open file
        if let Some(file) = self.file.take() {
            drop(file.into_parts());
        }
        if !self.temporary.as_os_str().is_empty() {
            // a leftover does no harm, and there's nobody to tell
            let _ = fs::remove_file(&self.temporary);
        }
    }
}
