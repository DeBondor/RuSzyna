// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/texturealpha.cpp, model/Texture.cpp

use crate::decode::{ramp, u64_at};
use crate::format::PixelFormat;

/// The alpha the alpha test of the shadow maps keeps for sure: it discards below a half, and this leaves a margin for the
/// rounding and the filtering of the graphics cards.
pub const ALPHA_TEST_KEPT: u8 = 136;

/// An alpha from which a BC7 texture counts as opaque: encoders which share a bit between colour and alpha can leave
/// opaque alpha at 254 or 251.
const OPAQUE: u8 = 250;

/// Whether every texel of `data` (whole levels one after another) has an alpha of at least [`ALPHA_TEST_KEPT`], so that
/// shadows can be drawn without the alpha test.
///
/// Blocks are judged by what they can decode to, so the answer errs on the side of a translucent texture.
pub fn passes_alpha_test(format: PixelFormat, data: &[u8]) -> bool {
    let blocks = |size: usize, kept: fn(&[u8]) -> bool| data.chunks_exact(size).all(kept);
    match format {
        PixelFormat::Rgba8 => blocks(4, |texel| texel[3] >= ALPHA_TEST_KEPT),
        PixelFormat::Bc1 => blocks(8, bc1_kept),
        // 4 bits of alpha a texel, kept from 8 up
        PixelFormat::Bc2 => blocks(16, |block| {
            u64_at(block, 0) & 0x8888_8888_8888_8888 == 0x8888_8888_8888_8888
        }),
        PixelFormat::Bc3 => blocks(16, bc3_kept),
        PixelFormat::Bc7 => blocks(16, |block| bc7_alpha_from(block, ALPHA_TEST_KEPT)),
        // no alpha at all
        PixelFormat::Bc4
        | PixelFormat::Bc4Signed
        | PixelFormat::Bc5
        | PixelFormat::Bc5Signed
        | PixelFormat::Bc6h
        | PixelFormat::Bc6hSigned => true,
    }
}

/// Whether BC7 data has texels noticeably translucent. The format doesn't say whether its alpha is used.
pub(crate) fn bc7_has_alpha(data: &[u8]) -> bool {
    !data
        .as_chunks::<16>()
        .0
        .iter()
        .all(|block| bc7_alpha_from(block, OPAQUE))
}

/// With the first colour above the second the block has four colours and no alpha; otherwise the index 3 is transparent.
fn bc1_kept(block: &[u8]) -> bool {
    let bits = u64_at(block, 0);
    let (first, second) = (bits as u16, (bits >> 16) as u16);
    let indices = (bits >> 32) as u32;
    first > second || indices & indices >> 1 & 0x5555_5555 == 0
}

fn bc3_kept(block: &[u8]) -> bool {
    let palette = ramp(block);
    let indices = u64_at(block, 0) >> 16;
    (0..16).all(|texel| palette[(indices >> (3 * texel) & 7) as usize] >= ALPHA_TEST_KEPT)
}

