// SPDX-License-Identifier: MPL-2.0
//! Pictures made in memory, and their way into a `.png`.

use crate::font;
use crate::math::Dice;

/// Red, green, blue and how opaque.
pub type Rgba = [u8; 4];

/// A colour which hides what is behind it.
pub const fn solid([r, g, b]: [u8; 3]) -> Rgba {
    [r, g, b, 255]
}

/// Lighter for `by` above 0, darker below.
pub fn shade([r, g, b]: [u8; 3], by: f64) -> [u8; 3] {
    [r, g, b].map(|c| (f64::from(c) * (1.0 + by)).clamp(0.0, 255.0) as u8)
}

/// A picture. The first row is the upper one.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgba>,
}

impl Image {
    pub fn new(width: usize, height: usize, fill: Rgba) -> Self {
        Self {
            width,
            height,
            pixels: vec![fill; width * height],
        }
    }

    /// Sets a pixel. Outside of the picture nothing happens.
    pub fn set(&mut self, x: i64, y: i64, c: Rgba) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.pixels[y as usize * self.width + x as usize] = c;
        }
    }

    /// Sets a pixel, going around the edges, so that the picture can be repeated.
    pub fn set_around(&mut self, x: i64, y: i64, c: Rgba) {
        let (w, h) = (self.width as i64, self.height as i64);
        self.set(x.rem_euclid(w), y.rem_euclid(h), c);
    }

    pub fn get(&self, x: usize, y: usize) -> Rgba {
        self.pixels[y * self.width + x]
    }

    /// A filled rectangle: left, top, width, height.
    pub fn rect(&mut self, x: i64, y: i64, w: i64, h: i64, c: Rgba) {
        for j in y..y + h {
            for i in x..x + w {
                self.set(i, j, c);
            }
        }
    }

    /// The edge of a rectangle, `t` thick, inside of it.
    pub fn frame(&mut self, [x, y, w, h]: [i64; 4], t: i64, c: Rgba) {
        self.rect(x, y, w, t, c);
        self.rect(x, y + h - t, w, t, c);
        self.rect(x, y, t, h, c);
        self.rect(x + w - t, y, t, h, c);
    }

    pub fn disc(&mut self, cx: i64, cy: i64, r: i64, c: Rgba) {
        for y in -r..=r {
            for x in -r..=r {
                if x * x + y * y <= r * r {
                    self.set(cx + x, cy + y, c);
                }
            }
        }
    }

    /// Spots of a few shades of one colour, so that the file stays small. `share` of the pixels change, by up to `depth`.
    pub fn speckle(&mut self, dice: &mut Dice, share: f64, depth: f64) {
        for p in &mut self.pixels {
            if dice.unit() < share {
                // only two steps to each side: noise in every value would not compress
                let step = [-1.0, -0.5, 0.5, 1.0][dice.below(4)];
                let [r, g, b] = shade([p[0], p[1], p[2]], step * depth);
                *p = [r, g, b, p[3]];
            }
        }
    }

    /// A text with its upper left corner at `x`, `y`; a letter is 6 by 11 squares of `size` pixels with the space after it.
    pub fn text(&mut self, x: i64, y: i64, size: i64, text: &str, c: Rgba) {
        for (i, letter) in text.chars().enumerate() {
            for (row, bits) in font::glyph(letter).iter().enumerate() {
                for column in 0..5 {
                    if bits & (0b10000 >> column) != 0 {
                        let left = x + (i as i64 * 6 + column) * size;
                        self.rect(left, y + row as i64 * size, size, size, c);
                    }
                }
            }
        }
    }

    /// A text in the middle of a rectangle, as large as fits.
    pub fn text_in(&mut self, [x, y, w, h]: [i64; 4], text: &str, c: Rgba) {
        let letters = text.chars().count() as i64;
        if letters == 0 {
            return;
        }
        let size = (w / (letters * 6)).min(h / 11).max(1);
        let left = x + (w - (letters * 6 - 1) * size) / 2;
        self.text(left, y + (h - 11 * size) / 2, size, text, c);
    }

    /// The bytes of a `.png`, without the alpha channel when nothing is transparent.
    pub fn png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let clear = self.pixels.iter().any(|p| p[3] != 255);
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        encoder.set_color(if clear {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder.write_header()?;
        let data: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|p| p[..if clear { 4 } else { 3 }].iter().copied())
            .collect();
        writer.write_image_data(&data)?;
        writer.finish()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_drawn_where_it_should() {
        let white = solid([255; 3]);
        let mut i = Image::new(64, 16, solid([0; 3]));
        i.text(1, 1, 1, "I", white);
        // the stem of the I, under the two rows for accents
        assert_eq!(i.get(3, 6), white);
        assert_eq!(i.get(1, 6), solid([0; 3]));
        let mut wide = Image::new(10, 10, solid([0; 3]));
        wide.text_in([0, 0, 10, 10], "MUCH TOO LONG", white);
    }

    #[test]
    fn a_png_reads_back() {
        let mut i = Image::new(8, 4, [10, 20, 30, 255]);
        i.disc(2, 2, 1, [200, 0, 0, 128]);
        let bytes = i.png().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut data).unwrap();
        let flat: Vec<u8> = i.pixels.iter().flatten().copied().collect();
        assert_eq!(data, flat);
    }
}
