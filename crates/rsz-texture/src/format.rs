// SPDX-License-Identifier: MPL-2.0
use std::fmt;

/// How the texels of a [`crate::Texture`] are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// Four bytes a texel: red, green, blue, alpha.
    Rgba8,
    /// DXT1: colour, with an alpha of one bit.
    Bc1,
    /// DXT3: colour and an alpha of four bits.
    Bc2,
    /// DXT5: colour and interpolated alpha.
    Bc3,
    /// One channel, 0 to 1.
    Bc4,
    /// One channel, -1 to 1.
    Bc4Signed,
    /// Two channels, 0 to 1.
    Bc5,
    /// Two channels, -1 to 1.
    Bc5Signed,
    /// Colour of a high range, not negative.
    Bc6h,
    /// Colour of a high range.
    Bc6hSigned,
    /// Colour and alpha.
    Bc7,
}

impl PixelFormat {
    /// Whether the format is made of blocks of 4x4 texels.
    pub fn is_compressed(self) -> bool {
        self != Self::Rgba8
    }

    /// The bytes of a block, or of a texel of [`PixelFormat::Rgba8`].
    pub fn block_bytes(self) -> u32 {
        match self {
            Self::Rgba8 => 4,
            Self::Bc1 | Self::Bc4 | Self::Bc4Signed => 8,
            _ => 16,
        }
    }

    /// Texels along a side of a block: 4, or 1 for [`PixelFormat::Rgba8`].
    pub fn block_side(self) -> u32 {
        if self.is_compressed() { 4 } else { 1 }
    }

    /// The bytes of a row of blocks (of texels for [`PixelFormat::Rgba8`]).
    pub fn row_bytes(self, width: u32) -> u64 {
        u64::from(width.div_ceil(self.block_side())) * u64::from(self.block_bytes())
    }

    /// The bytes a level of the given size takes; saturates where they don't fit 64 bits.
    pub fn level_bytes(self, width: u32, height: u32) -> u64 {
        self.row_bytes(width)
            .saturating_mul(u64::from(height.div_ceil(self.block_side())))
    }

    /// Whether the format has an sRGB variant, so that [`ColorSpace`] matters to it.
    pub fn has_srgb(self) -> bool {
        matches!(self, Self::Rgba8 | Self::Bc1 | Self::Bc2 | Self::Bc3 | Self::Bc7)
    }
}

impl fmt::Display for PixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Rgba8 => "RGBA8",
            Self::Bc1 => "BC1",
            Self::Bc2 => "BC2",
            Self::Bc3 => "BC3",
            Self::Bc4 => "BC4",
            Self::Bc4Signed => "BC4 signed",
            Self::Bc5 => "BC5",
            Self::Bc5Signed => "BC5 signed",
            Self::Bc6h => "BC6H",
            Self::Bc6hSigned => "BC6H signed",
            Self::Bc7 => "BC7",
        })
    }
}

/// The kind of file a texture comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Container {
    Dds,
    /// The first texture format of Khronos.
    Ktx,
    /// The second one.
    Ktx2,
    Tga,
    Png,
    Jpeg,
    Bmp,
    /// Plain texels after a header of 12 bytes, from the first versions of the game.
    Tex,
    /// Not a file: made in memory.
    Memory,
}

impl fmt::Display for Container {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Dds => "dds",
            Self::Ktx => "ktx",
            Self::Ktx2 => "ktx2",
            Self::Tga => "tga",
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Bmp => "bmp",
            Self::Tex => "tex",
            Self::Memory => "memory",
        })
    }
}

/// What the numbers of a texture mean. The material decides it (colour is sRGB, normal maps and parameters are linear),
/// whatever the file says, as in the original.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorSpace {
    #[default]
    Srgb,
    Linear,
}

/// What the layers of a texture are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// One flat image.
    #[default]
    Flat,
    /// Six faces: +x, -x, +y, -y, +z, -z.
    Cube,
}

impl Shape {
    /// How many layers there are.
    pub fn layers(self) -> u32 {
        match self {
            Self::Flat => 1,
            Self::Cube => 6,
        }
    }
}
