// SPDX-License-Identifier: MPL-2.0
//! From two pictures of one thing, before white and before black, to one with a transparent background.
//!
//! What is the same in both is opaque, what is as different as the backgrounds is not there, and glass is between. So the edges have no
//! colour of any background in them, and panes let through whatever the picture is laid on.

use rayon::prelude::*;
use rsz_texture::Image;

/// Colours up to here are shown as they are; what is brighter comes nearer and nearer to white.
const SHOULDER: f32 = 0.82;
/// Only colours about as dark as this are lifted.
const DARK: f32 = 0.035;
/// What is less opaque than this is noise.
const NOTHING: f32 = 1.0 / 512.0;

/// Linear colours of half floats, red, green, blue and a fourth number nobody looks at, the top row first.
#[derive(Clone, Copy, Debug)]
pub struct Shot<'s> {
    /// Eight bytes for each pixel.
    pub bytes: &'s [u8],
    /// Pixels in a row.
    pub width: usize,
}

impl Shot<'_> {
    /// The average colour of some columns and rows.
    pub fn average(&self, columns: std::ops::Range<usize>, rows: std::ops::Range<usize>) -> [f32; 3] {
        let count = (columns.len() * rows.len()).max(1) as f32;
        let mut sum = [0.0; 3];
        let lines = self.bytes.chunks_exact((self.width * 8).max(1));
        for line in lines.skip(rows.start).take(rows.len()) {
            for x in columns.clone() {
                let own = pixel(line, x);
                for (sum, own) in sum.iter_mut().zip(own) {
                    *sum += own / count;
                }
            }
        }
        sum
    }
}

/// How the numbers of the shots are read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// What the empty background is in the shot before white.
    pub white: [f32; 3],
    /// And in the one before black, which the air gives a little light.
    pub black: [f32; 3],
    /// What a colour is multiplied by, so that a white wall in the light of the studio is 1.
    pub gain: [f32; 3],
}

/// The number a half float stands for.
fn from_half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let fraction = f32::from(bits & 0x3ff);
    match (bits >> 10) & 0x1f {
        0 => sign * fraction / 16_777_216.0,
        // no number, or more than any
        31 => sign * 65_504.0,
        exponent => {
            let bits = (u32::from(exponent) + 112) << 23 | u32::from(bits & 0x3ff) << 13;
            sign * f32::from_bits(bits)
        }
    }
}

/// The curve of the brightness: straight, with a soft end.
fn shown(light: f32) -> f32 {
    if light <= SHOULDER {
        return light.max(0.0);
    }
    let room = 1.0 - SHOULDER;
    SHOULDER + room * (1.0 - rsz_core::math::exp(f64::from((SHOULDER - light) / room)) as f32)
}

/// A colour with more light in its darkest parts, `by` times as much in black. Its shades stay what they are.
fn lifted(colour: [f32; 3], by: f32) -> [f32; 3] {
    let brightest = colour.iter().copied().fold(0.0, f32::max);
    let more = 1.0 + by * DARK / (brightest + DARK);
    colour.map(|channel| channel * more)
}

/// A linear number as it is written into a picture.
fn encoded(light: f32) -> u8 {
    let light = light.clamp(0.0, 1.0);
    let value = if light <= 0.003_130_8 {
        light * 12.92
    } else {
        1.055 * rsz_core::math::pow(f64::from(light), 1.0 / 2.4) as f32 - 0.055
    };
    (value * 255.0).round() as u8
}

fn pixel(row: &[u8], x: usize) -> [f32; 3] {
    let bytes = row.get(x * 8..x * 8 + 6).unwrap_or(&[0; 6]);
    [0, 2, 4].map(|at| from_half(u16::from_le_bytes([bytes[at], bytes[at + 1]])))
}

/// The light of a pixel which belongs to the thing, times its opacity, and that opacity.
fn sample(white: [f32; 3], black: [f32; 3], reading: &Reading, lift: f32) -> [f32; 4] {
    let mut opacity = 0.0;
    for channel in 0..3 {
        let whole = (reading.white[channel] - reading.black[channel]).max(1e-3);
        opacity += 1.0 - (white[channel] - black[channel]) / whole;
    }
    let opacity = (opacity / 3.0).clamp(0.0, 1.0);
    if opacity < NOTHING {
        return [0.0; 4];
    }
    // the curve is laid on what is seen and not on a share of it, or edges before the dark would be brighter
    let light = [0, 1, 2].map(|channel| {
        let own = (black[channel] - reading.black[channel]).max(0.0) * reading.gain[channel];
        own / opacity
    });
    let [red, green, blue] = lifted(light, lift).map(|channel| shown(channel) * opacity);
    [red, green, blue, opacity]
}

