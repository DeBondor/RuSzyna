// SPDX-License-Identifier: MPL-2.0
//! The decoder of BC6H blocks, after the description of the format in the Khronos Data Format Specification.

use crate::bc7::{ANCHORS_2, Bits, PARTITIONS_2, WEIGHTS_3, WEIGHTS_4};
use crate::decode::u64_at;

/// The texels of a block: red, green and blue in linear light, 1 being the white of a screen.
pub(crate) type HdrBlock = [[f32; 3]; 16];

/// A run of bits of an end point: which one, the lowest of its bits held here, and how many there are.
type Field = (usize, u32, u32);

// the end points w, x, y and z of the three channels
const RW: usize = 0;
const RX: usize = 1;
const RY: usize = 2;
const RZ: usize = 3;
const GW: usize = 4;
const GX: usize = 5;
const GY: usize = 6;
const GZ: usize = 7;
const BW: usize = 8;
const BX: usize = 9;
const BY: usize = 10;
const BZ: usize = 11;

/// How a mode lays its end points out.
struct Mode {
    /// The bits of the end point `w`.
    base_bits: u32,
    /// The bits of the others, for each channel.
    delta_bits: [u32; 3],
    /// Whether the others are held as their difference from `w`.
    differences: bool,
    fields: &'static [Field],
}

const fn mode(base_bits: u32, delta_bits: [u32; 3], differences: bool, fields: &'static [Field]) -> Mode {
    Mode {
        base_bits,
        delta_bits,
        differences,
        fields,
    }
}

/// The modes with two subsets, each followed by the number of the partition.
#[rustfmt::skip]
const TWO_SUBSETS: [Mode; 10] = [
    mode(10, [5, 5, 5], true, &[
        (GY, 4, 1), (BY, 4, 1), (BZ, 4, 1), (RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 5), (GZ, 4, 1), (GY, 0, 4), (GX, 0, 5),
        (BZ, 0, 1), (GZ, 0, 4), (BX, 0, 5), (BZ, 1, 1), (BY, 0, 4), (RY, 0, 5), (BZ, 2, 1), (RZ, 0, 5), (BZ, 3, 1),
    ]),
    mode(7, [6, 6, 6], true, &[
        (GY, 5, 1), (GZ, 4, 1), (GZ, 5, 1), (RW, 0, 7), (BZ, 0, 1), (BZ, 1, 1), (BY, 4, 1), (GW, 0, 7), (BY, 5, 1), (BZ, 2, 1),
        (GY, 4, 1), (BW, 0, 7), (BZ, 3, 1), (BZ, 5, 1), (BZ, 4, 1), (RX, 0, 6), (GY, 0, 4), (GX, 0, 6), (GZ, 0, 4), (BX, 0, 6),
        (BY, 0, 4), (RY, 0, 6), (RZ, 0, 6),
    ]),
    mode(11, [5, 4, 4], true, &[
        (RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 5), (RW, 10, 1), (GY, 0, 4), (GX, 0, 4), (GW, 10, 1), (BZ, 0, 1),
        (GZ, 0, 4), (BX, 0, 4), (BW, 10, 1), (BZ, 1, 1), (BY, 0, 4), (RY, 0, 5), (BZ, 2, 1), (RZ, 0, 5), (BZ, 3, 1),
    ]),
    mode(11, [4, 5, 4], true, &[
        (RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 4), (RW, 10, 1), (GZ, 4, 1), (GY, 0, 4), (GX, 0, 5), (GW, 10, 1),
        (GZ, 0, 4), (BX, 0, 4), (BW, 10, 1), (BZ, 1, 1), (BY, 0, 4), (RY, 0, 4), (BZ, 0, 1), (BZ, 2, 1), (RZ, 0, 4), (GY, 4, 1),
        (BZ, 3, 1),
    ]),
    mode(11, [4, 4, 5], true, &[
        (RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 4), (RW, 10, 1), (BY, 4, 1), (GY, 0, 4), (GX, 0, 4), (GW, 10, 1),
        (BZ, 0, 1), (GZ, 0, 4), (BX, 0, 5), (BW, 10, 1), (BY, 0, 4), (RY, 0, 4), (BZ, 1, 1), (BZ, 2, 1), (RZ, 0, 4), (BZ, 4, 1),
        (BZ, 3, 1),
    ]),
    mode(9, [5, 5, 5], true, &[
        (RW, 0, 9), (BY, 4, 1), (GW, 0, 9), (GY, 4, 1), (BW, 0, 9), (BZ, 4, 1), (RX, 0, 5), (GZ, 4, 1), (GY, 0, 4), (GX, 0, 5),
        (BZ, 0, 1), (GZ, 0, 4), (BX, 0, 5), (BZ, 1, 1), (BY, 0, 4), (RY, 0, 5), (BZ, 2, 1), (RZ, 0, 5), (BZ, 3, 1),
    ]),
    mode(8, [6, 5, 5], true, &[
        (RW, 0, 8), (GZ, 4, 1), (BY, 4, 1), (GW, 0, 8), (BZ, 2, 1), (GY, 4, 1), (BW, 0, 8), (BZ, 3, 1), (BZ, 4, 1), (RX, 0, 6),
        (GY, 0, 4), (GX, 0, 5), (BZ, 0, 1), (GZ, 0, 4), (BX, 0, 5), (BZ, 1, 1), (BY, 0, 4), (RY, 0, 6), (RZ, 0, 6),
    ]),
    mode(8, [5, 6, 5], true, &[
        (RW, 0, 8), (BZ, 0, 1), (BY, 4, 1), (GW, 0, 8), (GY, 5, 1), (GY, 4, 1), (BW, 0, 8), (GZ, 5, 1), (BZ, 4, 1), (RX, 0, 5),
        (GZ, 4, 1), (GY, 0, 4), (GX, 0, 6), (GZ, 0, 4), (BX, 0, 5), (BZ, 1, 1), (BY, 0, 4), (RY, 0, 5), (BZ, 2, 1), (RZ, 0, 5),
        (BZ, 3, 1),
    ]),
    mode(8, [5, 5, 6], true, &[
        (RW, 0, 8), (BZ, 1, 1), (BY, 4, 1), (GW, 0, 8), (BY, 5, 1), (GY, 4, 1), (BW, 0, 8), (BZ, 5, 1), (BZ, 4, 1), (RX, 0, 5),
        (GZ, 4, 1), (GY, 0, 4), (GX, 0, 5), (BZ, 0, 1), (GZ, 0, 4), (BX, 0, 6), (BY, 0, 4), (RY, 0, 5), (BZ, 2, 1), (RZ, 0, 5),
        (BZ, 3, 1),
    ]),
    mode(6, [6, 6, 6], false, &[
        (RW, 0, 6), (GZ, 4, 1), (BZ, 0, 1), (BZ, 1, 1), (BY, 4, 1), (GW, 0, 6), (GY, 5, 1), (BY, 5, 1), (BZ, 2, 1), (GY, 4, 1),
        (BW, 0, 6), (GZ, 5, 1), (BZ, 3, 1), (BZ, 5, 1), (BZ, 4, 1), (RX, 0, 6), (GY, 0, 4), (GX, 0, 6), (GZ, 0, 4), (BX, 0, 6),
        (BY, 0, 4), (RY, 0, 6), (RZ, 0, 6),
    ]),
];

