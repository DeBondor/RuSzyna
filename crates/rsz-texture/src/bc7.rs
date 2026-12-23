// SPDX-License-Identifier: MPL-2.0
//! The decoder of BC7 blocks, after the description of the format in the Khronos Data Format Specification.

use crate::decode::{Block, u64_at};

/// How the bits of a block of a mode are used.
struct Mode {
    subsets: u8,
    partition_bits: u32,
    rotation_bits: u32,
    selection_bits: u32,
    colour_bits: u32,
    alpha_bits: u32,
    /// A bit below each endpoint.
    endpoint_parity: bool,
    /// A bit below both endpoints of a subset.
    shared_parity: bool,
    index_bits: u32,
    second_index_bits: u32,
}

const fn mode(
    [
        subsets,
        partition,
        rotation,
        selection,
        colour,
        alpha,
        own,
        shared,
        index,
        second,
    ]: [u8; 10],
) -> Mode {
    Mode {
        subsets,
        partition_bits: partition as u32,
        rotation_bits: rotation as u32,
        selection_bits: selection as u32,
        colour_bits: colour as u32,
        alpha_bits: alpha as u32,
        endpoint_parity: own != 0,
        shared_parity: shared != 0,
        index_bits: index as u32,
        second_index_bits: second as u32,
    }
}

const MODES: [Mode; 8] = [
    mode([3, 4, 0, 0, 4, 0, 1, 0, 3, 0]),
    mode([2, 6, 0, 0, 6, 0, 0, 1, 3, 0]),
    mode([3, 6, 0, 0, 5, 0, 0, 0, 2, 0]),
    mode([2, 6, 0, 0, 7, 0, 1, 0, 2, 0]),
    mode([1, 0, 2, 1, 5, 6, 0, 0, 2, 3]),
    mode([1, 0, 2, 0, 7, 8, 0, 0, 2, 2]),
    mode([1, 0, 0, 0, 7, 7, 1, 0, 4, 0]),
    mode([2, 6, 0, 0, 5, 5, 1, 0, 2, 0]),
];

/// Which of two subsets each texel belongs to: a bit each, the first texel the lowest.
#[rustfmt::skip]
pub(crate) const PARTITIONS_2: [u16; 64] = [
    0xcccc, 0x8888, 0xeeee, 0xecc8, 0xc880, 0xfeec, 0xfec8, 0xec80, 0xc800, 0xffec, 0xfe80, 0xe800, 0xffe8, 0xff00, 0xfff0, 0xf000,
    0xf710, 0x008e, 0x7100, 0x08ce, 0x008c, 0x7310, 0x3100, 0x8cce, 0x088c, 0x3110, 0x6666, 0x366c, 0x17e8, 0x0ff0, 0x718e, 0x399c,
    0xaaaa, 0xf0f0, 0x5a5a, 0x33cc, 0x3c3c, 0x55aa, 0x9696, 0xa55a, 0x73ce, 0x13c8, 0x324c, 0x3bdc, 0x6996, 0xc33c, 0x9966, 0x0660,
    0x0272, 0x04e4, 0x4e40, 0x2720, 0xc936, 0x936c, 0x39c6, 0x639c, 0x9336, 0x9cc6, 0x817e, 0xe718, 0xccf0, 0x0fcc, 0x7744, 0xee22,
];

/// Which of three subsets each texel belongs to: two bits each, the first texel the lowest.
#[rustfmt::skip]
const PARTITIONS_3: [u32; 64] = [
    0xaa685050, 0x6a5a5040, 0x5a5a4200, 0x5450a0a8, 0xa5a50000, 0xa0a05050, 0x5555a0a0, 0x5a5a5050,
    0xaa550000, 0xaa555500, 0xaaaa5500, 0x90909090, 0x94949494, 0xa4a4a4a4, 0xa9a59450, 0x2a0a4250,
    0xa5945040, 0x0a425054, 0xa5a5a500, 0x55a0a0a0, 0xa8a85454, 0x6a6a4040, 0xa4a45000, 0x1a1a0500,
    0x0050a4a4, 0xaaa59090, 0x14696914, 0x69691400, 0xa08585a0, 0xaa821414, 0x50a4a450, 0x6a5a0200,
    0xa9a58000, 0x5090a0a8, 0xa8a09050, 0x24242424, 0x00aa5500, 0x24924924, 0x24499224, 0x50a50a50,
    0x500aa550, 0xaaaa4444, 0x66660000, 0xa5a0a5a0, 0x50a050a0, 0x69286928, 0x44aaaa44, 0x66666600,
    0xaa444444, 0x54a854a8, 0x95809580, 0x96969600, 0xa85454a8, 0x80959580, 0xaa141414, 0x96960000,
    0xaaaa1414, 0xa05050a0, 0xa0a5a5a0, 0x96000000, 0x40804080, 0xa9a8a9a8, 0xaaaaaa44, 0x2a4a5254,
];

