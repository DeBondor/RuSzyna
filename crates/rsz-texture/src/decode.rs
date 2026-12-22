// SPDX-License-Identifier: MPL-2.0
//! Software decoding of the block formats, for tools, thumbnails and graphics cards without them. Channels a format
//! doesn't have come out as a graphics card gives them: 0 for colour, 255 for alpha.

use crate::bc7;
use crate::error::Error;
use crate::format::PixelFormat;

/// The 16 texels of a block, row by row in the order they are stored.
pub(crate) type Block = [[u8; 4]; 16];

fn decoder_of(format: PixelFormat) -> Result<fn(&[u8]) -> Block, Error> {
    Ok(match format {
        PixelFormat::Bc1 => bc1,
        PixelFormat::Bc2 => bc2,
        PixelFormat::Bc3 => bc3,
        PixelFormat::Bc4 => |block| bc4(block, false),
        PixelFormat::Bc4Signed => |block| bc4(block, true),
        PixelFormat::Bc5 => |block| bc5(block, false),
        PixelFormat::Bc5Signed => |block| bc5(block, true),
        PixelFormat::Bc7 => bc7::decode,
        PixelFormat::Rgba8 | PixelFormat::Bc6h | PixelFormat::Bc6hSigned => {
            return Err(Error::NoDecoder(format));
        }
    })
}

/// Whether [`level`] takes the format.
pub(crate) fn can_decode(format: PixelFormat) -> bool {
    format == PixelFormat::Rgba8 || decoder_of(format).is_ok()
}

/// The texels of a level as RGBA8. `data` holds at least the bytes [`PixelFormat::level_bytes`] gives.
pub(crate) fn level(format: PixelFormat, width: u32, height: u32, data: &[u8]) -> Result<Vec<u8>, Error> {
    let needed = format.level_bytes(width, height);
    let data = usize::try_from(needed)
        .ok()
        .and_then(|needed| data.get(..needed))
        .ok_or(Error::DataCutShort {
            width,
            height,
            needed,
            found: data.len() as u64,
        })?;
    if format == PixelFormat::Rgba8 {
        return Ok(data.to_vec());
    }
    let decode = decoder_of(format)?;
    let (width, height) = (width as usize, height as usize);
    let row = width * 4;
    let mut out = vec![0; row * height];
    if out.is_empty() {
        return Ok(out);
    }
    let block_bytes = format.block_bytes() as usize;
    let rows = out
        .chunks_mut(row * 4)
        .zip(data.chunks_exact(width.div_ceil(4) * block_bytes));
    for (texels, blocks) in rows {
        for (column, block) in blocks.chunks_exact(block_bytes).enumerate() {
            let block = decode(block);
            let start = column * 16;
            let end = (start + 16).min(row);
            for (line, source) in texels.chunks_exact_mut(row).zip(block.as_chunks::<4>().0) {
                line[start..end].copy_from_slice(&source.as_flattened()[..end - start]);
            }
        }
    }
    Ok(out)
}

fn u16_at(block: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([block[at], block[at + 1]])
}

/// Eight bytes of a block as one number.
pub(crate) fn u64_at(block: &[u8], at: usize) -> u64 {
    let mut bytes = [0; 8];
    bytes.copy_from_slice(&block[at..at + 8]);
    u64::from_le_bytes(bytes)
}

/// The colours of a BC1 block. `punch_through`: the first colour not above the second gives three colours and a
/// transparent one; the colour half of BC2 and BC3 has always four.
fn colours(block: &[u8], punch_through: bool) -> Block {
    let (first, second) = (u16_at(block, 0), u16_at(block, 2));
    let expand = |colour: u16| {
        let (r, g, b) = (
            u32::from(colour >> 11),
            u32::from(colour >> 5 & 63),
            u32::from(colour & 31),
        );
        // the nearest of 255ths
        [(r * 527 + 23) >> 6, (g * 259 + 33) >> 6, (b * 527 + 23) >> 6]
    };
    let (a, b) = (expand(first), expand(second));
    let mix = |wa: u32, wb: u32| {
        let sum = wa + wb;
        let channel = |i: usize| ((a[i] * wa + b[i] * wb + sum / 2) / sum) as u8;
        [channel(0), channel(1), channel(2), 255]
    };
    let palette = if first > second || !punch_through {
        [mix(1, 0), mix(0, 1), mix(2, 1), mix(1, 2)]
    } else {
        [mix(1, 0), mix(0, 1), mix(1, 1), [0; 4]]
    };
    let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
    std::array::from_fn(|texel| palette[(indices >> (2 * texel) & 3) as usize])
}

