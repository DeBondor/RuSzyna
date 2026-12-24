// SPDX-License-Identifier: MPL-2.0
//! Letters of the interface: Fira Sans (SIL Open Font License), drawn in the size they are shown in and kept in one picture.

use std::collections::HashMap;

use ab_glyph::{Font as _, FontRef, Glyph, GlyphId, PxScale, ScaleFont as _, point};
use rsz_core::glam::Vec2;

const REGULAR: &[u8] = include_bytes!("../../assets/fonts/FiraSans-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/fonts/FiraSans-Bold.ttf");
/// The licence of the font, for the credits.
pub const LICENCE: &str = include_str!("../../assets/fonts/FiraSans-LICENSE.txt");

/// The side of the picture with the letters, pixels.
pub const ATLAS: u32 = 2048;

/// How many places a letter of a size is drawn for between two pixels. A quarter of a pixel is seen between small letters, between
/// large ones it isn't, and they need much room.
fn parts(size: f32) -> f32 {
    match size {
        ..22.0 => 4.0,
        ..40.0 => 2.0,
        _ => 1.0,
    }
}

/// The weight of the letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Weight {
    /// For texts.
    #[default]
    Regular,
    /// For titles and what matters.
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    weight: Weight,
    glyph: GlyphId,
    /// The size in tenths of a pixel.
    size: u16,
    /// The part of a pixel it is moved by, in quarters.
    part: u8,
}

/// A letter in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    /// Its left top corner from where the pen is, pixels.
    pub offset: Vec2,
    /// Its size, pixels.
    pub size: Vec2,
    /// Its left top corner in the picture, pixels.
    pub at: Vec2,
}

/// The letters drawn so far, and the measures of all.
pub struct Fonts {
    faces: [Option<FontRef<'static>>; 2],
    known: HashMap<Key, Option<Drawn>>,
    /// How opaque each pixel of the picture is, the top row first.
    pub pixels: Vec<u8>,
    /// Changes whenever the picture does.
    pub version: u64,
    /// The rows of the picture which changed since [`Fonts::take_changed`].
    changed: Option<(u32, u32)>,
    pen: (u32, u32),
    row: u32,
    full: bool,
}

impl Default for Fonts {
    fn default() -> Self {
        let read = |bytes: &'static [u8]| FontRef::try_from_slice(bytes).ok();
        Self {
            faces: [read(REGULAR), read(BOLD)],
            known: HashMap::new(),
            pixels: vec![0; (ATLAS * ATLAS) as usize],
            version: 1,
            changed: Some((0, ATLAS)),
            pen: (1, 1),
            row: 0,
            full: false,
        }
    }
}

impl Fonts {
    fn face(&self, weight: Weight) -> Option<&FontRef<'static>> {
        self.faces[weight as usize].as_ref()
    }

    /// The letters of size `size` go on so far, pixels.
    pub fn width(&self, text: &str, size: f32, weight: Weight) -> f32 {
        self.walk(text, size, weight, |_, _| {})
    }

    /// Goes along a row of letters: `each` gets the place of the pen and the letter. Returns where the pen ends.
    fn walk(&self, text: &str, size: f32, weight: Weight, mut each: impl FnMut(f32, GlyphId)) -> f32 {
        let Some(face) = self.face(weight) else { return 0.0 };
        let scaled = face.as_scaled(PxScale::from(size));
        let (mut pen, mut last) = (0.0, None);
        for letter in text.chars().filter(|letter| !letter.is_control()) {
            let glyph = scaled.glyph_id(letter);
            if let Some(last) = last {
                pen += scaled.kern(last, glyph);
            }
            each(pen, glyph);
            pen += scaled.h_advance(glyph);
            last = Some(glyph);
        }
        pen
    }

    /// From the top of a row to the foot of its letters, pixels.
    pub fn ascent(&self, size: f32) -> f32 {
        self.face(Weight::Regular)
            .map_or(size * 0.8, |face| face.as_scaled(PxScale::from(size)).ascent())
    }