/// Whether both ends of every line the alpha of a BC7 block lies on are at least `limit`.
fn bc7_alpha_from(block: &[u8], limit: u8) -> bool {
    let bits = u128::from(u64_at(block, 0)) | u128::from(u64_at(block, 8)) << 64;
    let take = |offset: u32, count: u32| (bits >> offset) as u32 & ((1 << count) - 1);
    let expand = |value: u32, bits: u32| value << (8 - bits) | value >> (2 * bits - 8);
    let limit = u32::from(limit);
    match block[0].trailing_zeros() {
        mode @ (4 | 5) => {
            // one subset with alpha ends of their own, which the rotation swaps with one of the colour channels
            let rotation = take(mode + 1, 2);
            let (colour, alpha) = if mode == 4 { (5, 6) } else { (7, 8) };
            let (width, start) = if rotation == 0 {
                (alpha, 8 + 6 * colour)
            } else {
                (colour, 8 + 2 * colour * (rotation - 1))
            };
            (0..2).all(|end| expand(take(start + end * width, width), width) >= limit)
        }
        // 7 bits of alpha, each end with its own lowest bit
        6 => (0..2).all(|end| take(49 + end * 7, 7) << 1 | take(63 + end, 1) >= limit),
        // two subsets, 5 bits made 6 by the lowest ones
        7 => (0..4).all(|end| expand(take(74 + end * 5, 5) << 1 | take(94 + end, 1), 6) >= limit),
        // the reserved mode decodes to transparent black
        8 => false,
        // modes 0 to 3 hold no alpha
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    // the cases of tests/unit/test_texture_alpha.cpp, and a comparison with the decoder
    use super::*;
    use crate::{ColorSpace, bc7, decode, testing::Noise};

    /// A block of mode 6 with the given alpha ends (7 bits) and their lowest bits.
    fn mode_6(first: u128, second: u128, parity: u128) -> [u8; 16] {
        (1 << 6 | first << 49 | second << 56 | parity << 63).to_le_bytes()
    }

    #[test]
    fn rgba() {
        assert!(passes_alpha_test(
            PixelFormat::Rgba8,
            &[10, 20, 30, 255, 0, 0, 0, 136]
        ));
        assert!(!passes_alpha_test(
            PixelFormat::Rgba8,
            &[10, 20, 30, 255, 0, 0, 0, 135]
        ));
        assert!(!passes_alpha_test(PixelFormat::Rgba8, &[255, 255, 255, 0]));
    }

    #[test]
    fn bc1() {
        let passes = |data: &[u8]| passes_alpha_test(PixelFormat::Bc1, data);
        assert!(passes(&[0x00, 0xf8, 0x1f, 0x00, 0xff, 0xff, 0xff, 0xff]));
        assert!(passes(&[0x1f, 0x00, 0x00, 0xf8, 0x00, 0x55, 0xaa, 0x66]));
        assert!(!passes(&[0x1f, 0x00, 0x00, 0xf8, 0x00, 0x00, 0x30, 0x00]));
        assert!(!passes(&[0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00]));
        assert!(!passes(&[
            0x00, 0xf8, 0x1f, 0x00, 0xff, 0xff, 0xff, 0xff, 0x1f, 0x00, 0x00, 0xf8, 0xc0, 0x00, 0x00, 0x00
        ]));
    }

    #[test]
    fn bc2() {
        let mut block = [0; 16];
        block[..8].fill(0x88);
        assert!(passes_alpha_test(PixelFormat::Bc2, &block));
        block[5] = 0x87;
        assert!(!passes_alpha_test(PixelFormat::Bc2, &block));
    }

    #[test]
    fn bc3() {
        let passes = |data: &[u8]| passes_alpha_test(PixelFormat::Bc3, data);
        let mut block = [0; 16];
        block[..2].fill(255);
        assert!(passes(&block));
        block[1] = 0;
        assert!(passes(&block));
        block[2] = 1;
        assert!(!passes(&block));
        let mut six = [0; 16];
        six[..3].copy_from_slice(&[200, 220, 7]);
        assert!(passes(&six));
        six[2] = 6;
        assert!(!passes(&six));
    }

    #[test]
    fn bc7_ends() {
        let passes = |data: &[u8]| passes_alpha_test(PixelFormat::Bc7, data);
        assert!(passes(&mode_6(127, 127, 2)));
        assert!(!passes(&mode_6(50, 127, 3)));
        let mut mode_1 = [0; 16];
        mode_1[0] = 2;
        assert!(passes(&mode_1));
        assert!(!passes(&[0; 16]));
        // 254 and 251 count as opaque, 248 doesn't
        assert!(!bc7_has_alpha(&mode_6(127, 125, 2)));
        assert!(bc7_has_alpha(&mode_6(127, 124, 0)));
    }

    /// No block said to be kept may decode to a lower alpha.
    #[test]
    fn never_kinder_than_the_decoder() {
        let mut noise = Noise(3);
        let mut kept = 0;
        for round in 0..400_000 {
            let mut block = noise.bytes(16);
            block[0] = (block[0] | 1) << (4 + round % 4);
            if bc7_alpha_from(&block, ALPHA_TEST_KEPT) {
                kept += 1;
                assert!(
                    bc7::decode(&block)
                        .iter()
                        .all(|texel| texel[3] >= ALPHA_TEST_KEPT),
                    "{block:02x?}"
                );
            }
            if bc3_kept(&block) {
                let texels = decode::level(PixelFormat::Bc3, 4, 4, &block, ColorSpace::Srgb).unwrap();
                assert!(
                    texels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|texel| texel[3] >= ALPHA_TEST_KEPT),
                    "{block:02x?}"
                );
            }
        }
        assert!(kept > 10_000, "{kept}");
    }
}
