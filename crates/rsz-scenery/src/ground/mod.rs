// SPDX-License-Identifier: MPL-2.0
//! Ground in files of its own: the binary formats of the original.
//!
//! - `.sbt` ([`Region`]) has all triangles and lines of a scenery by squares of 1 km. The original makes one beside every scenario
//!   as it is loaded first, and reads it ever after instead of the shapes in the text. A scenery can also name one,
//!   `terrain l107/l107_teren.sbt endterrain`, and come without the text.
//! - `.btf` ([`TerrainFile`]) stands for one `.txtf`, a text of nothing but triangles.
//!
//! [`read_from`](crate::read_from) finds and reads them where [`BinaryGround`] says so. Here they can be read square by square.

use std::io;

use rsz_core::glam::DVec3;

use crate::geometry::{LineLook, Surface, Vertex};
use crate::{CELL, Name};

mod bytes;
mod decide;
mod region;
mod terrain_file;

pub(crate) use bytes::Bytes;
pub(crate) use decide::{Decision, Known};
pub use region::Region;
pub(crate) use region::read_square;
pub use terrain_file::TerrainFile;

/// The first four bytes of every file of the original's own.
const MAGIC: [u8; 4] = *b"EU07";
/// Squares along a side of the world of the original.
const SIDE: u32 = 500;
/// Squares there are at all.
const SQUARES: u32 = SIDE * SIDE;
/// What comes before the name of a material: the folder the original found it in.
const TEXTURES: &str = "textures/";

/// Whether the binary files a scenery names are read instead of the shapes in its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BinaryGround {
    /// Never. The text alone counts.
    Never,
    /// Where a text of the ground isn't there, a file with `_ter.scm` in its name which the scenery includes. Then it goes as with
    /// [`BinaryGround::AsTheOriginal`]. The text is what authors edit, and a binary file may be older.
    #[default]
    WhereTextIsGone,
    /// As the original does: once an `.sbt` file is taken, the triangles and the lines in the text after it are passed over. It is
    /// taken only while no shape was read from the text.
    AsTheOriginal,
}

/// Why a file can't be used.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum GroundError {
    /// It can't be opened, or not read to its end.
    #[error("it can't be read: {0}")]
    Read(#[from] io::Error),
    /// It isn't such a file, or was made by a version which isn't read. The original refuses it as well.
    #[error("it is of an unknown type or version")]
    Unknown,
    /// Something in it can't be.
    #[error("it is damaged: {0}")]
    Damaged(&'static str),
}

/// A square of a file and where its content lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundSquare {
    index: u32,
    offset: u64,
    size: u32,
}

impl GroundSquare {
    /// Its middle, in the world, at height 0.
    pub fn middle(&self) -> DVec3 {
        let along = |number: u32| (f64::from(number) - f64::from(SIDE / 2) + 0.5) * CELL;
        DVec3::new(along(self.index % SIDE), 0.0, along(self.index / SIDE))
    }

    /// How many bytes its content has in the file.
    pub fn size(&self) -> u32 {
        self.size
    }
}

/// Triangles as a file has them: together what the original made of nodes with the same look near each other.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundShape {
    /// How they are seen.
    pub surface: Surface,
    /// What the vertices are relative to, in the world.
    pub origin: DVec3,
    /// Three for each triangle.
    pub vertices: Vec<Vertex>,
}

/// Lines as a file has them.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundLines {
    /// How they are seen.
    pub look: LineLook,
    /// What the points are relative to, in the world.
    pub origin: DVec3,
    /// Two for each line.
    pub points: Vec<[f32; 3]>,
}

/// What is in a square.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroundShapes {
    /// The triangles.
    pub triangles: Vec<GroundShape>,
    /// The lines.
    pub lines: Vec<GroundLines>,
}

/// The name of a material as the texts have it.
fn material(name: &[u8]) -> Option<Name> {
    let name = String::from_utf8_lossy(name)
        .replace('\\', "/")
        .to_lowercase();
    let name = name.strip_prefix(TEXTURES).unwrap_or(&name);
    (!name.is_empty() && name != "none").then(|| name.into())
}

/// The distance whose square the file has; none for the largest number, which stands for no limit.
fn range(squared: f64) -> Option<f32> {
    const NO_LIMIT: f64 = 1e30;
    (squared.is_finite() && squared < NO_LIMIT).then(|| squared.max(0.0).sqrt() as f32)
}

fn rgb([red, green, blue, _]: [f32; 4]) -> [f32; 3] {
    [red, green, blue]
}