/// Puts both shots together. Each pixel of the picture is made of `finer` by `finer` of theirs. `lift` tells how much light the darkest
/// colours of a row get more. Nothing when a shot is too small.
pub fn cut_out(
    white: Shot<'_>,
    black: Shot<'_>,
    finer: usize,
    reading: &Reading,
    lift: impl Fn(usize) -> f32 + Sync,
) -> Option<Image> {
    let finer = finer.max(1);
    let row = white.width * 8;
    if white.width != black.width || white.bytes.len() != black.bytes.len() || row == 0 {
        return None;
    }
    let (width, height) = (white.width / finer, white.bytes.len() / row / finer);
    if width == 0 || height == 0 {
        return None;
    }
    // a pixel of glass or of the edge is seldom, one of nothing or of the thing alone is not
    let codes: Vec<u8> = (0..=4096).map(|step| encoded(step as f32 / 4096.0)).collect();
    let code = |light: f32| codes[(light.clamp(0.0, 1.0) * 4096.0).round() as usize];
    let mut rgba = vec![0; width * height * 4];
    rgba.par_chunks_exact_mut(width * 4)
        .enumerate()
        .for_each(|(y, line)| {
            let lift = lift(y);
            let rows: Vec<(&[u8], &[u8])> = (y * finer..(y + 1) * finer)
                .map(|own| {
                    let part = own * row..(own + 1) * row;
                    (&white.bytes[part.clone()], &black.bytes[part])
                })
                .collect();
            for (x, out) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let mut sum = [0.0; 4];
                for (white, black) in &rows {
                    for x in x * finer..(x + 1) * finer {
                        let own = sample(pixel(white, x), pixel(black, x), reading, lift);
                        for (sum, own) in sum.iter_mut().zip(own) {
                            *sum += own;
                        }
                    }
                }
                let opacity = sum[3] / (finer * finer) as f32;
                let alpha = (opacity * 255.0).round() as u8;
                if alpha > 0 {
                    let light = [0, 1, 2].map(|channel| dark_code(sum[channel] / sum[3], &code));
                    out.copy_from_slice(&[light[0], light[1], light[2], alpha]);
                }
            }
        });
    Some(Image {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

/// The steps of the table are too wide for the darkest colours.
fn dark_code(light: f32, code: &impl Fn(f32) -> u8) -> u8 {
    if light < 0.01 { encoded(light) } else { code(light) }
}

/// The columns and the rows something is seen in: first and one past the last of each. Nothing when the picture is empty.
pub fn bounds(image: &Image) -> Option<[usize; 4]> {
    let width = image.width as usize;
    let mut found: Option<[usize; 4]> = None;
    for (y, row) in image.rgba.chunks_exact((width * 4).max(1)).enumerate() {
        let is_there = |pixel: &[u8; 4]| pixel[3] > 2;
        let Some(first) = row.as_chunks::<4>().0.iter().position(is_there) else {
            continue;
        };
        let last = row.as_chunks::<4>().0.iter().rposition(is_there).unwrap_or(first) + 1;
        let [left, right, top, _] = found.unwrap_or([first, last, y, y]);
        found = Some([left.min(first), right.max(last), top, y + 1]);
    }
    found
}

/// A part of a picture: the columns from `left` to before `right`, the rows from `top` down.
pub fn cropped(image: &Image, left: usize, right: usize, top: usize) -> Image {
    let width = image.width as usize;
    let right = right.min(width);
    let left = left.min(right);
    let rows = image.rgba.chunks_exact((width * 4).max(1)).skip(top);
    let rgba: Vec<u8> = rows.flat_map(|row| &row[left * 4..right * 4]).copied().collect();
    Image {
        width: (right - left) as u32,
        height: image.height.saturating_sub(top as u32),
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Reading = Reading {
        white: [4.0; 3],
        black: [0.0; 3],
        gain: [1.0; 3],
    };

    fn to_half(value: f32) -> u16 {
        if value == 0.0 {
            return 0;
        }
        let bits = value.to_bits();
        let exponent = (bits >> 23 & 0xff) as i32 - 112;
        assert!((1..31).contains(&exponent), "{value}");
        (exponent as u16) << 10 | (bits >> 13 & 0x3ff) as u16
    }

    /// Both shots of pixels of a colour and an opacity.
    fn shots(pixels: &[([f32; 3], f32)]) -> (Vec<u8>, Vec<u8>) {
        let shot = |behind: f32| {
            let mixed = pixels.iter().flat_map(|(colour, opacity)| {
                let colour = colour.map(|channel| channel * opacity + behind * (1.0 - opacity));
                [colour[0], colour[1], colour[2], 0.0]
            });
            mixed.flat_map(|value| to_half(value).to_le_bytes()).collect()
        };
        (shot(4.0), shot(0.0))
    }

    fn cut(pixels: &[([f32; 3], f32)], width: usize, finer: usize) -> Image {
        let (white, black) = shots(pixels);
        let shot = |bytes| Shot { bytes, width };
        cut_out(shot(&white), shot(&black), finer, &PLAIN, |_| 0.0).expect("the sizes fit")
    }

    #[test]
    fn halves_are_read() {
        for value in [0.0, 1.0, 0.5, 0.333_251_95, 65_504.0, 6.103_515_6e-5] {
            assert_eq!(from_half(to_half(value)), value);
        }
        assert_eq!(from_half(0xbc00), -1.0);
        assert_eq!(from_half(1), 1.0 / 16_777_216.0);
        assert!(from_half(0x7e00).is_finite() && from_half(0x7c00).is_finite());
    }

    #[test]
    fn an_edge_keeps_the_colour_of_the_thing() {
        let red = [0.5, 0.0, 0.0];
        let image = cut(&[(red, 1.0), (red, 0.5), (red, 0.0)], 3, 1);
        assert_eq!(image.rgba[..4], [188, 0, 0, 255]);
        let half = &image.rgba[4..8];
        assert!(half[0].abs_diff(188) <= 1 && half[1] == 0 && half[2] == 0);
        assert!(half[3].abs_diff(128) <= 1, "{half:?}");
        assert_eq!(image.rgba[8..], [0; 4]);
    }

    #[test]
    fn finer_pixels_become_one() {
        let (there, nothing) = (([0.25; 3], 1.0), ([0.0; 3], 0.0));
        let image = cut(&[there, nothing, there, nothing], 2, 2);
        assert_eq!((image.width, image.height), (1, 1));
        assert_eq!(image.rgba, [137, 137, 137, 128]);
    }

    #[test]
    fn the_light_of_the_air_is_taken_away() {
        let (white, black) = shots(&[([0.5; 3], 1.0)]);
        let reading = Reading {
            white: [4.0; 3],
            black: [0.25; 3],
            gain: [2.0; 3],
        };
        let shot = |bytes| Shot { bytes, width: 1 };
        let image = cut_out(shot(&white), shot(&black), 1, &reading, |_| 0.0).expect("one pixel");
        assert_eq!(image.rgba, [encoded(0.5), encoded(0.5), encoded(0.5), 255]);
    }

    #[test]
    fn bright_things_stay_below_white_and_in_order() {
        let steps: Vec<f32> = (0..400).map(|step| shown(step as f32 / 100.0)).collect();
        assert!(steps.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(steps.iter().all(|value| *value <= 1.0));
        assert_eq!(shown(0.5), 0.5);
        assert!(shown(1.0) > 0.9);
    }

    #[test]
    fn only_the_dark_is_lifted() {
        assert_eq!(lifted([0.0; 3], 2.0), [0.0; 3]);
        let [red, green, _] = lifted([0.004, 0.002, 0.001], 2.0);
        assert!(red > 0.010 && (red / green - 2.0).abs() < 1e-4, "{red} {green}");
        assert!(lifted([0.8, 0.1, 0.1], 2.0)[0] < 0.88);
        assert_eq!(lifted([0.3; 3], 0.0), [0.3; 3]);
    }

    #[test]
    fn shots_which_do_not_fit_are_refused() {
        let shot = |bytes, width| Shot { bytes, width };
        assert!(cut_out(shot(&[0; 8], 1), shot(&[0; 16], 1), 1, &PLAIN, |_| 0.0).is_none());
        assert!(cut_out(shot(&[], 0), shot(&[], 0), 1, &PLAIN, |_| 0.0).is_none());
        assert!(cut_out(shot(&[0; 8], 1), shot(&[0; 8], 1), 4, &PLAIN, |_| 0.0).is_none());
    }

    #[test]
    fn a_picture_is_cut_to_what_is_seen() {
        let (there, nothing) = (([0.25; 3], 1.0), ([0.0; 3], 0.0));
        let image = cut(
            &[
                nothing, nothing, nothing, nothing, there, nothing, nothing, nothing, nothing,
            ],
            3,
            1,
        );
        assert_eq!(bounds(&image), Some([1, 2, 1, 2]));
        let part = cropped(&image, 1, 3, 1);
        assert_eq!((part.width, part.height), (2, 2));
        assert_eq!(part.rgba[..4], [137, 137, 137, 255]);
        assert!(part.rgba[4..].iter().all(|byte| *byte == 0));
        assert_eq!(bounds(&cut(&[nothing], 1, 1)), None);
    }
}
