// SPDX-License-Identifier: MPL-2.0
//! Plain texels: those of up to four bytes whose channels are given by bit masks, as in dds and bmp files, and those with
//! more than 8 bits a channel.

use crate::bc6h::from_half;
use crate::decode::encode_linear;
use crate::format::ColorSpace;

/// A run of bits of a texel.
#[derive(Clone, Debug, PartialEq)]
struct Channel {
    shift: u32,
    mask: u32,
    /// What each value of the channel (of its top 8 bits) is as a byte.
    bytes: [u8; 256],
}

impl Channel {
    /// Nothing when the mask isn't one run of bits.
    fn new(mask: u32) -> Option<Self> {
        let shift = mask.trailing_zeros();
        let bits = mask.count_ones();
        if mask == 0 || u64::from(mask >> shift) + 1 != 1 << bits {
            return None;
        }
        // of a channel wider than a byte only the top 8 bits are used
        let used = bits.min(8);
        let mut bytes = [0; 256];
        for (value, byte) in bytes.iter_mut().enumerate().take(1 << used) {
            // the bits repeated until they fill a byte
            let (mut result, mut left) = (0u32, 8i32);
            while left > 0 {
                left -= used as i32;
                result |= if left >= 0 {
                    (value as u32) << left
                } else {
                    value as u32 >> -left
                };
            }
            *byte = result as u8;
        }
        Some(Self {
            shift: shift + bits - used,
            mask: (1 << used) - 1,
            bytes,
        })
    }

    fn of(&self, texel: u32) -> u8 {
        self.bytes[(texel >> self.shift & self.mask) as usize]
    }
}

/// Where the channels of a texel are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    bytes: usize,
    channels: Box<[Option<Channel>; 4]>,
}

impl Layout {
    /// A layout of `bits` (8, 16, 24 or 32) with the masks of red, green, blue and alpha; 0 for a channel there isn't.
    /// The text tells what is wrong with it.
    pub fn new(bits: u32, masks: [u32; 4]) -> Result<Self, String> {
        if !matches!(bits, 8 | 16 | 24 | 32) {
            return Err(format!("{bits} bits a texel"));
        }
        if masks == [0; 4] {
            return Err("texels without channels".to_owned());
        }
        let mut channels = Box::new([const { None }; 4]);
        for (channel, mask) in channels.iter_mut().zip(masks) {
            if mask == 0 {
                continue;
            }
            *channel = Channel::new(mask);
            if channel.is_none() || u64::from(mask) >= 1 << bits {
                return Err(format!("a channel mask of {mask:#x} in {bits} bits"));
            }
        }
        Ok(Self {
            bytes: bits as usize / 8,
            channels,
        })
    }

    pub fn has_alpha(&self) -> bool {
        self.channels[3].is_some()
    }

    pub fn row_bytes(&self, width: u32) -> u64 {
        u64::from(width) * self.bytes as u64
    }

    /// Appends texels as RGBA8: colour which isn't there is 0, alpha 255.
    pub fn convert(&self, texels: &[u8], out: &mut Vec<u8>) {
        out.reserve(texels.len() / self.bytes * 4);
        for texel in texels.chunks_exact(self.bytes) {
            let mut value = [0; 4];
            value[..self.bytes].copy_from_slice(texel);
            let value = u32::from_le_bytes(value);
            let channel =
                |index: usize, absent: u8| self.channels[index].as_ref().map_or(absent, |c| c.of(value));
            out.extend_from_slice(&[channel(0, 0), channel(1, 0), channel(2, 0), channel(3, 255)]);
        }
    }
}

/// Texels of more than 8 bits a channel, the number of the channels with them. They hold linear light, and what is
/// brighter than white is cut off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wide {
    /// Whole numbers of 16 bits, 0 to 1. These are taken as they are, whatever they mean, like those of 8 bits.
    Unsigned(usize),
    /// Floating point numbers of 16 bits.
    Half(usize),
    /// Floating point numbers of 32 bits.
    Float(usize),
    /// Floating point numbers of 11, 11 and 10 bits.
    Packed,
    /// Nine bits a channel and an exponent they share.
    SharedExponent,
}

impl Wide {
    /// The bytes of a texel.
    pub fn bytes(self) -> usize {
        match self {
            Self::Unsigned(channels) | Self::Half(channels) => channels * 2,
            Self::Float(channels) => channels * 4,
            Self::Packed | Self::SharedExponent => 4,
        }
    }

    pub fn has_alpha(self) -> bool {
        matches!(self, Self::Unsigned(4) | Self::Half(4) | Self::Float(4))
    }

