// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/scriptscreendrawing.cpp
//! What the Lua screens draw with: fonts and sprites in the format of the LED screens in Python (`scripts/led_util.py`: a
//! `.png` with the glyphs side by side and a `.txt` with their widths), and images to draw them on.

use std::collections::HashMap;

use super::MAX_SIDE;

/// Red, green and blue.
pub type Rgb = [u8; 3];

/// The most glyphs of a font.
const MAX_GLYPHS: usize = 4096;
/// The most columns of all glyphs side by side.
const MAX_COLUMNS: usize = 2 * MAX_SIDE;

/// The code points of a text in UTF-8; a byte which doesn't begin a valid sequence stands for itself.
pub fn code_points(text: &[u8]) -> Vec<char> {
    let mut result = Vec::with_capacity(text.len());
    for chunk in text.utf8_chunks() {
        result.extend(chunk.valid().chars());
        result.extend(chunk.invalid().iter().copied().map(char::from));
    }
    result
}

/// A character or a sprite: the pixels of it which are lit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glyph {
    width: usize,
    height: usize,
    /// Column by column.
    lit: Vec<bool>,
}

impl Glyph {
    /// Columns.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Rows.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Whether the pixel is lit; none outside of the glyph is.
    pub fn is_lit(&self, x: usize, y: usize) -> bool {
        y < self.height && self.lit.get(x * self.height + y).copied().unwrap_or(false)
    }

    /// Columns of an image with 4 bytes a pixel, from `first` on. Those past its edge are dark. A pixel is lit unless it is
    /// opaque white.
    fn cut(pixels: &[u8], width: usize, height: usize, first: usize, count: usize) -> Self {
        let mut lit = vec![false; count * height];
        for (column, x) in (first..width.min(first + count)).enumerate() {
            for y in 0..height {
                let at = (y * width + x) * 4;
                lit[column * height + y] = pixels.get(at..at + 4) != Some(&[255; 4]);
            }
        }
        Self {
            width: count,
            height,
            lit,
        }
    }
}

/// A font of glyphs made of pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    height: usize,
    glyphs: HashMap<char, Glyph>,
    /// The first one of the font, for the characters it lacks.
    fallback: Glyph,
}

fn fits(pixels: &[u8], width: usize, height: usize) -> bool {
    let sides = 1..=MAX_SIDE;
    sides.contains(&width) && sides.contains(&height) && pixels.len() >= width * height * 4
}

/// The whole image as one glyph, as `led_util.load_spr` reads it. Nothing when the sizes don't fit.
pub fn sprite(pixels: &[u8], width: usize, height: usize) -> Option<Glyph> {
    fits(pixels, width, height).then(|| Glyph::cut(pixels, width, height, 0, width))
}

impl Font {
    /// A font as `led_util.load_font` reads it: the image has the glyphs side by side, a column apart; the description has a
    /// line of comment, then a line for each glyph: the character and its width. Nothing for one without glyphs or beyond the
    /// limits; a glyph wider than an image can be is left out.
    pub fn parse(pixels: &[u8], width: usize, height: usize, description: &[u8]) -> Option<Self> {
        if !fits(pixels, width, height) {
            return None;
        }
        let mut font = Self {
            height,
            glyphs: HashMap::new(),
            fallback: Glyph::default(),
        };
        let mut x = 0;
        let mut count = 0;
        for line in description.split(|byte| *byte == b'\n').skip(1) {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let Some(&character) = code_points(line).first() else {
                continue;
            };
            // a byte which begins no character is one by itself
            let length = match std::str::from_utf8(line.get(..character.len_utf8()).unwrap_or_default()) {
                Ok(text) if text.starts_with(character) => character.len_utf8(),
                _ => 1,
            };
            let Some(glyph_width) = leading_number(&line[length..]).filter(|width| *width <= MAX_SIDE) else {
                continue;
            };
            count += 1;
            if count > MAX_GLYPHS || x + glyph_width > MAX_COLUMNS {
                return None;
            }
            let glyph = Glyph::cut(pixels, width, height, x, glyph_width);
            if font.glyphs.is_empty() {
                font.fallback = glyph.clone();
            }
            font.glyphs.insert(character, glyph);
            x += glyph_width + 1;
        }
        (!font.glyphs.is_empty()).then_some(font)
    }

