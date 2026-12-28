// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp
//! Binary models, `.e3d`.
//!
//! The file is a chunk `E3D0` with other chunks in it, each with a tag of four letters and its size, the eight bytes of
//! these included. All numbers are little endian. The last letter of a tag is a version:
//!
//! | tag | content |
//! |---|---|
//! | `SUB0` | records of 256 bytes, one for each submodel, which refer to one another and to the other chunks by number; the version adds 64 bytes each |
//! | `TRA0`, `TRA1` | matrices of `f32` or `f64`, by columns |
//! | `IDX1`, `IDX2`, `IDX4` | indices of so many bytes, counted from the first vertex of the submodel |
//! | `VNT0` | vertices: position, normal, texture coordinates; `f32` |
//! | `VNT1` | the same with a tangent, packed into 20 bytes: halves, and ten bits for a coordinate of the normal and the tangent |
//! | `VNT2` | the same with a tangent, `f32` |
//! | `VNT4`, `VNT5`, `VNT6` | those with four numbers more for the shader, packed in `VNT5` |
//! | `TEX0` | names of materials, each ended by a zero; the first is never used |
//! | `NAM0` | names of submodels, likewise |
//!
//! Chunks with other tags are passed over.

mod pack;
mod read;
mod write;

#[cfg(test)]
mod tests;

pub use read::read;
pub(crate) use read::{Odd, affine, follow_name, light_cones, look_of, passes_of, scale_of, triangles_of};
pub use write::{Precision, WriteError, write};

use thiserror::Error;

/// Why a binary model is refused.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum Error {
    /// It doesn't begin as one.
    #[error("not a binary model: it begins with {found:?} in place of \"E3D0\"")]
    NotE3d {
        /// The first bytes.
        found: String,
    },
    /// It ends before it should.
    #[error("the file is cut short: {what} at byte {at} ends past the {length} bytes there are")]
    CutShort {
        /// What doesn't fit.
        what: String,
        /// Where it begins.
        at: usize,
        /// The length of the file.
        length: usize,
    },
    /// The size of a chunk is less than what every chunk has.
    #[error("the chunk {chunk} at byte {at} has a size of {size}, less than its own header")]
    ChunkTooSmall {
        /// The tag.
        chunk: String,
        /// Where it begins.
        at: usize,
        /// The size it has.
        size: u32,
    },
    /// There may be only one of these.
    #[error("there is a second chunk {chunk}")]
    Duplicate {
        /// The tag.
        chunk: String,
    },
    /// A version nobody knows.
    #[error("the version of the chunk {chunk} isn't known")]
    UnknownVersion {
        /// The tag.
        chunk: String,
    },
    /// There is nothing in it.
    #[error("there are no submodels")]
    NoSubmodels,
    /// More submodels than a model can have.
    #[error("there are {count} submodels, more than a model can have")]
    TooManySubmodels {
        /// How many the file has.
        count: usize,
    },
    /// Submodels refer to each other in a circle, or two of them to the same one.
    #[error("the submodels don't make a tree: submodel {submodel} is referred to again")]
    NotATree {
        /// The number of the submodel.
        submodel: usize,
    },
    /// A submodel refers to what the chunk doesn't have.
    #[error("submodel {submodel} has {count} {what} from {first} on, but there are {available}")]
    Outside {
        /// The number of the submodel.
        submodel: usize,
        /// "vertices" or "indices".
        what: &'static str,
        /// The first it refers to.
        first: i64,
        /// How many.
        count: i64,
        /// How many the chunk has.
        available: usize,
    },
    /// An index refers to a vertex the submodel doesn't have.
    #[error("submodel {submodel} has an index {index}, but only {vertices} vertices")]
    BadIndex {
        /// The number of the submodel.
        submodel: usize,
        /// The index.
        index: u32,
        /// How many vertices it has.
        vertices: usize,
    },
    /// The submodels share so much of the geometry that together they have many times what is in the file.
    #[error("the submodels have {total} {what} together, but there are {available}")]
    Repeated {
        /// "vertices" or "indices".
        what: &'static str,
        /// The sum.
        total: usize,
        /// How many the chunk has.
        available: usize,
    },
    /// So many submodels share long names that together they have far more than is in the file.
    #[error("the names and the materials of the submodels have more than {most} bytes together")]
    LongNames {
        /// How many they may have.
        most: usize,
    },
}

/// The kinds of submodels, by the numbers in the file. Those below 256 are the primitives of OpenGL.
mod kind {
    pub const TRIANGLES: i32 = 4;
    pub const TRIANGLE_STRIP: i32 = 5;
    pub const TRIANGLE_FAN: i32 = 6;
    pub const GROUP: i32 = 256;
    pub const LIGHT: i32 = 257;
    pub const STARS: i32 = 258;
    pub const TEXT: i32 = 259;
}

/// The flags of a submodel which matter. The others are worked out as the model is loaded.
pub(crate) mod flag {
    /// The first of four: drawn by the alpha channel of a skin.
    pub const SKIN: u32 = 0x1;
    pub const OPAQUE: u32 = 0x10;
    pub const TRANSLUCENT: u32 = 0x20;
    pub const ANIMATED: u32 = 0x4000;
    pub const TRANSFORM: u32 = 0x8000;
}

/// The flags of a light.
mod light {
    pub const SHADES_OWN_MODEL: u32 = 0x1;
    pub const NO_SHADOWS: u32 = 0x2;
    pub const SOFT_FALLOFF: u32 = 0x4;
    pub const UNSEEN: u32 = 0x8;
}

/// The size of a record of a submodel in `SUB0`.
const RECORD: usize = 256;
