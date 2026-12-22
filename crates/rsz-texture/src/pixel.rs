// SPDX-License-Identifier: MPL-2.0
//! Texels of up to four bytes whose channels are given by bit masks, as in dds and bmp files.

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

#[cfg(test)]
mod tests {
    use super::*;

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