    /// Rows.
    pub fn height(&self) -> usize {
        self.height
    }

    /// The glyph of a character. One the font lacks gets the first glyph of the font (`led_util` draws one by chance; here every
    /// picture is the same).
    pub fn glyph(&self, character: char) -> &Glyph {
        self.glyphs.get(&character).unwrap_or(&self.fallback)
    }

    /// How wide a text is, with so many columns after every character.
    pub fn text_width(&self, text: &[u8], spacing: i32) -> i64 {
        let widths = code_points(text)
            .into_iter()
            .map(|character| self.glyph(character).width() as i64);
        widths.map(|width| width + i64::from(spacing)).sum()
    }
}

/// The number a line begins with after its spaces, as `from_chars` reads it.
fn leading_number(text: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(text).ok().or_else(|| {
        let end = text.iter().position(|byte| !byte.is_ascii())?;
        std::str::from_utf8(&text[..end]).ok()
    })?;
    let text = text.trim_start_matches([' ', '\t']);
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    text[..end].parse().ok()
}

/// An image to draw on: opaque, the top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canvas {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Canvas {
    /// An image of one colour. The sides are at most [`MAX_SIDE`]; more is cut.
    pub fn new(width: usize, height: usize, color: Rgb) -> Self {
        let (width, height) = (width.min(MAX_SIDE), height.min(MAX_SIDE));
        let [red, green, blue] = color;
        Self {
            width,
            height,
            pixels: [red, green, blue, 255].repeat(width * height),
        }
    }

    /// An image of pixels with 4 bytes each, of which there have to be enough.
    pub fn of_pixels(width: usize, height: usize, pixels: Vec<u8>) -> Option<Self> {
        (width <= MAX_SIDE && height <= MAX_SIDE && pixels.len() == width * height * 4).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    /// Columns.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Rows.
    pub fn height(&self) -> usize {
        self.height
    }

    /// 4 bytes for each pixel: red, green, blue, and 255.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The same, without the image.
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    fn place(&self, x: i64, y: i64) -> Option<usize> {
        let x = usize::try_from(x).ok().filter(|x| *x < self.width)?;
        let y = usize::try_from(y).ok().filter(|y| *y < self.height)?;
        Some((y * self.width + x) * 4)
    }

    /// Fills the image.
    pub fn fill(&mut self, color: Rgb) {
        for pixel in self.pixels.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(&color);
        }
    }

    /// A pixel; nothing happens outside of the image.
    pub fn set(&mut self, x: i64, y: i64, color: Rgb) {
        if let Some(at) = self.place(x, y) {
            self.pixels[at..at + 3].copy_from_slice(&color);
        }
    }

    /// The colour of a pixel, black outside of the image.
    pub fn get(&self, x: i64, y: i64) -> Rgb {
        self.place(x, y).map_or([0; 3], |at| {
            [self.pixels[at], self.pixels[at + 1], self.pixels[at + 2]]
        })
    }

    /// The part of a stretch which is inside of `limit`.
    fn inside(start: i64, length: i64, limit: usize) -> std::ops::Range<usize> {
        let limit = limit as i64;
        let from = start.clamp(0, limit);
        let to = start.saturating_add(length).clamp(from, limit);
        from as usize..to as usize
    }

    /// A rectangle.
    pub fn fill_rect(&mut self, x: i64, y: i64, width: i64, height: i64, color: Rgb) {
        let columns = Self::inside(x, width, self.width);
        for row in Self::inside(y, height, self.height) {
            let start = row * self.width;
            let line = &mut self.pixels[(start + columns.start) * 4..(start + columns.end) * 4];
            for pixel in line.as_chunks_mut::<4>().0 {
                pixel[..3].copy_from_slice(&color);
            }
        }
    }

    /// The lit pixels of a glyph, its top left corner at the point.
    pub fn draw_glyph(&mut self, glyph: &Glyph, x: i64, y: i64, color: Rgb) {
        for column in 0..glyph.width() {
            for row in 0..glyph.height() {
                if glyph.is_lit(column, row) {
                    self.set(
                        x.saturating_add(column as i64),
                        y.saturating_add(row as i64),
                        color,
                    );
                }
            }
        }
    }

    /// A text from `x` to the right, with so many columns between the characters. Gives the `x` after it.
    pub fn draw_text(&mut self, font: &Font, x: i64, y: i64, text: &[u8], color: Rgb, spacing: i32) -> i64 {
        let mut x = x;
        for character in code_points(text) {
            let glyph = font.glyph(character);
            self.draw_glyph(glyph, x, y, color);
            x = x.saturating_add(glyph.width() as i64 + i64::from(spacing));
        }
        x
    }

    /// Another image, its top left corner at the point.
    pub fn draw_image(&mut self, image: &Canvas, x: i64, y: i64) {
        let columns = Self::inside(x, image.width as i64, self.width);
        if columns.is_empty() {
            return;
        }
        let from = (columns.start as i64 - x) as usize;
        for row in Self::inside(y, image.height as i64, self.height) {
            let source = ((row as i64 - y) as usize * image.width + from) * 4;
            let target = (row * self.width + columns.start) * 4;
            let bytes = columns.len() * 4;
            self.pixels[target..target + bytes].copy_from_slice(&image.pixels[source..source + bytes]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White, with black pixels at the points.
    fn image(width: usize, height: usize, points: &[(usize, usize)]) -> Vec<u8> {
        let mut pixels = vec![255; width * height * 4];
        for (x, y) in points {
            let at = (y * width + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
        pixels
    }

    #[test]
    fn a_text_is_taken_apart_and_a_stray_byte_stands_for_itself() {
        let points = |text: &[u8]| code_points(text).into_iter().collect::<String>();
        assert_eq!(points(b"ab"), "ab");
        assert_eq!(points("Łóż".as_bytes()), "Łóż");
        assert_eq!(points(b"a\xb3z"), "a³z");
        assert_eq!(points(b"\xe2\x82"), "â\u{82}");
    }

    #[test]
    fn a_font_has_its_glyphs_a_column_apart() {
        let pixels = image(6, 2, &[(0, 0), (1, 1), (3, 0), (3, 1)]);
        let font = Font::parse(&pixels, 6, 2, "// comment\r\na2\r\nŁ1\r\n 1\r\n".as_bytes()).unwrap();
        assert_eq!(font.height(), 2);
        let a = font.glyph('a');
        assert_eq!(a.width(), 2);
        assert!(a.is_lit(0, 0) && !a.is_lit(0, 1) && a.is_lit(1, 1) && !a.is_lit(2, 0) && !a.is_lit(0, 2));
        let l = font.glyph('Ł');
        assert!(l.width() == 1 && l.is_lit(0, 0) && l.is_lit(0, 1));
        assert!(font.glyph(' ').width() == 1 && !font.glyph(' ').is_lit(0, 0));
        // one it lacks: its first
        assert_eq!(font.glyph('q').width(), 2);
        assert_eq!(font.text_width("aŁ".as_bytes(), 1), 5);
        assert_eq!(font.text_width(b"", 1), 0);
    }

    #[test]
    fn a_pixel_is_lit_unless_it_is_opaque_white() {
        let mut pixels = image(3, 1, &[(0, 0)]);
        pixels[7] = 0;
        let sprite = sprite(&pixels, 3, 1).unwrap();
        assert!(sprite.is_lit(0, 0) && sprite.is_lit(1, 0) && !sprite.is_lit(2, 0));
        assert!(super::sprite(&pixels, 3, 2).is_none());
    }

    #[test]
    fn fonts_which_make_no_sense() {
        let pixels = image(2, 1, &[]);
        let font = |description: &str| Font::parse(&pixels, 2, 1, description.as_bytes());
        assert!(font("// only a comment\n").is_none());
        assert!(font("").is_none());
        // past the edge of the image it is dark
        let wide = font("//\nw5\n").unwrap();
        assert!(wide.glyph('w').width() == 5 && !wide.glyph('w').is_lit(4, 0));
        // wider than any image: left out
        let some = font("//\nw5000\nv1\nx2147483647\n").unwrap();
        assert_eq!(
            ['w', 'x', 'v'].map(|character| some.glyph(character).width()),
            [1; 3]
        );
        assert_eq!(font("//\nw4096\n").unwrap().glyph('w').width(), 4096);
        let many = (0x100..0x100 + 5000)
            .filter_map(char::from_u32)
            .map(|c| format!("{c}0\n"));
        assert!(font(&format!("//\n{}", many.collect::<String>())).is_none());
        assert!(font("//\na4000\nb4000\nc4000\n").is_none());
        assert!(Font::parse(&vec![255; 5000 * 4], 1, 5000, b"//\na1\n").is_none());
        assert!(Font::parse(&pixels, 3, 1, b"//\na1\n").is_none());
        // the width has spaces around it, and letters after it don't matter
        assert_eq!(font("//\na 2 \n").unwrap().glyph('a').width(), 2);
        assert!(font("//\na\nb-1\ncx\n").is_none());
    }

    #[test]
    fn a_text_is_drawn_to_the_right_and_cut_at_the_edge() {
        let pixels = image(4, 1, &[(0, 0), (1, 0), (3, 0)]);
        let font = Font::parse(&pixels, 4, 1, b"//\na2\nb1\n").unwrap();
        let mut board = Canvas::new(8, 1, [0; 3]);
        assert_eq!(board.draw_text(&font, 1, 0, b"ab", [9, 8, 7], 1), 6);
        let row: Vec<u8> = (0..6).map(|x| board.get(x, 0)[0]).collect();
        assert_eq!(row, [0, 9, 9, 0, 9, 0]);
        let mut narrow = Canvas::new(2, 1, [0; 3]);
        narrow.draw_text(&font, -1, 0, b"ab", [1; 3], 1);
        assert_eq!(narrow.get(0, 0), [1; 3]);
        narrow.draw_text(&font, i64::MAX, i64::MIN, b"ab", [2; 3], i32::MAX);
        assert_eq!(narrow.get(1, 0), [0; 3]);
    }

    #[test]
    fn rectangles_and_images_are_cut_at_the_edge() {
        let mut board = Canvas::new(3, 2, [0; 3]);
        board.fill_rect(-5, 1, 100, 100, [1, 2, 3]);
        assert_eq!((board.get(0, 0), board.get(0, 1)), ([0; 3], [1, 2, 3]));
        assert_eq!((board.get(2, 1), board.get(5, 5)), ([1, 2, 3], [0; 3]));
        board.draw_image(&Canvas::new(2, 2, [7; 3]), 2, -1);
        assert_eq!(
            (board.get(2, 0), board.get(1, 0), board.get(2, 1)),
            ([7; 3], [0; 3], [1, 2, 3])
        );
        board.draw_image(&Canvas::new(2, 2, [8; 3]), -1, 1);
        assert_eq!((board.get(0, 1), board.get(1, 1)), ([8; 3], [1, 2, 3]));
        for far in [i64::MIN, i64::MAX] {
            board.draw_image(&Canvas::new(2, 2, [9; 3]), far, far);
            board.fill_rect(far, 0, i64::MAX, 1, [9; 3]);
        }
        assert_eq!(board.pixels()[3], 255);
        assert_eq!(Canvas::of_pixels(1, 1, vec![0; 3]), None);
    }
}
