// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/ktx2.cpp (FlipLevels), rendering/flip-s3tc.h

use crate::decode::u64_at;
use crate::format::PixelFormat;
use crate::picture::flip_rows;

/// Whether the rows of the format can be turned upside down without decoding it. The blocks of BC6H and BC7 are split
/// into parts in ways which have no upside down counterpart.
pub(crate) fn can_flip(format: PixelFormat) -> bool {
    !matches!(
        format,
        PixelFormat::Bc6h | PixelFormat::Bc6hSigned | PixelFormat::Bc7
    )
}

/// Turns the rows of a level upside down.
///
/// A level lower than a block has only its rows of texels swapped. A height above 4 which isn't a multiple of 4 would need
/// texels moved across blocks: such a level is turned block by block and comes out up to three texels off, as in the
/// original.
pub(crate) fn flip_level(format: PixelFormat, data: &mut [u8], width: u32, height: u32) {
    let row = format.row_bytes(width) as usize;
    if format.is_compressed() {
        let rows = height.min(4);
        for block in data.chunks_exact_mut(format.block_bytes() as usize) {
            flip_block(format, block, rows);
        }
    }
    flip_rows(data, row);
}

fn flip_block(format: PixelFormat, block: &mut [u8], rows: u32) {
    let (first, second) = block.split_at_mut(8);
    match format {
        PixelFormat::Bc1 => flip_colour(first, rows),
        PixelFormat::Bc2 => {
            // 16 bits of alpha a row
            flip_rows(&mut first[..rows as usize * 2], 2);
            flip_colour(second, rows);
        }
        PixelFormat::Bc3 => {
            flip_channel(first, rows);
            flip_colour(second, rows);
        }
        PixelFormat::Bc4 | PixelFormat::Bc4Signed => flip_channel(first, rows),
        PixelFormat::Bc5 | PixelFormat::Bc5Signed => {
            flip_channel(first, rows);
            flip_channel(second, rows);
        }
        PixelFormat::Rgba8 | PixelFormat::Bc6h | PixelFormat::Bc6hSigned | PixelFormat::Bc7 => {}
    }
}

/// The rows of the indices of a BC1 block, a byte each.
fn flip_colour(block: &mut [u8], rows: u32) {
    block[4..4 + rows as usize].reverse();
}

/// The rows of the indices of a BC4 block, 12 bits each after the two ends.
fn flip_channel(block: &mut [u8], rows: u32) {
    let bits = u64_at(block, 0);
    let mut flipped = bits & 0xffff;
    for row in 0..4 {
        let source = if row < rows { rows - 1 - row } else { row };
        flipped |= (bits >> (16 + 12 * source) & 0xfff) << (16 + 12 * row);
    }
    block[..8].copy_from_slice(&flipped.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorSpace, decode, testing::Noise};

    #[test]
    fn flipping_blocks_flips_the_texels() {
        let mut noise = Noise(11);
        for format in [
            PixelFormat::Rgba8,
            PixelFormat::Bc1,
            PixelFormat::Bc2,
            PixelFormat::Bc3,
            PixelFormat::Bc4,
            PixelFormat::Bc4Signed,
            PixelFormat::Bc5,
            PixelFormat::Bc5Signed,
        ] {
            assert!(can_flip(format));
            for (width, height) in [(8, 8), (12, 4), (5, 2), (1, 1), (4, 3), (4, 12)] {
                let mut data = noise.bytes(format.level_bytes(width, height) as usize);
                let mut expected = decode::level(format, width, height, &data, ColorSpace::Srgb).unwrap();
                flip_rows(&mut expected, width as usize * 4);
                flip_level(format, &mut data, width, height);
                let found = decode::level(format, width, height, &data, ColorSpace::Srgb).unwrap();
                assert!(found == expected, "{format} {width}x{height}");
            }
        }
        assert!(!can_flip(PixelFormat::Bc7));
    }
}
