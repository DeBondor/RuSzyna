// SPDX-License-Identifier: MPL-2.0
use std::io;
use std::path::PathBuf;

use crate::path::PathError;

/// The result of everything here that can fail.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why something couldn't be found, read or written.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The name isn't one a file of the game can have.
    #[error(transparent)]
    Path(#[from] PathError),
    /// No layer has the file.
    #[error("no layer has the file \"{0}\"")]
    NotFound(String),
    /// No layer has the folder.
    #[error("no layer has the folder \"{0}\"")]
    NoFolder(String),
    /// The system refused to read or write.
    #[error("{}: {source}", .path.display())]
    Io {
        /// The file or folder on the disk.
        path: PathBuf,
        /// What the system said.
        source: io::Error,
    },
    /// The file is larger than the reader is ready to take into memory.
    #[error("{}: larger than the limit of {limit} bytes", .path.display())]
    TooLarge {
        /// The file on the disk.
        path: PathBuf,
        /// The limit, in bytes.
        limit: u64,
    },
    /// The layers can't be put on each other in this way.
    #[error("bad order of layers: {0}")]
    Layers(String),
    /// A layer has more files than any real one could.
    #[error("{}: more than {limit} files and folders", .path.display())]
    TooManyFiles {
        /// The folder of the layer.
        path: PathBuf,
        /// The limit.
        limit: usize,
    },
    /// The folder for the data of the player touches a folder nothing may be written to.
    #[error("{} can't hold data of the player: it overlaps {}", .path.display(), .protected.display())]
    Protected {
        /// The folder asked for.
        path: PathBuf,
        /// The folder it overlaps.
        protected: PathBuf,
    },
    /// A link in the folder of the player's data, which could lead a write anywhere.
    #[error("{}: a link, nothing is written through it", .0.display())]
    Link(PathBuf),
}

impl Error {
    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Error {
        let path = path.into();
        move |source| Error::Io { path, source }
    }

    /// Whether the file or folder simply isn't there.
    pub fn is_missing(&self) -> bool {
        match self {
            Error::NotFound(_) | Error::NoFolder(_) => true,
            Error::Io { source, .. } => source.kind() == io::ErrorKind::NotFound,
            _ => false,
        }
    }
}