/// The modes with a single subset. The top bits of `w` are held from the highest down.
#[rustfmt::skip]
const ONE_SUBSET: [Mode; 4] = [
    mode(10, [10, 10, 10], false, &[(RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 10), (GX, 0, 10), (BX, 0, 10)]),
    mode(11, [9, 9, 9], true, &[
        (RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 9), (RW, 10, 1), (GX, 0, 9), (GW, 10, 1), (BX, 0, 9), (BW, 10, 1),
    ]),
    mode(12, [8, 8, 8], true, &[
        (RW, 0, 10), (GW, 0, 10), (BW, 0, 10), (RX, 0, 8), (RW, 11, 1), (RW, 10, 1), (GX, 0, 8), (GW, 11, 1), (GW, 10, 1),
        (BX, 0, 8), (BW, 11, 1), (BW, 10, 1),
    ]),
    mode(16, [4, 4, 4], true, &[
        (RW, 0, 10), (GW, 0, 10), (BW, 0, 10),
        (RX, 0, 4), (RW, 15, 1), (RW, 14, 1), (RW, 13, 1), (RW, 12, 1), (RW, 11, 1), (RW, 10, 1),
        (GX, 0, 4), (GW, 15, 1), (GW, 14, 1), (GW, 13, 1), (GW, 12, 1), (GW, 11, 1), (GW, 10, 1),
        (BX, 0, 4), (BW, 15, 1), (BW, 14, 1), (BW, 13, 1), (BW, 12, 1), (BW, 11, 1), (BW, 10, 1),
    ]),
];

/// The mode the first bits of a block name, and whether it has two subsets; nothing for a reserved one.
fn mode_of(bits: &mut Bits) -> Option<(&'static Mode, bool)> {
    let low = bits.take(2);
    if low < 2 {
        return Some((&TWO_SUBSETS[usize::from(low)], true));
    }
    let high = usize::from(bits.take(3));
    if low == 2 {
        TWO_SUBSETS.get(2 + high).map(|mode| (mode, true))
    } else {
        ONE_SUBSET.get(high).map(|mode| (mode, false))
    }
}

fn extend_sign(value: i32, bits: u32) -> i32 {
    value << (32 - bits) >> (32 - bits)
}

/// An end point of `bits` bits spread over the whole range: 16 bits, or 15 and a sign.
fn unquantize(value: i32, bits: u32, signed: bool) -> i32 {
    if !signed {
        return if bits >= 15 || value == 0 {
            value
        } else if value == (1 << bits) - 1 {
            0xffff
        } else {
            ((value << 16) + 0x8000) >> bits
        };
    }
    if bits >= 16 {
        return value;
    }
    let size = value.abs();
    let size = if size == 0 {
        0
    } else if size >= (1 << (bits - 1)) - 1 {
        0x7fff
    } else {
        ((size << 15) + 0x4000) >> (bits - 1)
    };
    if value < 0 { -size } else { size }
}