/// The texel of the second of two subsets whose index lacks its top bit.
#[rustfmt::skip]
pub(crate) const ANCHORS_2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,
    15,  2,  8,  2,  2,  8,  8, 15,  2,  8,  2,  2,  8,  8,  2,  2,
    15, 15,  6,  8,  2,  8, 15, 15,  2,  8,  2,  2,  2, 15, 15,  6,
     6,  2,  6,  8, 15, 15,  2,  2, 15, 15, 15, 15, 15,  2,  2, 15,
];

/// The same of the second and of the third of three subsets.
#[rustfmt::skip]
const ANCHORS_3: [[u8; 64]; 2] = [
    [
         3,  3, 15, 15,  8,  3, 15, 15,  8,  8,  6,  6,  6,  5,  3,  3,
         3,  3,  8, 15,  3,  3,  6, 10,  5,  8,  8,  6,  8,  5, 15, 15,
         8, 15,  3,  5,  6, 10,  8, 15, 15,  3, 15,  5, 15, 15, 15, 15,
         3, 15,  5,  5,  5,  8,  5, 10,  5, 10,  8, 13, 15, 12,  3,  3,
    ],
    [
        15,  8,  8,  3, 15, 15,  3,  8, 15, 15, 15, 15, 15, 15, 15,  8,
        15,  8, 15,  3, 15,  8, 15,  8,  3, 15,  6, 10, 15, 15, 10,  8,
        15,  3, 15, 10, 10,  8,  9, 10,  6, 15,  8, 15,  3,  6,  6,  8,
        15,  3, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,  3, 15, 15,  8,
    ],
];

