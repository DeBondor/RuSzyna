// SPDX-License-Identifier: MPL-2.0
use std::sync::LazyLock;

use crate::format::ColorSpace;

/// How many mip levels a whole chain has, down to 1x1.
pub fn full_chain(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

/// The size of a side at a level.
pub(crate) fn extent(side: u32, level: u32) -> u32 {
    side.checked_shr(level).unwrap_or(0).max(1)
}

struct Tables {
    /// Linear light of an sRGB byte, 0 to 65535.
    to_linear: [u16; 256],
    /// The sRGB byte nearest to linear light.
    to_srgb: Vec<u8>,
    to_linear_f32: [f32; 256],
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let decode = |byte: usize| {
        let value = byte as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let encode = |index: u32| {
        let value = f64::from(index) / 65535.0;
        let value = if value <= 0.0031308 {
            value * 12.92
        } else {
            1.055 * value.powf(1.0 / 2.4) - 0.055
        };
        (value * 255.0).round() as u8
    };
    Tables {
        to_linear: std::array::from_fn(|byte| (decode(byte) * 65535.0).round() as u16),
        to_srgb: (0..=65535).map(encode).collect(),
        to_linear_f32: std::array::from_fn(|byte| decode(byte) as f32),
    }
});

pub(crate) fn srgb_to_linear(byte: u8) -> f32 {
    TABLES.to_linear_f32[usize::from(byte)]
}

pub(crate) fn linear_to_srgb(value: f32) -> u8 {
    TABLES.to_srgb[(value.clamp(0.0, 1.0) * 65535.0 + 0.5) as usize]
}

/// The texels of a side which a texel of the next level is the mean of, with weights which sum up to `n`. A side of an odd
/// length gives three, so that the picture doesn't shift.
fn taps(n: u32, index: u32) -> [(usize, u64); 3] {
    let i = index as usize;
    if n == 1 {
        return [(0, 1), (0, 0), (0, 0)];
    }
    let (m, index) = (u64::from(n / 2), u64::from(index));
    if n.is_multiple_of(2) {
        // equal weights, as those of the odd case summing up to n
        return [(2 * i, m), (2 * i + 1, m), (2 * i, 0)];
    }
    [(2 * i, m - index), (2 * i + 1, m), (2 * i + 2, index + 1)]
}

/// The next level of an RGBA8 image, a half of its size rounded down. `data` holds `width * height` texels.
pub(crate) fn halve(data: &[u8], width: u32, height: u32, color: ColorSpace) -> Vec<u8> {
    let (half_width, half_height) = (extent(width, 1), extent(height, 1));
    let row = width as usize * 4;
    let total = u64::from(width) * u64::from(height);
    let tables = &*TABLES;
    let mut out = Vec::with_capacity(half_width as usize * half_height as usize * 4);
    let columns: Vec<_> = (0..half_width).map(|x| taps(width, x)).collect();
    let even = width.is_multiple_of(2) && height.is_multiple_of(2);
    for y in 0..half_height {
        let rows = taps(height, y).map(|(source, weight)| (&data[source * row..(source + 1) * row], weight));
        if even {
            // by far the most common: the mean of four
            let (upper, lower) = (rows[0].0, rows[1].0);
            for (a, b) in upper.as_chunks::<8>().0.iter().zip(lower.as_chunks::<8>().0) {
                for channel in 0..4 {
                    let four = [a[channel], a[channel + 4], b[channel], b[channel + 4]];
                    out.push(if channel == 3 || color == ColorSpace::Linear {
                        (four.iter().map(|&v| u32::from(v)).sum::<u32>() + 2).div_euclid(4) as u8
                    } else {
                        let sum: u32 = four
                            .iter()
                            .map(|&v| u32::from(tables.to_linear[usize::from(v)]))
                            .sum();
                        tables.to_srgb[(sum as usize + 2) / 4]
                    });
                }
            }
            continue;
        }
        for column in &columns {
            let mut sums = [0u64; 4];
            for &(source, vertical) in &rows {
                for &(x, horizontal) in column {
                    let weight = vertical * horizontal;
                    if weight == 0 {
                        continue;
                    }
                    let texel = &source[x * 4..x * 4 + 4];
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum += weight
                            * if channel == 3 || color == ColorSpace::Linear {
                                u64::from(texel[channel])
                            } else {
                                u64::from(tables.to_linear[usize::from(texel[channel])])
                            };
                    }
                }
            }
            for (channel, sum) in sums.into_iter().enumerate() {
                let mean = (sum + total / 2) / total;
                out.push(if channel == 3 || color == ColorSpace::Linear {
                    mean as u8
                } else {
                    tables.to_srgb[mean as usize]
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_of_the_chain() {
        for (width, height, levels) in [
            (1, 1, 1),
            (2, 1, 2),
            (3, 3, 2),
            (4096, 16, 13),
            (0, 0, 1),
            (u32::MAX, 1, 32),
        ] {
            assert_eq!(full_chain(width, height), levels, "{width}x{height}");
        }
        assert_eq!(extent(1024, 3), 128);
        assert_eq!(extent(1024, 40), 1);
    }

    #[test]
    fn every_byte_survives_the_tables() {
        for byte in 0..=255u8 {
            assert_eq!(linear_to_srgb(srgb_to_linear(byte)), byte);
            for (width, height) in [(2, 2), (5, 3), (1, 7), (2, 1), (1, 1)] {
                let data = vec![byte; width * height * 4];
                for color in [ColorSpace::Srgb, ColorSpace::Linear] {
                    let half = halve(&data, width as u32, height as u32, color);
                    assert_eq!(half.len(), (width / 2).max(1) * (height / 2).max(1) * 4);
                    assert!(
                        half.iter().all(|&value| value == byte),
                        "{byte} {width}x{height} {color:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn black_and_white_mix_in_linear_light_but_alpha_does_not() {
        let data = [[0, 0, 0, 0], [255; 4], [255; 4], [0, 0, 0, 0]].concat();
        assert_eq!(halve(&data, 2, 2, ColorSpace::Srgb), [188, 188, 188, 128]);
        assert_eq!(halve(&data, 2, 2, ColorSpace::Linear), [128, 128, 128, 128]);
    }

    #[test]
    fn odd_sides_are_weighted() {
        // 3 texels to 1: a third each
        let data = [[0u8; 4], [30; 4], [60; 4]].concat();
        assert_eq!(halve(&data, 3, 1, ColorSpace::Linear), [30; 4]);
        assert_eq!(halve(&data, 1, 3, ColorSpace::Linear), [30; 4]);
        // 5 texels to 2: weights 2 2 1 and 1 2 2 of 5
        let data = [[0u8; 4], [0; 4], [50; 4], [100; 4], [200; 4]].concat();
        assert_eq!(
            halve(&data, 5, 1, ColorSpace::Linear),
            [[10u8; 4], [130; 4]].concat()
        );
    }
}
