// SPDX-License-Identifier: MPL-2.0
//! The decoder of ETC1, ETC2 and EAC blocks, after the description of the formats in the Khronos Data Format
//! Specification. Graphics cards of desktop computers don't take them, so they are always decoded.

use crate::decode::Block;

/// Which of the formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Colour alone, 8 bytes a block.
    Rgb,
    /// Colour with an alpha of one bit, 8 bytes.
    Punchthrough,
    /// Eight bytes of alpha and eight of colour.
    Rgba,
}

impl Kind {
    pub fn block_bytes(self) -> u32 {
        if self == Self::Rgba { 16 } else { 8 }
    }
}

const MODIFIERS: [[i32; 2]; 8] = [
    [2, 8],
    [5, 17],
    [9, 29],
    [13, 42],
    [18, 60],
    [24, 80],
    [33, 106],
    [47, 183],
];

const DISTANCES: [i32; 8] = [3, 6, 11, 16, 23, 32, 41, 64];

const ALPHA_MODIFIERS: [[i32; 8]; 16] = [
    [-3, -6, -9, -15, 2, 5, 8, 14],
    [-3, -7, -10, -13, 2, 6, 9, 12],
    [-2, -5, -8, -13, 1, 4, 7, 12],
    [-2, -4, -6, -13, 1, 3, 5, 12],
    [-3, -6, -8, -12, 2, 5, 7, 11],
    [-3, -7, -9, -11, 2, 6, 8, 10],
    [-4, -7, -8, -11, 3, 6, 7, 10],
    [-3, -5, -8, -11, 2, 4, 7, 10],
    [-2, -6, -8, -10, 1, 5, 7, 9],
    [-2, -5, -8, -10, 1, 4, 7, 9],
    [-2, -4, -8, -10, 1, 3, 7, 9],
    [-2, -5, -7, -10, 1, 4, 6, 9],
    [-3, -4, -7, -10, 2, 3, 6, 9],
    [-1, -2, -3, -10, 0, 1, 2, 9],
    [-4, -6, -8, -9, 3, 5, 7, 8],
    [-3, -5, -7, -9, 2, 4, 6, 8],
];

/// `count` bits of a block, the lowest of them at `low`. The first byte of a block holds its highest bits.
fn field(bits: u64, low: u32, count: u32) -> i32 {
    (bits >> low & ((1 << count) - 1)) as i32
}

fn number(block: &[u8]) -> u64 {
    block
        .iter()
        .take(8)
        .fold(0, |sum, &byte| sum << 8 | u64::from(byte))
}

fn shifted(colour: [i32; 3], by: i32) -> [u8; 4] {
    let channel = |value: i32| (value + by).clamp(0, 255) as u8;
    [channel(colour[0]), channel(colour[1]), channel(colour[2]), 255]
}

/// The palette of a T or an H block.
fn paint(bits: u64, t_block: bool) -> [[u8; 4]; 4] {
    let four = |parts: [i32; 3]| parts.map(|value| value * 17);
    if t_block {
        let first = four([
            field(bits, 59, 2) << 2 | field(bits, 56, 2),
            field(bits, 52, 4),
            field(bits, 48, 4),
        ]);
        let second = four([field(bits, 44, 4), field(bits, 40, 4), field(bits, 36, 4)]);
        let distance = DISTANCES[(field(bits, 34, 2) << 1 | field(bits, 32, 1)) as usize];
        [
            shifted(first, 0),
            shifted(second, distance),
            shifted(second, 0),
            shifted(second, -distance),
        ]
    } else {
        let first = four([
            field(bits, 59, 4),
            field(bits, 56, 3) << 1 | field(bits, 52, 1),
            field(bits, 51, 1) << 3 | field(bits, 47, 3),
        ]);
        let second = four([field(bits, 43, 4), field(bits, 39, 4), field(bits, 35, 4)]);
        let order = i32::from(first >= second);
        let distance = DISTANCES[(field(bits, 34, 1) << 2 | field(bits, 32, 1) << 1 | order) as usize];
        [
            shifted(first, distance),
            shifted(first, -distance),
            shifted(second, distance),
            shifted(second, -distance),
        ]
    }
}

/// A block of a colour slowly changing across it.
fn planar(bits: u64) -> Block {
    let six = |value: i32| value << 2 | value >> 4;
    let seven = |value: i32| value << 1 | value >> 6;
    let origin = [
        six(field(bits, 57, 6)),
        seven(field(bits, 56, 1) << 6 | field(bits, 49, 6)),
        six(field(bits, 48, 1) << 5 | field(bits, 43, 2) << 3 | field(bits, 39, 3)),
    ];
    let across = [
        six(field(bits, 34, 5) << 1 | field(bits, 32, 1)),
        seven(field(bits, 25, 7)),
        six(field(bits, 19, 6)),
    ];
    let down = [
        six(field(bits, 13, 6)),
        seven(field(bits, 6, 7)),
        six(field(bits, 0, 6)),
    ];
    std::array::from_fn(|texel| {
        let (x, y) = (texel as i32 % 4, texel as i32 / 4);
        let channel = |i: usize| {
            let value = x * (across[i] - origin[i]) + y * (down[i] - origin[i]) + 4 * origin[i] + 2;
            (value >> 2).clamp(0, 255) as u8
        };
        [channel(0), channel(1), channel(2), 255]
    })
}