    /// From one row to the next, pixels.
    pub fn line(&self, size: f32) -> f32 {
        (size * 1.18).round()
    }

    /// Draws a row whose foot is at `at`: `each` gets every letter with its place.
    pub fn row(
        &mut self,
        at: Vec2,
        text: &str,
        size: f32,
        weight: Weight,
        mut each: impl FnMut(Vec2, Drawn),
    ) {
        let mut letters = Vec::with_capacity(text.len());
        self.walk(text, size, weight, |pen, glyph| letters.push((pen, glyph)));
        let foot = at.y.round();
        let parts = parts(size);
        for (pen, glyph) in letters {
            // to the nearest place, of which the last one is the next pixel
            let x = ((at.x + pen) * parts).round() / parts;
            let whole = x.floor();
            let part = ((x - whole) * 4.0) as u8;
            let key = Key {
                weight,
                glyph,
                size: (size * 10.0).round().clamp(0.0, 60_000.0) as u16,
                part,
            };
            if let Some(drawn) = self.drawn(key) {
                each(Vec2::new(whole, foot) + drawn.offset, drawn);
            }
        }
    }

    fn drawn(&mut self, key: Key) -> Option<Drawn> {
        if let Some(known) = self.known.get(&key) {
            return *known;
        }
        let made = self.draw(key);
        self.known.insert(key, made);
        made
    }