/// The eight values of a BC4 block, of 0 to 255.
pub(crate) fn ramp(block: &[u8]) -> [u8; 8] {
    let (a, b) = (u32::from(block[0]), u32::from(block[1]));
    let mix = |wb: u32, steps: u32| ((a * (steps - wb) + b * wb + steps / 2) / steps) as u8;
    if a > b {
        [
            block[0],
            block[1],
            mix(1, 7),
            mix(2, 7),
            mix(3, 7),
            mix(4, 7),
            mix(5, 7),
            mix(6, 7),
        ]
    } else {
        [
            block[0],
            block[1],
            mix(1, 5),
            mix(2, 5),
            mix(3, 5),
            mix(4, 5),
            0,
            255,
        ]
    }
}

/// The eight values of a signed BC4 block, with -1 to 1 spread over 0 to 255.
fn signed_ramp(block: &[u8]) -> [u8; 8] {
    // -128 stands for -127
    let (a, b) = (
        i32::from(block[0] as i8).max(-127),
        i32::from(block[1] as i8).max(-127),
    );
    // (a * wa + b * wb) / steps, from -127..=127 to 0..=255, rounded
    let mix = |wa: i32, wb: i32| {
        let steps = wa + wb;
        let value = (a + 127) * wa + (b + 127) * wb;
        ((value * 255 + 127 * steps) / (254 * steps)) as u8
    };
    if a > b {
        std::array::from_fn(|i| match i as i32 {
            0 => mix(1, 0),
            1 => mix(0, 1),
            i => mix(8 - i, i - 1),
        })
    } else {
        std::array::from_fn(|i| match i as i32 {
            0 => mix(1, 0),
            1 => mix(0, 1),
            6 => 0,
            7 => 255,
            i => mix(6 - i, i - 1),
        })
    }
}

fn channel(block: &[u8], signed: bool) -> [u8; 16] {
    let palette = if signed { signed_ramp(block) } else { ramp(block) };
    let indices = u64_at(block, 0) >> 16;
    std::array::from_fn(|texel| palette[(indices >> (3 * texel) & 7) as usize])
}

fn bc1(block: &[u8]) -> Block {
    colours(block, true)
}

fn bc2(block: &[u8]) -> Block {
    let mut texels = colours(&block[8..], false);
    let alpha = u64_at(block, 0);
    for (index, texel) in texels.iter_mut().enumerate() {
        texel[3] = (alpha >> (4 * index) & 15) as u8 * 17;
    }
    texels
}

fn bc3(block: &[u8]) -> Block {
    let mut texels = colours(&block[8..], false);
    for (texel, alpha) in texels.iter_mut().zip(channel(block, false)) {
        texel[3] = alpha;
    }
    texels
}

fn bc4(block: &[u8], signed: bool) -> Block {
    channel(block, signed).map(|red| [red, 0, 0, 255])
}

