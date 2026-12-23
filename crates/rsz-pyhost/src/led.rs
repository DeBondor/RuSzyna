// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreenkernels.cpp
//! The glow of the displays made of diodes: what `led_util.render_post` does in Python, to the very same bytes.

/// The light of a diode in its own place is multiplied by this, and at a distance `d` by `GLOW / (GLOW + d * d)`.
const GLOW: f64 = 0.08;
/// How far the light reaches, as `GLOW + d * d`.
const REACH: f64 = 20.0;
/// Whole diodes that is.
const RADIUS: usize = 4;
/// The longest side of a display.
const LONGEST_SIDE: usize = 4096;

/// Makes the picture of a display, 4 bytes for a pixel, from one with a pixel for a diode: every diode becomes 2 x 2
/// pixels, of which those to the right and below are darker, in a black frame 1 pixel wide. With `bloom` a diode also
/// gets the light of those around it. Gives nothing when the sizes don't fit the pixels.
pub fn post(pixels: &[u8], width: usize, height: usize, bloom: bool) -> Option<Vec<u8>> {
    let sides = 1..=LONGEST_SIDE;
    if !sides.contains(&width) || !sides.contains(&height) || pixels.len() != width * height * 4 {
        return None;
    }
    let light = if bloom {
        glow(pixels, width, height)
    } else {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[red, green, blue, _]| [red, green, blue].map(f64::from))
            .collect()
    };

    let (wide, high) = (width * 2 + 2, height * 2 + 2);
    let mut picture = [0, 0, 0, 255].repeat(wide * high);
    // by the number of dark sides a pixel is at
    let shades = [1.0, 1.0 - 0.15, 1.0 - 2.0 * 0.15];
    for (y, row) in light.chunks_exact(width).enumerate() {
        for lower in 0..2 {
            let start = ((y * 2 + lower + 1) * wide + 1) * 4;
            for (pair, diode) in picture[start..start + width * 8]
                .as_chunks_mut::<8>()
                .0
                .iter_mut()
                .zip(row)
            {
                for (right, pixel) in pair.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    for (byte, light) in pixel.iter_mut().zip(diode) {
                        // cut off, then held to a byte, as Python and Pillow do
                        *byte = (light * shades[lower + right]) as u8;
                    }
                }
            }
        }
    }
    Some(picture)
}

/// The light every diode shows, in whole numbers, which may be over 255.
///
/// The original gathers for each diode the light of those around it, column by column. Here each lit diode gives its
/// light to those around it, in the same order, so that every sum is made of the same numbers one after another and
/// comes out the same to the last bit; the dark ones, which are most of a display, add nothing and are passed over.
fn glow(pixels: &[u8], width: usize, height: usize) -> Vec<[f64; 3]> {
    let mut sums = vec![[0.0; 3]; width * height];
    let squares = [0_usize, 1, 2, 3, 4].map(|distance| (distance * distance) as f64);
    for x in 0..width {
        for y in 0..height {
            let at = (y * width + x) * 4;
            let own = [pixels[at], pixels[at + 1], pixels[at + 2]];
            if own == [0; 3] {
                continue;
            }
            let own = own.map(f64::from);
            for to_y in y.saturating_sub(RADIUS)..(y + RADIUS + 1).min(height) {
                let row = to_y * width;
                for to_x in x.saturating_sub(RADIUS)..(x + RADIUS + 1).min(width) {
                    let distance = (GLOW + squares[x.abs_diff(to_x)]) + squares[y.abs_diff(to_y)];
                    if distance > REACH {
                        continue;
                    }
                    for (sum, own) in sums[row + to_x].iter_mut().zip(own) {
                        *sum += own / distance;
                    }
                }
            }
        }
    }
    for sum in sums.iter_mut().flatten() {
        *sum = (*sum * GLOW).trunc();
    }
    sums
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The loop as `led_util` has it, to compare with.
    fn gathered(pixels: &[u8], width: usize, height: usize) -> Vec<[f64; 3]> {
        let mut result = Vec::new();
        for y in 0..height as i64 {
            for x in 0..width as i64 {
                let mut sum = [0.0; 3];
                for i in (x - 6).max(0)..(x + 7).min(width as i64) {
                    let m = GLOW + ((i - x) * (i - x)) as f64;
                    for j in (y - 6).max(0)..(y + 7).min(height as i64) {
                        let s = m + ((j - y) * (j - y)) as f64;
                        if m > 20.0 || s > 20.0 {
                            continue;
                        }
                        let at = (j as usize * width + i as usize) * 4;
                        for channel in 0..3 {
                            sum[channel] += f64::from(pixels[at + channel]) / s;
                        }
                    }
                }
                result.push(sum.map(|value| (value * GLOW).trunc()));
            }
        }
        result
    }

    #[test]
    fn giving_light_is_the_same_as_gathering_it() {
        let (width, height) = (23, 11);
        let pixels: Vec<u8> = (0..width * height * 4)
            .map(|n| if n / 4 % 3 == 0 { (n * 73 % 251) as u8 } else { 0 })
            .collect();
        assert_eq!(glow(&pixels, width, height), gathered(&pixels, width, height));
    }

    #[test]
    fn a_diode_becomes_four_pixels_in_a_black_frame() {
        let picture = post(&[200, 100, 20, 255], 1, 1, false).unwrap();
        let pixel = |x: usize, y: usize| &picture[(y * 4 + x) * 4..][..4];
        assert_eq!(picture.len(), 4 * 4 * 4);
        assert_eq!(pixel(0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(1, 1), [200, 100, 20, 255]);
        assert_eq!(pixel(2, 1), [170, 85, 17, 255]);
        assert_eq!(pixel(1, 2), [170, 85, 17, 255]);
        assert_eq!(pixel(2, 2), [140, 70, 14, 255]);
        assert_eq!(pixel(3, 3), [0, 0, 0, 255]);
    }

    #[test]
    fn light_over_the_top_stays_at_the_top() {
        let picture = post(&[255; 5 * 5 * 4], 5, 5, true).unwrap();
        assert!(glow(&[255; 5 * 5 * 4], 5, 5)[12][0] > 255.0);
        // the last pixel of the diode in the middle: 0.7 of more than 255 / 0.7
        assert_eq!(picture[(6 * 12 + 6) * 4], 255);
    }

    #[test]
    fn sizes_which_do_not_fit_are_refused() {
        assert_eq!(post(&[0; 16], 2, 3, true), None);
        assert_eq!(post(&[], 0, 0, true), None);
        assert_eq!(post(&[], usize::MAX, 4, true), None);
    }
}