    fn draw(&mut self, key: Key) -> Option<Drawn> {
        let face = self.face(key.weight)?;
        let glyph = Glyph {
            id: key.glyph,
            scale: PxScale::from(f32::from(key.size) / 10.0),
            position: point(f32::from(key.part) / 4.0, 0.0),
        };
        let outline = face.outline_glyph(glyph)?;
        let bounds = outline.px_bounds();
        let (width, height) = (bounds.width().ceil() as u32, bounds.height().ceil() as u32);
        if width + 2 > ATLAS || height + 2 > ATLAS {
            return None;
        }
        if self.pen.0 + width + 1 > ATLAS {
            self.pen = (1, self.pen.1 + self.row + 1);
            self.row = 0;
        }
        if self.pen.1 + height + 1 > ATLAS {
            // begins anew with the next picture; this one goes without the letter
            self.full = true;
            return None;
        }
        let (left, top) = self.pen;
        outline.draw(|x, y, share| {
            let place = ((top + y) * ATLAS + left + x) as usize;
            if let Some(pixel) = self.pixels.get_mut(place).filter(|_| x < width && y < height) {
                *pixel = (share.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        self.pen.0 += width + 1;
        self.row = self.row.max(height);
        self.version += 1;
        self.change(top, top + height);
        Some(Drawn {
            offset: Vec2::new(bounds.min.x, bounds.min.y),
            size: Vec2::new(width as f32, height as f32),
            at: Vec2::new(left as f32, top as f32),
        })
    }

    /// To be called before each picture: a full picture of letters is begun anew.
    pub fn begin(&mut self) {
        if self.full {
            self.known.clear();
            self.pixels.fill(0);
            (self.pen, self.row, self.full) = ((1, 1), 0, false);
            self.version += 1;
            self.change(0, ATLAS);
        }
    }

    fn change(&mut self, from: u32, to: u32) {
        let (low, high) = self.changed.unwrap_or((from, to));
        self.changed = Some((low.min(from), high.max(to)));
    }

    /// The rows of the picture which changed since this was asked last, from the first one to the one after the last.
    pub fn take_changed(&mut self) -> Option<(u32, u32)> {
        self.changed.take()
    }

    /// Breaks a text into rows no wider than `width`. A word which is wider is broken within.
    pub fn wrap(&self, text: &str, size: f32, weight: Weight, width: f32) -> Vec<String> {
        let mut rows = Vec::new();
        for paragraph in text.lines() {
            let mut row = String::new();
            for word in paragraph.split_whitespace() {
                let longer = if row.is_empty() {
                    word.to_owned()
                } else {
                    format!("{row} {word}")
                };
                if self.width(&longer, size, weight) <= width {
                    row = longer;
                    continue;
                }
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                for letter in word.chars() {
                    row.push(letter);
                    if row.chars().count() > 1 && self.width(&row, size, weight) > width {
                        row.pop();
                        rows.push(std::mem::replace(&mut row, letter.to_string()));
                    }
                }
            }
            rows.push(row);
        }
        rows
    }

    /// The text cut to a width, with three dots where something is missing.
    pub fn fit(&self, text: &str, size: f32, weight: Weight, width: f32) -> String {
        if self.width(text, size, weight) <= width {
            return text.to_owned();
        }
        let mut letters: Vec<char> = text.chars().collect();
        while letters.pop().is_some() {
            let shorter: String = letters.iter().chain(&['…']).collect();
            if self.width(&shorter, size, weight) <= width {
                return shorter;
            }
        }
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn a_wrapped_text_loses_nothing(text in "[a-zżół ĄĆ.\n]{0,80}", width in -5.0f32..400.0) {
            let fonts = Fonts::default();
            let rows = fonts.wrap(&text, 16.0, Weight::Regular, width);
            let letters = |text: &str| text.chars().filter(|letter| !letter.is_whitespace()).collect::<String>();
            prop_assert_eq!(letters(&rows.concat()), letters(&text));
            for row in &rows {
                let fits = fonts.width(row, 16.0, Weight::Regular) <= width;
                prop_assert!(fits || row.chars().count() <= 1, "{row} is too wide");
            }
        }
    }

    #[test]
    fn the_font_has_the_letters_of_both_languages() {
        let fonts = Fonts::default();
        for weight in [Weight::Regular, Weight::Bold] {
            let face = fonts.face(weight).expect("the font is read");
            for letter in "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ°–—„”’…←→↑↓·×−½‰AZaz09%/:;+?".chars()
            {
                assert_ne!(face.glyph_id(letter).0, 0, "{letter} in {weight:?}");
            }
        }
    }

    #[test]
    fn rows_are_no_wider_than_asked() {
        let fonts = Fonts::default();
        let text = "Pociąg odjeżdża o 10:15 z toru pierwszego.\nNieprawdopodobniejszerozwlekłesłowo";
        let rows = fonts.wrap(text, 16.0, Weight::Regular, 120.0);
        assert!(rows.len() > 4);
        for row in &rows {
            assert!(fonts.width(row, 16.0, Weight::Regular) <= 120.0, "{row}");
        }
        let letters = |text: &str| text.chars().filter(|letter| !letter.is_whitespace()).count();
        assert_eq!(rows.iter().map(|row| letters(row)).sum::<usize>(), letters(text));
    }

    #[test]
    fn a_text_too_long_ends_with_dots() {
        let fonts = Fonts::default();
        let short = fonts.fit("Próbowice Towarowe", 16.0, Weight::Regular, 80.0);
        assert!(short.ends_with('…') && fonts.width(&short, 16.0, Weight::Regular) <= 80.0);
        assert_eq!(fonts.fit("Ab", 16.0, Weight::Regular, 80.0), "Ab");
    }

    #[test]
    fn letters_are_drawn_once_and_a_full_picture_begins_anew() {
        let mut fonts = Fonts::default();
        let count = |fonts: &mut Fonts| {
            let mut count = 0;
            fonts.row(Vec2::new(10.0, 20.0), "aaa b", 20.0, Weight::Regular, |_, _| {
                count += 1
            });
            count
        };
        assert_eq!(count(&mut fonts), 4);
        let version = fonts.version;
        assert_eq!(count(&mut fonts), 4);
        assert_eq!(fonts.version, version);
        for size in 20..400 {
            fonts.row(Vec2::ZERO, "ABCDEFGH", size as f32, Weight::Bold, |_, _| {});
        }
        assert!(fonts.full);
        fonts.begin();
        assert_eq!(count(&mut fonts), 4);
    }
}
