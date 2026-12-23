// SPDX-License-Identifier: MPL-2.0
use std::ops::Range;

use crate::alpha;
use crate::decode;
use crate::error::Error;
use crate::format::{ColorSpace, Container, PixelFormat, Shape};
use crate::mip::{extent, full_chain, halve};
use crate::picture::Image;

/// What a texture is, without its texels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureInfo {
    /// The kind of file it comes from.
    pub container: Container,
    pub format: PixelFormat,
    /// The size of the largest level; it can be less than in the file (see [`crate::Options::max_size`]).
    pub width: u32,
    pub height: u32,
    /// The size of the image in the file.
    pub stored_width: u32,
    pub stored_height: u32,
    /// How many mip levels each layer has, 1 or more.
    pub levels: u32,
    pub shape: Shape,
    /// Whether the texture is to be drawn as a translucent one. The one bit alpha of BC1 doesn't count, as in the
    /// original: it is cut out by the alpha test.
    pub has_alpha: bool,
    /// The file says its colour is sRGB. The material decides, see [`ColorSpace`].
    pub declared_srgb: bool,
}

impl TextureInfo {
    /// Whether the largest level is made of whole blocks, which graphics cards ask of compressed textures. Always true for
    /// plain texels.
    pub fn is_block_aligned(&self) -> bool {
        let side = self.format.block_side();
        self.width.is_multiple_of(side) && self.height.is_multiple_of(side)
    }

    /// Whether both sides are powers of two, as the original advises.
    pub fn is_power_of_two(&self) -> bool {
        self.width.is_power_of_two() && self.height.is_power_of_two()
    }

    /// The bytes of all the levels of all the layers.
    pub fn data_bytes(&self) -> u64 {
        let layer = (0..self.levels).fold(0u64, |sum, level| {
            sum.saturating_add(
                self.format
                    .level_bytes(extent(self.width, level), extent(self.height, level)),
            )
        });
        layer.saturating_mul(self.shape.layers().into())
    }
}

/// Where a level is in the data of its layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelInfo {
    pub width: u32,
    pub height: u32,
    /// Its bytes, counted from the start of the layer.
    pub bytes: Range<usize>,
}

/// The texels of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelView<'a> {
    pub width: u32,
    pub height: u32,
    /// The bytes of a row of blocks (of texels for plain ones).
    pub bytes_per_row: u32,
    /// How many rows of blocks (of texels) there are.
    pub rows: u32,
    pub data: &'a [u8],
}

/// What a graphics card takes, for [`Texture::for_gpu`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuCaps {
    /// It takes the formats BC1 to BC7.
    pub compressed: bool,
    /// It takes compressed textures whose size isn't a multiple of 4. wgpu doesn't.
    pub unaligned: bool,
}

/// A texture ready for a graphics card: its description and the data of its levels.
///
/// The data holds the layers one after another and the levels of a layer from the largest on, without gaps
/// (`TextureDataOrder::LayerMajor` of wgpu). The rows go from the bottom of the picture up, see the top of the crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    info: TextureInfo,
    levels: Vec<LevelInfo>,
    data: Vec<u8>,
}

impl Texture {
    /// `data` must be of [`TextureInfo::data_bytes`] bytes.
    pub(crate) fn assemble(info: TextureInfo, data: Vec<u8>) -> Self {
        let mut levels = Vec::with_capacity(info.levels as usize);
        let mut start = 0;
        for level in 0..info.levels {
            let (width, height) = (extent(info.width, level), extent(info.height, level));
            let end = start + info.format.level_bytes(width, height) as usize;
            levels.push(LevelInfo {
                width,
                height,
                bytes: start..end,
            });
            start = end;
        }
        assert_eq!(
            data.len(),
            start * info.shape.layers() as usize,
            "the data isn't of the size described: {info:?}"
        );
        Self { info, levels, data }
    }

    /// A texture of RGBA8 texels made in memory, the bottom row first, with its mip levels.
    pub fn from_rgba8(width: u32, height: u32, data: Vec<u8>, color: ColorSpace) -> Result<Self, Error> {
        if width == 0 || height == 0 {
            return Err(Error::Empty { width, height });
        }
        let needed = PixelFormat::Rgba8.level_bytes(width, height);
        if data.len() as u64 != needed {
            return Err(Error::WrongDataSize {
                width,
                height,
                needed,
                found: data.len() as u64,
            });
        }
        let info = TextureInfo {
            container: Container::Memory,
            format: PixelFormat::Rgba8,
            width,
            height,
            stored_width: width,
            stored_height: height,
            levels: full_chain(width, height),
            shape: Shape::Flat,
            has_alpha: true,
            declared_srgb: false,
        };
        let mut data = data;
        append_chain(&mut data, 0, width, height, color);
        Ok(Self::assemble(info, data))
    }

    /// The plain grey texture which stands in for one still being made.
    pub fn stub() -> Self {
        let texel = [0xc0, 0xc0, 0xc0, 0xff];
        let info = TextureInfo {
            container: Container::Memory,
            format: PixelFormat::Rgba8,
            width: 2,
            height: 2,
            stored_width: 2,
            stored_height: 2,
            levels: 2,
            shape: Shape::Flat,
            has_alpha: false,
            declared_srgb: false,
        };
        Self::assemble(info, texel.repeat(5))
    }

    /// What the texture is.
    pub fn info(&self) -> &TextureInfo {
        &self.info
    }

    /// The levels of each layer, the largest first.
    pub fn levels(&self) -> &[LevelInfo] {
        &self.levels
    }

    /// All the data, laid out as told above.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Gives the data away.
    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    fn layer_bytes(&self) -> usize {
        self.data.len() / self.info.shape.layers() as usize
    }