fn colour(block: &[u8], punchthrough: bool) -> Block {
    let bits = number(block);
    let flag = field(bits, 33, 1) == 1;
    // with an alpha of one bit the blocks are always of the second kind, and the flag tells whether they are opaque
    let differential = flag || punchthrough;
    let transparent = punchthrough && !flag;
    // the texels go down the columns
    let index_of = |texel: usize| {
        let at = (texel % 4 * 4 + texel / 4) as u32;
        (field(bits, 16 + at, 1) << 1 | field(bits, at, 1)) as usize
    };
    let bases = if differential {
        let first = [59, 51, 43].map(|low| field(bits, low, 5));
        let steps = [56, 48, 40].map(|low| field(bits, low, 3) << 29 >> 29);
        let second = [0, 1, 2].map(|i| first[i] + steps[i]);
        let outside = second.map(|value| !(0..32).contains(&value));
        // a sum out of range names one of the kinds ETC2 added
        if outside[0] || outside[1] {
            let palette = paint(bits, outside[0]);
            return std::array::from_fn(|texel| match index_of(texel) {
                2 if transparent => [0; 4],
                index => palette[index],
            });
        }
        if outside[2] {
            return planar(bits);
        }
        [first, second].map(|colour| colour.map(|value| value << 3 | value >> 2))
    } else {
        [[60, 52, 44], [56, 48, 40]].map(|lows| lows.map(|low| field(bits, low, 4) * 17))
    };
    let tables = [field(bits, 37, 3), field(bits, 34, 3)].map(|table| MODIFIERS[table as usize]);
    let stacked = field(bits, 32, 1) == 1;
    std::array::from_fn(|texel| {
        let half = usize::from(if stacked { texel / 4 >= 2 } else { texel % 4 >= 2 });
        let [small, large] = tables[half];
        let by = match index_of(texel) {
            0 if transparent => 0,
            2 if transparent => return [0; 4],
            0 => small,
            1 => large,
            2 => -small,
            _ => -large,
        };
        shifted(bases[half], by)
    })
}

/// Decodes a block of [`Kind::block_bytes`].
pub(crate) fn decode(kind: Kind, block: &[u8]) -> Block {
    if kind != Kind::Rgba {
        return colour(block, kind == Kind::Punchthrough);
    }
    let (alpha, block) = block.split_at(8);
    let bits = number(alpha);
    let (base, factor) = (field(bits, 56, 8), field(bits, 52, 4));
    let modifiers = &ALPHA_MODIFIERS[field(bits, 48, 4) as usize];
    let mut texels = colour(block, false);
    for (index, texel) in texels.iter_mut().enumerate() {
        let at = (index % 4 * 4 + index / 4) as u32;
        let modifier = modifiers[field(bits, 45 - 3 * at, 3) as usize];
        texel[3] = (base + modifier * factor).clamp(0, 255) as u8;
    }
    texels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Noise;

    /// Random blocks, which reach every kind of them, against the crate `texture2ddecoder`.
    #[test]
    fn agrees_with_another_decoder() {
        type Decoder = fn(&[u8], usize, usize, &mut [u32]) -> Result<(), &'static str>;
        let decoders: [(Kind, Decoder); 3] = [
            (Kind::Rgb, texture2ddecoder::decode_etc2_rgb),
            (Kind::Punchthrough, texture2ddecoder::decode_etc2_rgba1),
            (Kind::Rgba, texture2ddecoder::decode_etc2_rgba8),
        ];
        let mut noise = Noise(13);
        for (kind, theirs) in decoders {
            for _ in 0..200_000 {
                let block = noise.bytes(kind.block_bytes() as usize);
                let mut expected = [0u32; 16];
                theirs(&block, 4, 4, &mut expected).unwrap();
                let found = decode(kind, &block);
                for (ours, theirs) in found.iter().zip(expected) {
                    let [blue, green, red, alpha] = theirs.to_le_bytes();
                    // a transparent texel has no colour to compare
                    let same = *ours == [red, green, blue, alpha] || ours[3] == 0 && alpha == 0;
                    assert!(
                        same,
                        "{kind:?} {block:02x?}: {ours:?} {:?}",
                        [red, green, blue, alpha]
                    );
                }
            }
        }
    }
}
