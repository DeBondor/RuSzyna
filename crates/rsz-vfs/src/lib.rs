// SPDX-License-Identifier: MPL-2.0
//! Layered, case-insensitive view of add-ons over the installed game.
//!
//! The simulator sees one folder made of layers: the MaSzyna installation at the bottom, the add-ons of the player
//! above it in their order. A [`Layer`] is the index of one folder on the disk, a [`Vfs`] is an immutable view of a
//! stack of them; switching an add-on on or off builds a new `Vfs` of the same layers.
//!
//! Names are found in any case and with either slash, and can't lead out of the layers (see [`VfsPath`]). Nothing here can
//! write into a layer. What the program writes goes to a [`UserDir`], which refuses to lie in the installation.

mod cache;
mod error;
mod file;
mod layer;
mod path;
mod scan;
mod text;
mod user;
mod view;

pub use cache::{CacheUse, open_cached};
pub use error::{Error, Result};
pub use file::{FileStamp, VfsFile, VfsReader, WHOLE_FILE_LIMIT};
pub use layer::{Issue, IssueKind, Layer, LayerKind, LayerSource, Refresh};
pub use path::{MAX_DEPTH, MAX_PATH_BYTES, PathError, PathFault, VfsPath, split_extension};
pub use user::{NewFile, UserDir, UserEntry, UserLocations};
pub use view::{Conflict, Vfs};