fn bc5(block: &[u8], signed: bool) -> Block {
    let (red, green) = (channel(block, signed), channel(&block[8..], signed));
    std::array::from_fn(|texel| [red[texel], green[texel], 0, 255])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Noise;

    #[test]
    fn bc1_four_and_three_colours() {
        // red and blue; indices 0 1 2 3 in the first row
        let four = bc1(&[0x00, 0xf8, 0x1f, 0x00, 0b1110_0100, 0, 0, 0]);
        assert_eq!(
            four[..4],
            [
                [255, 0, 0, 255],
                [0, 0, 255, 255],
                [170, 0, 85, 255],
                [85, 0, 170, 255]
            ]
        );
        let three = bc1(&[0x1f, 0x00, 0x00, 0xf8, 0b1110_0100, 0, 0, 0]);
        assert_eq!(
            three[..4],
            [
                [0, 0, 255, 255],
                [255, 0, 0, 255],
                [128, 0, 128, 255],
                [0, 0, 0, 0]
            ]
        );
        // the same colours in bc3 always make four
        let mut block = [0; 16];
        block[0] = 255;
        block[8..].copy_from_slice(&[0x1f, 0x00, 0x00, 0xf8, 0b1110_0100, 0, 0, 0]);
        assert_eq!(bc3(&block)[3], [170, 0, 85, 255]);
    }

    #[test]
    fn levels_not_of_whole_blocks_are_cut() {
        let mut data = vec![0; 32];
        for (index, block) in data.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let colour = if index == 3 { 0xffffu16 } else { 0 };
            block[..2].copy_from_slice(&colour.to_le_bytes());
        }
        let texels = level(PixelFormat::Bc1, 6, 5, &data).unwrap();
        assert_eq!(texels.len(), 6 * 5 * 4);
        let white: Vec<usize> = (0..30).filter(|&i| texels[i * 4] == 255).collect();
        assert_eq!(white, [4 * 6 + 4, 4 * 6 + 5]);
        assert!(level(PixelFormat::Bc1, 6, 5, &data[..31]).is_err());
        assert!(level(PixelFormat::Bc6h, 4, 4, &[0; 16]).is_err());
    }

    /// Compares a decoder with that of the bcdec_rs crate on random blocks.
    fn compare(
        name: &str,
        size: usize,
        tolerance: u8,
        ours: fn(&[u8]) -> Block,
        theirs: impl Fn(&[u8]) -> Block,
    ) {
        let mut noise = Noise(7);
        let mut worst = 0;
        for round in 0..200_000 {
            let mut block = noise.bytes(size);
            if name == "bc7" {
                // every mode as often
                let mode = round % 8;
                block[0] = (block[0] | 1) << mode;
            }
            let (a, b) = (ours(&block), theirs(&block));
            for (x, y) in a.as_flattened().iter().zip(b.as_flattened()) {
                worst = worst.max(x.abs_diff(*y));
            }
            assert!(worst <= tolerance, "{name} {block:02x?}\n{a:?}\n{b:?}");
        }
    }

    fn with_pitch(decode: impl Fn(&[u8], &mut [u8], usize), channels: usize) -> impl Fn(&[u8]) -> Block {
        move |block| {
            let mut out = [0; 64];
            decode(block, &mut out, 4 * channels);
            std::array::from_fn(|texel| {
                let mut result = [0, 0, 0, 255];
                result[..channels].copy_from_slice(&out[texel * channels..(texel + 1) * channels]);
                result
            })
        }
    }

    #[test]
    fn agrees_with_bcdec() {
        compare("bc1", 8, 1, bc1, with_pitch(bcdec_rs::bc1, 4));
        compare("bc2", 16, 1, bc2, with_pitch(bcdec_rs::bc2, 4));
        compare("bc3", 16, 1, bc3, with_pitch(bcdec_rs::bc3, 4));
        compare(
            "bc4",
            8,
            1,
            |block| bc4(block, false),
            with_pitch(|b, o, p| bcdec_rs::bc4(b, o, p, false), 1),
        );
        compare(
            "bc5",
            16,
            1,
            |block| bc5(block, false),
            with_pitch(|b, o, p| bcdec_rs::bc5(b, o, p, false), 2),
        );
        compare("bc7", 16, 0, bc7::decode, with_pitch(bcdec_rs::bc7, 4));
    }

    #[test]
    fn signed_channels() {
        // 127 and -128 at the ends, index 0 and 1; then equal ends: index 6 is -1, 7 is 1
        let ends = bc4(&[127, 128, 0b0000_1000, 0, 0, 0, 0, 0], true);
        assert_eq!([ends[0][0], ends[1][0]], [255, 0]);
        let fixed = bc4(&[0, 0, 0b0011_1110, 0, 0, 0, 0, 0], true);
        assert_eq!([fixed[0][0], fixed[1][0], fixed[2][0]], [0, 255, 128]);
        // two sevenths of the way from 127 to -127
        let mixed = bc4(&[127, 129, 3, 0, 0, 0, 0, 0], true);
        assert_eq!(mixed[0][0], 182);
    }
}