/// The bits of the half float a mixed value stands for.
fn half_of(value: i32, signed: bool) -> u16 {
    if signed {
        let size = ((value.abs() * 31) >> 5) as u16;
        if value < 0 && size != 0 {
            0x8000 | size
        } else {
            size
        }
    } else {
        ((value * 31) >> 6) as u16
    }
}

/// The number a half float holds. What isn't a number becomes 0, infinity the largest half: textures have no use of them.
pub(crate) fn from_half(half: u16) -> f32 {
    let mantissa = f32::from(half & 0x3ff);
    let size = match half >> 10 & 31 {
        0 => mantissa / 16_777_216.0,
        31 if mantissa != 0.0 => 0.0,
        31 => 65504.0,
        exponent => (1.0 + mantissa / 1024.0) * f32::from(exponent as i16 - 15).exp2(),
    };
    if half & 0x8000 != 0 { -size } else { size }
}

/// The texels as half floats. A block of a reserved mode is black, as the graphics cards have it.
fn decode_half(block: &[u8], signed: bool) -> [[u16; 3]; 16] {
    let mut bits = Bits(u128::from(u64_at(block, 0)) | u128::from(u64_at(block, 8)) << 64);
    let Some((mode, two_subsets)) = mode_of(&mut bits) else {
        return [[0; 3]; 16];
    };
    let mut ends = [0i32; 12];
    for &(end, shift, count) in mode.fields {
        ends[end] |= i32::from(bits.take_wide(count)) << shift;
    }
    let partition = usize::from(if two_subsets { bits.take(5) } else { 0 });
    for (channel, ends) in ends.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if signed {
            ends[0] = extend_sign(ends[0], mode.base_bits);
        }
        let first = ends[0];
        for end in &mut ends[1..] {
            if mode.differences || signed {
                *end = extend_sign(*end, mode.delta_bits[channel]);
            }
            if mode.differences {
                *end = (*end + first) & ((1 << mode.base_bits) - 1);
                if signed {
                    *end = extend_sign(*end, mode.base_bits);
                }
            }
        }
        *ends = ends.map(|end| unquantize(end, mode.base_bits, signed));
    }

    let index_bits = if two_subsets { 3 } else { 4 };
    std::array::from_fn(|texel| {
        let second = two_subsets && PARTITIONS_2[partition] >> texel & 1 == 1;
        let anchor = texel == 0 || two_subsets && texel == usize::from(ANCHORS_2[partition]);
        let index = usize::from(bits.take(index_bits - u32::from(anchor)));
        let weight = i32::from(if two_subsets {
            WEIGHTS_3[index]
        } else {
            WEIGHTS_4[index]
        });
        std::array::from_fn(|channel| {
            let start = channel * 4 + if second { 2 } else { 0 };
            let mixed = (ends[start] * (64 - weight) + ends[start + 1] * weight + 32) >> 6;
            half_of(mixed, signed)
        })
    })
}

/// Decodes a block of 16 bytes.
pub(crate) fn decode(block: &[u8], signed: bool) -> HdrBlock {
    decode_half(block, signed).map(|texel| texel.map(from_half))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Noise;

    #[test]
    fn halves() {
        for (half, value) in [
            (0, 0.0),
            (0x3c00, 1.0),
            (0xc000, -2.0),
            (0x3555, 0.333_251_95),
            (1, 5.960_464_5e-8),
            (0x7bff, 65504.0),
            (0x7c00, 65504.0),
            (0x7e00, 0.0),
        ] {
            assert_eq!(from_half(half), value, "{half:#x}");
        }
    }

    #[test]
    fn a_flat_block() {
        // mode 11, both ends of all the channels at 495 of 10 bits: 1.0 is the half 0x3c00, 64 / 31 of that is spread
        let mut bits = 3u128;
        for end in 0..6 {
            bits |= 0x1ef << (5 + end * 10);
        }
        let texels = decode(&bits.to_le_bytes(), false);
        assert!(
            texels.iter().flatten().all(|value| (value - 1.0).abs() < 0.01),
            "{texels:?}"
        );
    }

    /// Every mode, signed and not, against the decoder of the crate `bcdec_rs`, bit by bit.
    #[test]
    fn agrees_with_bcdec() {
        let mut noise = Noise(5);
        for round in 0..200_000u32 {
            let mut block = noise.bytes(16);
            block[0] = block[0] & 0xe0 | (round % 32) as u8;
            for signed in [false, true] {
                let mut expected = [0u16; 48];
                bcdec_rs::bc6h_half(&block, &mut expected, 12, signed);
                let found = decode_half(&block, signed);
                assert_eq!(found.as_flattened(), expected, "{block:02x?} signed {signed}");
            }
        }
    }
}
