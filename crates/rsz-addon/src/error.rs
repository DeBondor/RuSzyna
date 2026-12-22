// SPDX-License-Identifier: MPL-2.0
use std::io;
use std::path::PathBuf;

use crate::fault::Fault;
use crate::message::{Language, Message};

/// The result of everything here that can fail.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why an add-on couldn't be read, installed or changed. [`Error::message`] gives the text for the player.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The system refused to read or write.
    Io {
        /// The file or folder on the disk.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// The folder of the add-ons couldn't be used.
    Vfs(rsz_vfs::Error),
    /// Neither a zip nor a 7z.
    NotAnArchive,
    /// A RAR archive, which can't be read here.
    Rar,
    /// A program, as an archive which unpacks itself is. It isn't run.
    Program,
    /// One of the parts an archive was cut into.
    Part,
    /// A 7z whose list of files is encrypted.
    Encrypted,
    /// The archive is broken or was not downloaded whole. What the reader said.
    Damaged(String),
    /// The archive is packed in a way which isn't supported. What the reader said.
    Unsupported(String),
    /// The archive asks for more memory than allowed.
    Memory,
    /// More files than allowed.
    TooManyFiles {
        /// The limit.
        limit: usize,
    },
    /// The archive has faults it isn't installed with.
    Refused(Vec<Fault>),
    /// A program under the name of something else, found when unpacking.
    HiddenProgram(String),
    /// It has scripts, and nobody said what to do with them.
    Scripts {
        /// How many.
        count: usize,
    },
    /// Not enough space on the disk.
    Space {
        /// What is needed, in bytes.
        needed: u64,
        /// What there is, in bytes.
        free: u64,
    },
    /// The archive isn't the one the plan was made of.
    ArchiveChanged,
    /// The game has every file of the add-on already.
    NothingNew,
    /// The player stopped it.
    Cancelled,
    /// Another program is changing the add-ons.
    Busy,
    /// The state was written by a newer version of RuSzyna.
    NewerState {
        /// The version of the format.
        version: u32,
    },
    /// No add-on has this id.
    UnknownAddon(String),
    /// The id can't be used.
    BadId(String),
    /// There's no such version to go back to.
    NoSuchPackage(String),
    /// The new order doesn't have every add-on exactly once.
    BadOrder,
    /// A file of an installed add-on describing it is broken.
    BrokenPackage {
        /// The file on the disk.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Error {
        let path = path.into();
        move |source| Error::Io { path, source }
    }

    /// The text for the player.
    pub fn message(&self) -> Message {
        let message = |key| Message::new(key);
        match self {
            Error::Io { path, source } => message("addon.error.io")
                .with("path", path.display())
                .with("reason", source),
            Error::Vfs(error) => message("addon.error.folder").with("reason", error),
            Error::NotAnArchive => message("addon.error.not_an_archive"),
            Error::Rar => message("addon.error.rar"),
            Error::Program => message("addon.error.program"),
            Error::Part => message("addon.error.part"),
            Error::Encrypted => message("addon.error.encrypted"),
            Error::Damaged(reason) => message("addon.error.damaged").with("reason", reason),
            Error::Unsupported(reason) => message("addon.error.unsupported").with("reason", reason),
            Error::Memory => message("addon.error.memory"),
            Error::TooManyFiles { limit } => message("addon.error.too_many_files").with("limit", limit),
            Error::Refused(faults) => {
                let first = faults.first().map(|fault| fault.message());
                let mut text = message("addon.error.refused").with("count", faults.len());
                text.inner = first.map(Box::new);
                text
            }
            Error::HiddenProgram(path) => message("addon.error.hidden_program").with("path", path),
            Error::Scripts { count } => message("addon.error.scripts").with("count", count),
            Error::Space { needed, free } => message("addon.error.space")
                .with("needed", megabytes(*needed))
                .with("free", megabytes(*free)),
            Error::ArchiveChanged => message("addon.error.archive_changed"),
            Error::NothingNew => message("addon.error.nothing_new"),
            Error::Cancelled => message("addon.error.cancelled"),
            Error::Busy => message("addon.error.busy"),
            Error::NewerState { version } => message("addon.error.newer_state").with("version", version),
            Error::UnknownAddon(id) => message("addon.error.unknown_addon").with("id", id),
            Error::BadId(id) => message("addon.error.bad_id").with("id", id),
            Error::NoSuchPackage(id) => message("addon.error.no_such_package").with("id", id),
            Error::BadOrder => message("addon.error.bad_order"),
            Error::BrokenPackage { path, reason } => message("addon.error.broken_package")
                .with("path", path.display())
                .with("reason", reason),
        }
    }
}

/// Bytes in megabytes, rounded up.
pub(crate) fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1 << 20)
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message().text(Language::English))
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            Error::Vfs(error) => Some(error),
            _ => None,
        }
    }
}

impl From<rsz_vfs::Error> for Error {
    fn from(error: rsz_vfs::Error) -> Self {
        match error {
            rsz_vfs::Error::Io { path, source } => Error::Io { path, source },
            other => Error::Vfs(other),
        }
    }
}
