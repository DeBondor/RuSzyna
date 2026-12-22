// SPDX-License-Identifier: MPL-2.0
use image::ImageEncoder;

use crate::error::Error;
use crate::mip::{linear_to_srgb, srgb_to_linear};

/// A plain picture: RGBA8 rows without gaps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Image {
    pub(crate) fn row_bytes(&self) -> usize {
        self.width as usize * 4
    }

    /// The same picture upside down.
    pub fn flipped(mut self) -> Self {
        let row = self.row_bytes();
        flip_rows(&mut self.rgba, row);
        self
    }

    /// The picture scaled down to fit a square of `max_side`, keeping its proportions; a smaller one is left as it is.
    ///
    /// Each texel is the mean of the area it covers, in linear light and weighted by alpha, so that thin lines stay
    /// visible and transparent texels don't bleed their colour.
    pub fn fitted(self, max_side: u32) -> Self {
        let max_side = max_side.max(1);
        let long = self.width.max(self.height);
        if long <= max_side || self.rgba.is_empty() {
            return self;
        }
        let scaled = |side: u32| {
            let side = (u64::from(side) * u64::from(max_side) + u64::from(long) / 2) / u64::from(long);
            (side as u32).max(1)
        };
        let (width, height) = (scaled(self.width), scaled(self.height));
        let columns = spans(self.width, width);
        let rows = spans(self.height, height);
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        let mut line = vec![[0f32; 4]; width as usize];
        for row in &rows {
            line.fill([0.0; 4]);
            for &(y, vertical) in row {
                let start = y * self.row_bytes();
                let source = &self.rgba[start..start + self.row_bytes()];
                for (sum, column) in line.iter_mut().zip(&columns) {
                    for &(x, horizontal) in column {
                        let texel = &source[x * 4..x * 4 + 4];
                        let weight = vertical * horizontal * f32::from(texel[3]);
                        sum[0] += weight * srgb_to_linear(texel[0]);
                        sum[1] += weight * srgb_to_linear(texel[1]);
                        sum[2] += weight * srgb_to_linear(texel[2]);
                        sum[3] += weight;
                    }
                }
            }
            for sum in &line {
                let colour = |value: f32| {
                    if sum[3] > 0.0 {
                        linear_to_srgb(value / sum[3])
                    } else {
                        0
                    }
                };
                rgba.extend([
                    colour(sum[0]),
                    colour(sum[1]),
                    colour(sum[2]),
                    (sum[3] + 0.5) as u8,
                ]);
            }
        }
        Self { width, height, rgba }
    }

    /// The picture as a png file.
    pub fn to_png(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(
                &self.rgba,
                self.width,
                self.height,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|source| Error::Coded {
                container: crate::Container::Png,
                source,
            })?;
        Ok(out)
    }
}

/// For each of `to` texels, the texels of `from` it covers, with weights which sum up to 1.
fn spans(from: u32, to: u32) -> Vec<Vec<(usize, f32)>> {
    let scale = f64::from(from) / f64::from(to);
    (0..to)
        .map(|index| {
            let start = f64::from(index) * scale;
            let end = (start + scale).min(f64::from(from));
            (start as u32..from)
                .take_while(|&source| f64::from(source) < end)
                .map(|source| {
                    let covered = (f64::from(source) + 1.0).min(end) - f64::from(source).max(start);
                    (source as usize, (covered / scale) as f32)
                })
                .collect()
        })
        .collect()
}

/// Puts the rows of `data`, `row` bytes each, in the reverse order.
pub(crate) fn flip_rows(data: &mut [u8], row: usize) {
    if row == 0 {
        return;
    }
    let rows = data.len() / row;
    let (top, bottom) = data[..rows * row].split_at_mut(rows / 2 * row);
    for (upper, lower) in top.chunks_exact_mut(row).zip(bottom.rchunks_exact_mut(row)) {
        upper.swap_with_slice(lower);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, texel: impl Fn(u32, u32) -> [u8; 4]) -> Image {
        let rgba = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| texel(x, y))
            .collect();
        Image { width, height, rgba }
    }

    #[test]
    fn flipping_reverses_rows_and_keeps_the_middle_one() {
        let flipped = image(2, 3, |x, y| [x as u8, y as u8, 0, 255]).flipped();
        assert_eq!(flipped, image(2, 3, |x, y| [x as u8, 2 - y as u8, 0, 255]));
    }

    #[test]
    fn fitting_keeps_proportions_and_flat_colour() {
        let small = image(300, 100, |_, _| [200, 17, 3, 255]).fitted(64);
        assert_eq!((small.width, small.height), (64, 21));
        assert!(
            small
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .all(|texel| *texel == [200, 17, 3, 255]),
            "{:?}",
            &small.rgba[..8]
        );
        let same = image(10, 5, |x, _| [x as u8; 4]);
        assert_eq!(same.clone().fitted(10), same);
        let thin = image(1000, 1, |_, _| [1, 2, 3, 255]).fitted(10);
        assert_eq!((thin.width, thin.height), (10, 1));
    }

    #[test]
    fn transparent_texels_do_not_colour_their_neighbours() {
        let small = image(
            2,
            2,
            |x, _| if x == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 0] },
        )
        .fitted(1);
        assert_eq!(small.rgba, [255, 0, 0, 128]);
    }

    #[test]
    fn png_comes_back_the_same() {
        let original = image(5, 3, |x, y| [x as u8 * 40, y as u8 * 70, 9, 255 - x as u8]);
        let png = original.to_png().unwrap();
        let read = image::load_from_memory(&png).unwrap().into_rgba8();
        assert_eq!(read.into_raw(), original.rgba);
    }
}