    /// The texels as RGBA8, colour which isn't there being 0 and alpha 255.
    pub fn convert(self, texels: &[u8], color: ColorSpace) -> Vec<u8> {
        let mut out = Vec::with_capacity(texels.len() / self.bytes() * 4);
        for texel in texels.chunks_exact(self.bytes()) {
            let word = |at: usize| u16::from_le_bytes([texel[at], texel[at + 1]]);
            let long = |at: usize| u32::from(word(at)) | u32::from(word(at + 2)) << 16;
            let mut values = [0.0, 0.0, 0.0, 1.0];
            match self {
                Self::Unsigned(channels) => {
                    let mut bytes = [0, 0, 0, 255];
                    for (channel, byte) in bytes.iter_mut().enumerate().take(channels) {
                        *byte = ((u32::from(word(channel * 2)) * 255 + 32767) / 65535) as u8;
                    }
                    out.extend(bytes);
                    continue;
                }
                Self::Half(channels) => {
                    for (channel, value) in values.iter_mut().enumerate().take(channels) {
                        *value = from_half(word(channel * 2));
                    }
                }
                Self::Float(channels) => {
                    for (channel, value) in values.iter_mut().enumerate().take(channels) {
                        *value = f32::from_bits(long(channel * 4));
                    }
                }
                Self::Packed => {
                    // like halves without the sign, the last bits of the mantissa missing
                    let bits = long(0);
                    values[0] = from_half((bits & 0x7ff) as u16 * 16);
                    values[1] = from_half((bits >> 11 & 0x7ff) as u16 * 16);
                    values[2] = from_half((bits >> 22) as u16 * 32);
                }
                Self::SharedExponent => {
                    let bits = long(0);
                    let scale = ((bits >> 27) as f32 - 24.0).exp2();
                    for (channel, value) in values.iter_mut().enumerate().take(3) {
                        *value = (bits >> (9 * channel) & 0x1ff) as f32 * scale;
                    }
                }
            }
            // what isn't a number is black
            let [r, g, b, a] = values.map(|value| if value.is_nan() { 0.0 } else { value });
            let colour = |value| encode_linear(value, color);
            out.extend([
                colour(r),
                colour(g),
                colour(b),
                encode_linear(a, ColorSpace::Linear),
            ]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_texels() {
        let halves: Vec<u8> = [0x3c00u16, 0x3800, 0x7e00, 0x3400]
            .iter()
            .flat_map(|half| half.to_le_bytes())
            .collect();
        assert_eq!(
            Wide::Half(4).convert(&halves, ColorSpace::Linear),
            [255, 128, 0, 64]
        );
        // alpha isn't light
        assert_eq!(
            Wide::Half(4).convert(&halves, ColorSpace::Srgb),
            [255, 188, 0, 64]
        );
        let floats: Vec<u8> = [0.5f32, 7.0, -1.0, f32::NAN]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        assert_eq!(
            Wide::Float(4).convert(&floats, ColorSpace::Linear),
            [128, 255, 0, 0]
        );
        assert_eq!(
            Wide::Float(1).convert(&floats[..4], ColorSpace::Linear),
            [128, 0, 0, 255]
        );
        assert_eq!(
            Wide::Unsigned(2).convert(&[255, 255, 0, 128], ColorSpace::Srgb),
            [255, 128, 0, 255]
        );
        // 1, a half and a quarter: exponents 15, 14 and 13
        let packed = 15u32 << 6 | 14 << 17 | 13 << 27;
        assert_eq!(
            Wide::Packed.convert(&packed.to_le_bytes(), ColorSpace::Linear),
            [255, 128, 64, 255]
        );
        // 256 of 512 with the exponent 16 is 1
        let shared = 256u32 | 128 << 9 | 64 << 18 | 16 << 27;
        assert_eq!(
            Wide::SharedExponent.convert(&shared.to_le_bytes(), ColorSpace::Linear),
            [255, 128, 64, 255]
        );
    }

    fn convert(bits: u32, masks: [u32; 4], texels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        Layout::new(bits, masks).unwrap().convert(texels, &mut out);
        out
    }

    #[test]
    fn common_layouts() {
        let bgra = [0xff_0000, 0xff00, 0xff, 0xff00_0000];
        assert_eq!(convert(32, bgra, &[1, 2, 3, 4]), [3, 2, 1, 4]);
        assert_eq!(
            convert(24, [0xff_0000, 0xff00, 0xff, 0], &[1, 2, 3, 4, 5, 6]),
            [3, 2, 1, 255, 6, 5, 4, 255]
        );
        // 5:6:5
        assert_eq!(
            convert(16, [0xf800, 0x7e0, 0x1f, 0], &0xffffu16.to_le_bytes()),
            [255; 4]
        );
        assert_eq!(
            convert(16, [0xf800, 0x7e0, 0x1f, 0], &0x8410u16.to_le_bytes()),
            [132, 130, 132, 255]
        );
        // 1:5:5:5 and 4:4:4:4
        assert_eq!(
            convert(16, [0x7c00, 0x3e0, 0x1f, 0x8000], &0x8001u16.to_le_bytes()),
            [0, 0, 8, 255]
        );
        assert_eq!(
            convert(16, [0xf00, 0xf0, 0xf, 0xf000], &0x1234u16.to_le_bytes()),
            [0x22, 0x33, 0x44, 0x11]
        );
        // grey with alpha
        assert_eq!(convert(16, [0xff, 0xff, 0xff, 0xff00], &[7, 9]), [7, 7, 7, 9]);
        // 10:10:10:2
        let texel = (1023u32 | 512 << 10 | 3 << 30).to_le_bytes();
        assert_eq!(
            convert(32, [0x3ff, 0xf_fc00, 0x3ff0_0000, 0xc000_0000], &texel),
            [255, 128, 0, 255]
        );
    }

    #[test]
    fn broken_masks_are_refused() {
        for (bits, masks) in [
            (12, [15, 0, 0, 0]),
            (16, [0x10000, 0, 0, 0]),
            (32, [0b101, 0, 0, 0]),
            (32, [0; 4]),
            (0, [1, 0, 0, 0]),
        ] {
            assert!(Layout::new(bits, masks).is_err(), "{bits} {masks:x?}");
        }
        assert!(Layout::new(32, [u32::MAX, 0, 0, 0]).is_ok());
    }
}
