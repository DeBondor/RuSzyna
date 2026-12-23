// SPDX-License-Identifier: MPL-2.0
//! Software decoding of the block formats, for tools, thumbnails and graphics cards without them. Channels a format
//! doesn't have come out as a graphics card gives them: 0 for colour, 255 for alpha. The colour of BC6H, which reaches far
//! beyond white, is cut off there, or drawn in by [`tone_mapped`].

use crate::error::Error;
use crate::format::{ColorSpace, PixelFormat};
use crate::mip::linear_to_srgb;
use crate::{bc6h, bc7};

/// The 16 texels of a block, row by row in the order they are stored.
pub(crate) type Block = [[u8; 4]; 16];

/// Linear light, 1 being white, as a byte of the given kind.
pub(crate) fn encode_linear(value: f32, color: ColorSpace) -> u8 {
    match color {
        ColorSpace::Srgb => linear_to_srgb(value),
        ColorSpace::Linear => (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
    }
}

/// The bytes of a level, cut to its size.
fn blocks_of(format: PixelFormat, width: u32, height: u32, data: &[u8]) -> Result<&[u8], Error> {
    let needed = format.level_bytes(width, height);
    usize::try_from(needed)
        .ok()
        .and_then(|needed| data.get(..needed))
        .ok_or(Error::DataCutShort {
            width,
            height,
            needed,
            found: data.len() as u64,
        })
}

/// The texels of a level as RGBA8. `data` holds at least the bytes [`PixelFormat::level_bytes`] gives. `color` matters to
/// the formats which hold linear light, BC6H: it says what the bytes are to be taken for afterwards.
pub(crate) fn level(
    format: PixelFormat,
    width: u32,
    height: u32,
    data: &[u8],
    color: ColorSpace,
) -> Result<Vec<u8>, Error> {
    let data = blocks_of(format, width, height, data)?;
    let size = format.block_bytes();
    let hdr = |signed: bool| {
        paint(width, height, data, size, |block| {
            bc6h::decode(block, signed).map(|[r, g, b]| {
                let encode = |value| encode_linear(value, color);
                [encode(r), encode(g), encode(b), 255]
            })
        })
    };
    let ldr = |decode: fn(&[u8]) -> Block| paint(width, height, data, size, decode);
    Ok(match format {
        PixelFormat::Rgba8 => data.to_vec(),
        PixelFormat::Bc1 => ldr(bc1),
        PixelFormat::Bc2 => ldr(bc2),
        PixelFormat::Bc3 => ldr(bc3),
        PixelFormat::Bc4 => ldr(|block| bc4(block, false)),
        PixelFormat::Bc4Signed => ldr(|block| bc4(block, true)),
        PixelFormat::Bc5 => ldr(|block| bc5(block, false)),
        PixelFormat::Bc5Signed => ldr(|block| bc5(block, true)),
        PixelFormat::Bc6h => hdr(false),
        PixelFormat::Bc6hSigned => hdr(true),
        PixelFormat::Bc7 => ldr(bc7::decode),
    })
}

/// How bright a texel looks, of linear light.
fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// A level for people to look at: like [`level`] in sRGB, but with the brightness of BC6H drawn in, so that the brightest
/// of the picture becomes white (the curve of Reinhard with a white point). A picture not brighter than white stays as it is.
pub(crate) fn tone_mapped(
    format: PixelFormat,
    width: u32,
    height: u32,
    data: &[u8],
) -> Result<Vec<u8>, Error> {
    let signed = match format {
        PixelFormat::Bc6h => false,
        PixelFormat::Bc6hSigned => true,
        _ => return level(format, width, height, data, ColorSpace::Srgb),
    };
    let data = blocks_of(format, width, height, data)?;
    let size = format.block_bytes();
    let positive = |block: &[u8]| bc6h::decode(block, signed).map(|texel| texel.map(|value| value.max(0.0)));
    let white = data
        .chunks_exact(size as usize)
        .flat_map(positive)
        .map(luminance)
        .fold(1.0, f32::max);
    Ok(paint(width, height, data, size, |block| {
        positive(block).map(|texel| {
            let light = luminance(texel);
            let gain = (1.0 + light / (white * white)) / (1.0 + light);
            let [r, g, b] = texel.map(|value| linear_to_srgb(value * gain));
            [r, g, b, 255]
        })
    }))
}

/// Puts a level together of its blocks of 4x4 texels, `size` bytes each. `data` holds all of them.
pub(crate) fn paint(
    width: u32,
    height: u32,
    data: &[u8],
    size: u32,
    decode: impl Fn(&[u8]) -> Block,
) -> Vec<u8> {
    let (width, height, size) = (width as usize, height as usize, size as usize);
    let row = width * 4;
    let mut out = vec![0; row * height];
    if out.is_empty() {
        return out;
    }
    let rows = out
        .chunks_mut(row * 4)
        .zip(data.chunks_exact(width.div_ceil(4) * size));
    for (texels, blocks) in rows {
        for (column, block) in blocks.chunks_exact(size).enumerate() {
            let block = decode(block);
            let start = column * 16;
            let end = (start + 16).min(row);
            for (line, source) in texels.chunks_exact_mut(row).zip(block.as_chunks::<4>().0) {
                line[start..end].copy_from_slice(&source.as_flattened()[..end - start]);
            }
        }
    }
    out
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
        let level = |format, data: &[u8]| level(format, 6, 5, data, ColorSpace::Srgb);
        let texels = level(PixelFormat::Bc1, &data).unwrap();
        assert_eq!(texels.len(), 6 * 5 * 4);
        let white: Vec<usize> = (0..30).filter(|&i| texels[i * 4] == 255).collect();
        assert_eq!(white, [4 * 6 + 4, 4 * 6 + 5]);
        assert!(level(PixelFormat::Bc1, &data[..31]).is_err());
    }

    /// A block of mode 11 with both ends of every channel at the given 10 bits.
    fn flat_hdr(ends: [u128; 3]) -> [u8; 16] {
        let bits = (0..6).fold(3u128, |bits, end| bits | ends[end % 3] << (5 + end * 10));
        bits.to_le_bytes()
    }

    #[test]
    fn hdr_colour_is_cut_off_or_drawn_in() {
        // 495 is 1.0 of a half, and a half of that is 33 less: each step of the ten bits is 31 of the 1024 of an exponent
        let half = flat_hdr([462, 462, 462]);
        let texel = |data: &[u8], color| level(PixelFormat::Bc6h, 4, 4, data, color).unwrap()[..4].to_vec();
        assert_eq!(texel(&half, ColorSpace::Linear), [128, 128, 128, 255]);
        assert_eq!(texel(&half, ColorSpace::Srgb), [188, 188, 188, 255]);
        let mapped = |data: &[u8], width| tone_mapped(PixelFormat::Bc6h, width, 4, data).unwrap();
        assert_eq!(mapped(&half, 4)[..4], [188, 188, 188, 255]);
        // beside a texel 64 times as bright as white
        let bright = [half, flat_hdr([693, 693, 693])].concat();
        assert_eq!(texel(&bright[16..], ColorSpace::Srgb), [255; 4]);
        let mapped = mapped(&bright, 8);
        assert_eq!(mapped[16..20], [255; 4]);
        assert!((150..165).contains(&mapped[0]), "{}", mapped[0]);
        // below black there is only black
        let negative = tone_mapped(PixelFormat::Bc6hSigned, 4, 4, &flat_hdr([0x300; 3])).unwrap();
        assert_eq!(negative[..4], [0, 0, 0, 255]);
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
