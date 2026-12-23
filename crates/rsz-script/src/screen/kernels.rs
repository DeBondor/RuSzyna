// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreenkernels.cpp
//! What is done to the image of a screen after it is drawn: the glow of its diodes ([`rsz_pyhost::led`]) and a change of its size, to
//! the very pixels the Python screens get of Pillow.

use rsz_core::math::sin;
use serde::{Deserialize, Serialize};

use super::MAX_SIDE;

/// A step on the way from the image a script draws to the one which is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PostStep {
    /// Every pixel becomes a diode of 2 x 2 with a darker grid between them, in a black frame.
    Led {
        /// With the light of the diodes around it.
        bloom: bool,
    },
    /// Another size, by the filter of Lanczos.
    Resize {
        /// The new width.
        width: usize,
        /// The new height.
        height: usize,
    },
}

impl PostStep {
    /// The size an image has after the step.
    pub fn size_after(self, (width, height): (usize, usize)) -> (usize, usize) {
        match self {
            PostStep::Led { .. } => (
                width.saturating_mul(2).saturating_add(2),
                height.saturating_mul(2).saturating_add(2),
            ),
            PostStep::Resize { width, height } => (width, height),
        }
    }

    /// Does the step to pixels of 4 bytes, the top row first. Nothing when the sizes don't fit.
    pub fn apply(self, pixels: &[u8], width: usize, height: usize) -> Option<Vec<u8>> {
        match self {
            PostStep::Led { bloom } => rsz_pyhost::led::post(pixels, width, height, bloom),
            PostStep::Resize {
                width: new_width,
                height: new_height,
            } => resize(pixels, (width, height), (new_width, new_height)),
        }
    }
}

const PRECISION_BITS: u32 = 32 - 8 - 2;
const ROUNDING: i64 = 1 << (PRECISION_BITS - 1);

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let x = x * std::f64::consts::PI;
    sin(x) / x
}

fn lanczos(x: f64) -> f64 {
    if (-3.0..3.0).contains(&x) {
        sinc(x) * sinc(x / 3.0)
    } else {
        0.0
    }
}

/// The weights of one pass in whole numbers, as `Resample.c` of Pillow makes them: for each pixel of the result the first one
/// of the source and the weights from there on.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<i64>)> {
    let scale = from as f64 / to as f64;
    let filter_scale = scale.max(1.0);
    let support = 3.0 * filter_scale;
    (0..to)
        .map(|index| {
            let center = (index as f64 + 0.5) * scale;
            let step = 1.0 / filter_scale;
            // `as` cuts the fraction off as the cast of C does, and makes 0 of what is under it
            let first = (center - support + 0.5) as usize;
            let last = ((center + support + 0.5) as usize).min(from);
            let mut raw: Vec<f64> = (0..last.saturating_sub(first))
                .map(|x| lanczos(((x + first) as f64 - center + 0.5) * step))
                .collect();
            let total: f64 = raw.iter().fold(0.0, |sum, weight| sum + weight);
            if total != 0.0 {
                raw.iter_mut().for_each(|weight| *weight /= total);
            }
            let fixed = raw.iter().map(|weight| {
                let fixed = weight * f64::from(1_u32 << PRECISION_BITS);
                if *weight < 0.0 {
                    (fixed - 0.5) as i64
                } else {
                    (0.5 + fixed) as i64
                }
            });
            (first, fixed.collect())
        })
        .collect()
}

/// The pixels at `start`, `start + step` and so on, mixed by the weights.
fn mix(source: &[u8], start: usize, step: usize, weights: &[i64]) -> [u8; 3] {
    let mut sums = [ROUNDING; 3];
    for (index, weight) in weights.iter().enumerate() {
        let at = start + index * step;
        for (sum, byte) in sums.iter_mut().zip(&source[at..at + 3]) {
            *sum += i64::from(*byte) * weight;
        }
    }
    sums.map(|sum| (sum >> PRECISION_BITS).clamp(0, 255) as u8)
}

/// Pillow's `resize` with `LANCZOS`: first along the rows, then along the columns, each rounded to bytes.
fn resize(pixels: &[u8], from: (usize, usize), to: (usize, usize)) -> Option<Vec<u8>> {
    let sides = 1..=MAX_SIDE;
    let ((width, height), (new_width, new_height)) = (from, to);
    if ![width, height, new_width, new_height]
        .iter()
        .all(|side| sides.contains(side))
        || pixels.len() != width * height * 4
    {
        return None;
    }
    let mut between = vec![255; new_width * height * 4];
    let along_row = weights(width, new_width);
    for (source, target) in pixels
        .chunks_exact(width * 4)
        .zip(between.chunks_exact_mut(new_width * 4))
    {
        for (pixel, (first, weights)) in target.as_chunks_mut::<4>().0.iter_mut().zip(&along_row) {
            pixel[..3].copy_from_slice(&mix(source, first * 4, 4, weights));
        }
    }
    let mut result = vec![255; new_width * new_height * 4];
    let row = new_width * 4;
    for (target, (first, weights)) in result.chunks_exact_mut(row).zip(&weights(height, new_height)) {
        for (x, pixel) in target.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel[..3].copy_from_slice(&mix(&between, first * row + x * 4, row, weights));
        }
    }
    Some(result)
}