const WEIGHTS_2: [u16; 4] = [0, 21, 43, 64];
pub(crate) const WEIGHTS_3: [u16; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
pub(crate) const WEIGHTS_4: [u16; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// The bits of a block, taken from the lowest on.
pub(crate) struct Bits(pub u128);

impl Bits {
    pub fn take(&mut self, count: u32) -> u8 {
        self.take_wide(count) as u8
    }

    /// For more than 8 bits, up to 16.
    pub fn take_wide(&mut self, count: u32) -> u16 {
        let value = self.0 & ((1 << count) - 1);
        self.0 >>= count;
        value as u16
    }
}

/// An endpoint of `bits` bits made 8 bits wide by repeating its top bits.
fn widen(value: u8, bits: u32) -> u8 {
    let value = u32::from(value) << (8 - bits);
    (value | value >> bits) as u8
}

fn weight(index: u8, bits: u32) -> u16 {
    let index = usize::from(index);
    match bits {
        2 => WEIGHTS_2[index],
        3 => WEIGHTS_3[index],
        _ => WEIGHTS_4[index],
    }
}

fn mix(a: u8, b: u8, weight: u16) -> u8 {
    ((u16::from(a) * (64 - weight) + u16::from(b) * weight + 32) >> 6) as u8
}

/// Decodes a block of 16 bytes. The reserved mode gives transparent black, as graphics cards do.
pub(crate) fn decode(block: &[u8]) -> Block {
    let number = block[0].trailing_zeros();
    let Some(mode) = MODES.get(number as usize) else {
        return [[0; 4]; 16];
    };
    let mut bits = Bits(u128::from(u64_at(block, 0)) | u128::from(u64_at(block, 8)) << 64);
    bits.take(number + 1);
    let partition = usize::from(bits.take(mode.partition_bits));
    let rotation = bits.take(mode.rotation_bits);
    let swapped_indices = bits.take(mode.selection_bits) != 0;

    let ends = usize::from(mode.subsets) * 2;
    let mut endpoints = [[0u8; 4]; 6];
    for channel in 0..3 {
        for endpoint in &mut endpoints[..ends] {
            endpoint[channel] = bits.take(mode.colour_bits);
        }
    }
    if mode.alpha_bits > 0 {
        for endpoint in &mut endpoints[..ends] {
            endpoint[3] = bits.take(mode.alpha_bits);
        }
    }
    let (mut colour_bits, mut alpha_bits) = (mode.colour_bits, mode.alpha_bits);
    if mode.endpoint_parity || mode.shared_parity {
        let mut parity = 0;
        for (index, endpoint) in endpoints[..ends].iter_mut().enumerate() {
            if mode.endpoint_parity || index % 2 == 0 {
                parity = bits.take(1);
            }
            *endpoint = endpoint.map(|value| value << 1 | parity);
        }
        colour_bits += 1;
        if alpha_bits > 0 {
            alpha_bits += 1;
        }
    }
    for endpoint in &mut endpoints[..ends] {
        for value in &mut endpoint[..3] {
            *value = widen(*value, colour_bits);
        }
        endpoint[3] = if alpha_bits > 0 {
            widen(endpoint[3], alpha_bits)
        } else {
            255
        };
    }

    let subset_of = |texel: usize| match mode.subsets {
        1 => 0,
        2 => usize::from(PARTITIONS_2[partition] >> texel & 1),
        _ => (PARTITIONS_3[partition] >> (2 * texel) & 3) as usize,
    };
    let is_anchor = |texel: usize| {
        texel == 0
            || match mode.subsets {
                1 => false,
                2 => texel == usize::from(ANCHORS_2[partition]),
                _ => ANCHORS_3
                    .iter()
                    .any(|anchors| texel == usize::from(anchors[partition])),
            }
    };
    let first: [u8; 16] =
        std::array::from_fn(|texel| bits.take(mode.index_bits - u32::from(is_anchor(texel))));
    let second: [u8; 16] = if mode.second_index_bits > 0 {
        std::array::from_fn(|texel| bits.take(mode.second_index_bits - u32::from(texel == 0)))
    } else {
        first
    };
    let first = (first, mode.index_bits);
    let second = (
        second,
        if mode.second_index_bits > 0 {
            mode.second_index_bits
        } else {
            mode.index_bits
        },
    );
    let (colour, alpha) = if swapped_indices {
        (second, first)
    } else {
        (first, second)
    };

    std::array::from_fn(|texel| {
        let subset = subset_of(texel) * 2;
        let (a, b) = (endpoints[subset], endpoints[subset + 1]);
        let colour_weight = weight(colour.0[texel], colour.1);
        let alpha_weight = weight(alpha.0[texel], alpha.1);
        let mut result = [
            mix(a[0], b[0], colour_weight),
            mix(a[1], b[1], colour_weight),
            mix(a[2], b[2], colour_weight),
            mix(a[3], b[3], alpha_weight),
        ];
        if rotation > 0 {
            result.swap(3, usize::from(rotation) - 1);
        }
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reserved_mode_is_transparent() {
        let mut block = [0xff; 16];
        block[0] = 0;
        assert_eq!(decode(&block), [[0; 4]; 16]);
    }

    #[test]
    fn mode_6_from_black_to_white() {
        // colour endpoints 0 and 127, alpha 127 both, parity 0 and 1; index of texel 1 is 15, the others 0
        let mut bits: u128 = 1 << 6;
        for channel in 0..3 {
            bits |= 127 << (7 + channel * 14 + 7);
        }
        bits |= 127 << 49 | 127 << 56 | 1 << 64 | 15 << 68;
        let texels = decode(&bits.to_le_bytes());
        assert_eq!(texels[0], [0, 0, 0, 254]);
        assert_eq!(texels[1], [255; 4]);
        assert_eq!(texels[2], texels[0]);
    }
}
