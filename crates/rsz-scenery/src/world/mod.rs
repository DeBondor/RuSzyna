// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsource.cpp, docs/world-format-eu07.md
//! The world packages of the newer versions of the original: maps of sceneries kept as text cut by regions, packed.
//!
//! A scenario (a `.scn` file) includes the files of its map. A package stands for a run of such includes. It is a folder
//! named after the first of them, `scenery/source/l053.1a2b3c4d.eu07/` for `include l053.scm end ...`, and has all the
//! statements of the map in the syntax of `.scn`, with what moves them written out. Beside the packages there are
//!
//! - `source/prefabs/`: the templates (`.inc`) the packages use, by their content, see [`Template`];
//! - `source/files/`: other files of the scenery, for the time when they aren't there, see [`StoredFiles`], and scenarios
//!   without the text of their packages;
//! - `source/*.scenario.eu07`: what a launcher shows of a scenario, see [`ScenarioIndex`](crate::ScenarioIndex).
//!
//! [`read_packaged`](crate::read_packaged) reads a scenery through its packages and gives the same as
//! [`read`](crate::read) gives from the text files. Whether a package may be read in place of the includes is decided at
//! each of them, by [`Packages`]:
//!
//! - the text there has to be the one the package stands for, line ends aside;
//! - the rotation, the origin and the scale there have to be those it was made with, to the bit;
//! - the files of the map have to be as they were when it was made; or, if none of them is there, the package is all there
//!   is of the map.
//!
//! ```no_run
//! use rsz_scenery::world::{Packages, When};
//! use rsz_scenery::{Options, Scenery};
//!
//! # fn show(vfs: rsz_vfs::Vfs) -> Result<(), rsz_scenery::Error> {
//! let diagnostics = rsz_text::Diagnostics::default();
//! let packages = Packages { listing: &vfs, when: When::Current };
//! let scenery = Scenery::read_packaged(&vfs, "l053.scn", &Options::default(), &packages, &diagnostics)?;
//! # Ok(())
//! # }
//! ```
//!
//! Files with the extension `.eu07` which lie beside the sceneries, not in `source/`, are caches of the original and have
//! nothing to do with packages.
//!
//! Nothing is written here. Packages are made by the original, from the text files or with its editor.

use std::io;

use rsz_text::{FileBytes, Files};

mod binary;
mod hash;
mod listing;
mod package;
mod stored;
mod substitute;
mod template;

pub use binary::Kind;
pub use hash::{Stamp, file_time};
pub use listing::{FileState, Listing};
pub use package::{Header, Package, Region, Run, TemplateUse};
pub use stored::{StoredFiles, stored_scenarios};
pub(crate) use substitute::{Around, Plan};
pub use substitute::{Packages, When};
pub use template::{Statement, StatementKind, Template};

use crate::load::ROOT;

/// The folder of all of it.
pub(crate) const SOURCE: &str = "scenery/source/";

/// Why a file of a package can't be used.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// It doesn't begin as a binary file does.
    #[error("not a file of the binary form")]
    NotBinary,
    /// It is a binary file, but not the one it should be.
    #[error("a file of another kind")]
    OtherKind,
    /// It was made by a later version of the original.
    #[error("of the version {version}, newer than this program reads ({known})")]
    Newer {
        /// Its version.
        version: u32,
        /// The newest one of its kind which can be read.
        known: u32,
    },
    /// There was never such a version, or it is too old.
    #[error("not a file of this kind, or of an unknown version, {0}")]
    UnknownVersion(u32),
    /// The packed part is damaged, or claims to have more than it can have.
    #[error("its packed fields are broken")]
    Packed,
    /// The fields end too early or too late, or have what they can't have.
    #[error("its fields are broken")]
    Fields,
    /// It is a package of a planet.
    #[error("made on a body this program doesn't read")]
    Body,
    /// The package file lists a region by a name which is none.
    #[error("no region is named \"{0}\"")]
    RegionName(String),
    /// A region file has another region inside.
    #[error("it holds another region, {0}")]
    OtherRegion(Region),
    /// The line ahead of a run has no number, or no end.
    #[error("a run mark without its number")]
    RunMark,
    /// Two runs have the same number.
    #[error("the run {0} is in the package twice")]
    TwiceRun(u64),
    /// There is no run of the number, but there are later ones.
    #[error("the run {0} is missing")]
    MissingRun(u64),
    /// The definition of a template isn't the one of its name.
    #[error("its bytes aren't those of its name")]
    OtherTemplate,
    /// A stored scenario isn't where its name puts it.
    #[error("it isn't where its name puts it")]
    Misplaced,
    /// A file can't be opened.
    #[error("can't open {path}")]
    Open {
        /// Its path.
        path: String,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// Something is wrong with one of the files.
    #[error("{path}: {source}")]
    File {
        /// Its path.
        path: String,
        /// What.
        source: Box<Error>,
    },
}

impl Error {
    /// Says which file it is about, if that isn't said yet.
    fn of(self, path: impl Into<String>) -> Self {
        match self {
            Self::Open { .. } | Self::File { .. } => self,
            _ => Self::File {
                path: path.into(),
                source: Box::new(self),
            },
        }
    }

    fn is_missing(&self) -> bool {
        match self {
            Self::Open { source, .. } => source.kind() == io::ErrorKind::NotFound,
            Self::File { source, .. } => source.is_missing(),
            _ => false,
        }
    }
}

fn open(files: &dyn Files, path: &str) -> Result<FileBytes, Error> {
    files.open(path).map_err(|source| Error::Open {
        path: path.to_owned(),
        source,
    })
}

/// The path of a file of the sceneries from their folder, in lower case and with `/`. `None` for one which isn't in there,
/// or which goes back to a folder above.
fn in_sceneries(path: &str) -> Option<String> {
    let path = path.replace('\\', "/").to_lowercase();
    let inside = path.strip_prefix(ROOT).filter(|inside| !inside.is_empty())?;
    (!inside.contains("..")).then(|| inside.to_owned())
}
