// SPDX-License-Identifier: MPL-2.0
use std::fmt;
use std::path::PathBuf;

use crate::format::{Container, PixelFormat};

/// Why a texture can't be taken.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The content is none of the known kinds of files.
    #[error("not a texture this program reads (dds, tga, png, jpg, bmp or tex): it begins with {0:02x?}")]
    NotRecognised(Vec<u8>),
    /// The file ends before its header does.
    #[error("the {0} file ends within its header")]
    HeaderCutShort(Container),
    /// A field of the header has a value which can't be right.
    #[error("the header of the {container} file is broken: {what}")]
    BadHeader { container: Container, what: String },
    /// The file is of a kind the format allows but which isn't read here.
    #[error("{container}: {what} isn't supported")]
    Unsupported { container: Container, what: String },
    /// The image has no texels.
    #[error("the image is {width}x{height}")]
    Empty { width: u32, height: u32 },
    /// The image is larger than what is allowed (see [`crate::Options::max_pixels`]).
    #[error("the image is {width}x{height}, more than the {limit} texels allowed")]
    TooLarge { width: u32, height: u32, limit: u64 },
    /// The file holds too little of the texels its header promises.
    #[error("{width}x{height} texels need {needed} bytes, the file has {found}")]
    DataCutShort {
        width: u32,
        height: u32,
        needed: u64,
        found: u64,
    },
    /// Data given to [`crate::Texture::from_rgba8`] isn't of the size given with it.
    #[error("{width}x{height} texels need {needed} bytes of data, not {found}")]
    WrongDataSize {
        width: u32,
        height: u32,
        needed: u64,
        found: u64,
    },
    /// There is no software decoder for the format.
    #[error("{0} can't be decoded without a graphics card")]
    NoDecoder(PixelFormat),
    /// The png or jpg data is broken.
    #[error("the {container} data is broken: {source}")]
    Coded {
        container: Container,
        source: image::ImageError,
    },
    /// The file couldn't be read.
    #[error("reading failed: {0}")]
    Io(#[from] std::io::Error),
}

/// An [`Error`] with the file it is about.
#[derive(Debug, thiserror::Error)]
#[error("texture {}: {source}", path.display())]
pub struct FileError {
    pub path: PathBuf,
    pub source: Error,
}

/// Something wrong with a texture which was taken anyway.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Warning {
    /// The header promises more mip levels than the file holds whole; the rest is left out.
    LevelsMissing { declared: u32, held: u32 },
    /// The header gives more mip levels than an image of this size can have.
    TooManyLevels { declared: u32, possible: u32 },
    /// The file ends before the last texel; the rest is transparent black.
    TexelsMissing { needed: u64, found: u64 },
    /// The blocks of the format can't be turned over, so [`crate::Options::dds_top_first`] had no effect.
    CannotFlip(PixelFormat),
    /// No stored level was small enough, so the smallest one was scaled down.
    ScaledDown { width: u32, height: u32 },
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LevelsMissing { declared, held } => {
                write!(
                    f,
                    "the header promises {declared} mip levels, the file holds {held}"
                )
            }
            Self::TooManyLevels { declared, possible } => {
                write!(
                    f,
                    "the header gives {declared} mip levels, an image of this size has {possible}"
                )
            }
            Self::TexelsMissing { needed, found } => {
                write!(f, "the texels need {needed} bytes, the file has {found}")
            }
            Self::CannotFlip(format) => write!(f, "{format} can't be turned over, it is taken as stored"),
            Self::ScaledDown { width, height } => {
                write!(
                    f,
                    "no level fits the limit, the one of {width}x{height} was scaled down"
                )
            }
        }
    }
}