    /// The texels of a level of a layer, or nothing when there isn't such.
    pub fn level(&self, layer: u32, level: u32) -> Option<LevelView<'_>> {
        if layer >= self.info.shape.layers() {
            return None;
        }
        let LevelInfo { width, height, bytes } = self.levels.get(level as usize)?;
        let start = layer as usize * self.layer_bytes();
        Some(LevelView {
            width: *width,
            height: *height,
            bytes_per_row: self.info.format.row_bytes(*width) as u32,
            rows: height.div_ceil(self.info.format.block_side()),
            data: &self.data[start + bytes.start..start + bytes.end],
        })
    }

    /// A level as RGBA8, its rows in the order of the data; nothing when there isn't such a level. Linear light (BC6H)
    /// comes out as sRGB, what is brighter than white cut off.
    pub fn decode(&self, layer: u32, level: u32) -> Option<Result<Image, Error>> {
        let LevelView {
            width, height, data, ..
        } = self.level(layer, level)?;
        Some(
            decode::level(self.info.format, width, height, data, ColorSpace::Srgb).map(|rgba| Image {
                width,
                height,
                rgba,
            }),
        )
    }

    /// The same texture as RGBA8, `color` being what it is taken for afterwards. Where there is only one level, the others are generated.
    pub fn decoded(self, color: ColorSpace) -> Result<Self, Error> {
        if self.info.format == PixelFormat::Rgba8 {
            return Ok(self);
        }
        let mut info = TextureInfo {
            format: PixelFormat::Rgba8,
            ..self.info
        };
        if info.levels == 1 {
            info.levels = full_chain(info.width, info.height);
        }
        let mut data = Vec::with_capacity(info.data_bytes() as usize);
        for layer in self.data.chunks_exact(self.layer_bytes()) {
            let start = data.len();
            for level in &self.levels {
                let texels = decode::level(
                    self.info.format,
                    level.width,
                    level.height,
                    &layer[level.bytes.clone()],
                    color,
                )?;
                data.extend_from_slice(&texels);
            }
            if self.levels.len() == 1 {
                append_chain(&mut data, start, info.width, info.height, color);
            }
        }
        Ok(Self::assemble(info, data))
    }

    /// The same texture in a format the graphics card takes: compressed ones are decoded where it doesn't take them.
    pub fn for_gpu(self, caps: GpuCaps, color: ColorSpace) -> Result<Self, Error> {
        if caps.compressed && (caps.unaligned || self.info.is_block_aligned()) {
            return Ok(self);
        }
        self.decoded(color)
    }

    /// Whether every texel has enough alpha for shadows to be drawn without the alpha test, see
    /// [`crate::passes_alpha_test`].
    pub fn passes_alpha_test(&self) -> bool {
        alpha::passes_alpha_test(self.info.format, &self.data)
    }
}

/// Appends the levels below the one of the given size which begins at `start` and ends `data`.
pub(crate) fn append_chain(data: &mut Vec<u8>, start: usize, width: u32, height: u32, color: ColorSpace) {
    let (mut start, mut width, mut height) = (start, width, height);
    while width > 1 || height > 1 {
        let next = halve(&data[start..], width, height, color);
        start = data.len();
        data.extend_from_slice(&next);
        (width, height) = (extent(width, 1), extent(height, 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn made_in_memory() {
        let texture = Texture::from_rgba8(4, 2, vec![9; 32], ColorSpace::Srgb).unwrap();
        assert_eq!(texture.info().levels, 3);
        assert_eq!(texture.data(), [9; 32 + 8 + 4]);
        let level = texture.level(0, 1).unwrap();
        assert_eq!(
            (level.width, level.height, level.bytes_per_row, level.rows),
            (2, 1, 8, 1)
        );
        assert!(texture.level(0, 3).is_none() && texture.level(1, 0).is_none());
        assert!(!texture.passes_alpha_test());
        assert!(Texture::from_rgba8(4, 2, vec![9; 31], ColorSpace::Srgb).is_err());
        assert!(Texture::from_rgba8(0, 2, vec![], ColorSpace::Srgb).is_err());
        assert!(Texture::stub().passes_alpha_test());
    }

    #[test]
    fn unaligned_blocks_are_decoded_for_the_card() {
        let info = TextureInfo {
            format: PixelFormat::Bc1,
            width: 6,
            height: 4,
            levels: 1,
            ..*Texture::stub().info()
        };
        let white = [0xff, 0xff, 0, 0, 0, 0, 0, 0];
        let texture = Texture::assemble(info, white.repeat(2));
        let caps = GpuCaps {
            compressed: true,
            unaligned: false,
        };
        let decoded = texture.clone().for_gpu(caps, ColorSpace::Srgb).unwrap();
        assert_eq!(
            (decoded.info().format, decoded.info().levels),
            (PixelFormat::Rgba8, 3)
        );
        assert!(decoded.data().iter().all(|&byte| byte == 255));
        let same = texture
            .clone()
            .for_gpu(
                GpuCaps {
                    unaligned: true,
                    ..caps
                },
                ColorSpace::Srgb,
            )
            .unwrap();
        assert_eq!(same, texture);
        let aligned = Texture::assemble(TextureInfo { width: 8, ..info }, white.repeat(2));
        assert_eq!(aligned.clone().for_gpu(caps, ColorSpace::Srgb).unwrap(), aligned);
        let none = GpuCaps {
            compressed: false,
            unaligned: false,
        };
        assert_eq!(
            aligned.for_gpu(none, ColorSpace::Srgb).unwrap().info().format,
            PixelFormat::Rgba8
        );
    }
}
