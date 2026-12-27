// SPDX-License-Identifier: MPL-2.0
//! Letters of the interface: Instrument Sans (SIL Open Font License), the letters of the launcher, drawn in the size they are shown in
//! and kept in one picture. What it lacks, Cyrillic and Greek letters and a few signs, is taken from Sofia Sans.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use ab_glyph::{Font as _, FontRef, Glyph, GlyphId, PxScale, ScaleFont as _, point};
use rsz_core::glam::Vec2;
use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
use ttf_parser::gsub::{SingleSubstitution, SubstitutionSubtable};
use ttf_parser::opentype_layout::LayoutTable;

/// The files. The last one is only for letters which the others lack.
const FILES: [&[u8]; 5] = [
    include_bytes!("../../assets/fonts/InstrumentSans-Regular.ttf"),
    include_bytes!("../../assets/fonts/InstrumentSans-Medium.ttf"),
    include_bytes!("../../assets/fonts/InstrumentSans-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/InstrumentSansDisplay-Bold.ttf"),
    include_bytes!("../../assets/fonts/SofiaSans-Medium.ttf"),
];
/// Where the letters are which the others lack.
const SPARE: usize = FILES.len() - 1;
/// The licences of the fonts, for the credits.
pub const LICENCES: [&str; 2] = [
    include_str!("../../assets/fonts/InstrumentSans-LICENSE.txt"),
    include_str!("../../assets/fonts/SofiaSans-LICENSE.txt"),
];

/// The letters which stand beside each other often enough that the font has a distance of its own for them.
const PAIRED: &str =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzĄĆĘŁŃÓŚŹŻąćęłńóśźż0123456789.,:;-–—/()„”’\" ";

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

/// The weights of the letters. `docs/DESIGN.md` says what each is for, [`Role`](crate::ui::Role) puts them with their
/// sizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Face {
    /// Text to read.
    #[default]
    Sans,
    /// Words on controls, and small ones.
    Medium,
    /// The chosen one among its like.
    Strong,
    /// Numbers, times and stations in tables.
    Data,
    /// The number of a row which matters.
    DataStrong,
    /// Names of duties and places, and the speed.
    Display,
}

impl Face {
    /// The number of its file.
    fn file(self) -> usize {
        match self {
            Self::Sans => 0,
            Self::Medium | Self::Data => 1,
            Self::Strong | Self::DataStrong => 2,
            Self::Display => 3,
        }
    }

    /// Whether figures stand below each other. In words they stand as letters do.
    fn has_even_figures(self) -> bool {
        matches!(self, Self::Data | Self::DataStrong | Self::Display)
    }
}

/// What of a font doesn't change with the size.
struct Measures {
    /// The font itself.
    face: FontRef<'static>,
    /// From the top of a row to its foot in a size of 1, and how much higher than that size the whole row is.
    ascent: f32,
    height: f32,
    /// How much nearer a letter stands to the one before it, in a size of 1.
    pairs: HashMap<(u16, u16), f32>,
    /// The figures 0 to 9 which are all as wide.
    figures: [Option<u16>; 10],
}

/// They are read once and never change.
static MEASURES: LazyLock<[Option<Measures>; FILES.len()]> = LazyLock::new(|| FILES.map(Measures::read));

/// The numbers of the lookups of a feature.
fn lookups(table: &LayoutTable<'_>, tag: &[u8; 4]) -> Vec<u16> {
    let wanted = table
        .features
        .into_iter()
        .filter(|own| own.tag.to_bytes() == *tag);
    let mut all: Vec<u16> = wanted.flat_map(|own| own.lookup_indices).collect();
    all.sort_unstable();
    all.dedup();
    all
}

impl Measures {
    fn read(bytes: &'static [u8]) -> Option<Self> {
        let face = FontRef::try_from_slice(bytes).ok()?;
        let tables = ttf_parser::Face::parse(bytes, 0).ok()?;
        let unit = f32::from(tables.units_per_em());
        let even = |figure: u8| {
            let own = tables.glyph_index(char::from(b'0' + figure))?;
            let table = tables.tables().gsub?;
            lookups(&table, b"tnum").into_iter().find_map(|number| {
                let lookup = table.lookups.get(number)?;
                let mut parts = lookup.subtables.into_iter::<SubstitutionSubtable<'_>>();
                parts.find_map(|part| match part {
                    SubstitutionSubtable::Single(SingleSubstitution::Format1 { coverage, delta }) => {
                        coverage.get(own)?;
                        Some(own.0.wrapping_add_signed(delta))
                    }
                    SubstitutionSubtable::Single(SingleSubstitution::Format2 {
                        coverage,
                        substitutes,
                    }) => Some(substitutes.get(coverage.get(own)?)?.0),
                    _ => None,
                })
            })
        };
        Some(Self {
            face,
            ascent: f32::from(tables.ascender()) / unit,
            height: f32::from(tables.ascender() - tables.descender()) / unit,
            pairs: pairs(&tables, unit),
            figures: std::array::from_fn(|figure| even(figure as u8)),
        })
    }
}

/// How the distances of letters differ which stand beside each other, for those the interface is written with.
fn pairs(face: &ttf_parser::Face<'_>, unit: f32) -> HashMap<(u16, u16), f32> {
    let mut found = HashMap::new();
    let Some(table) = face.tables().gpos else {
        return found;
    };
    let letters: Vec<_> = PAIRED
        .chars()
        .filter_map(|letter| face.glyph_index(letter))
        .collect();
    for number in lookups(&table, b"kern") {
        let Some(lookup) = table.lookups.get(number) else {
            continue;
        };
        for part in lookup.subtables.into_iter::<PositioningSubtable<'_>>() {
            let PositioningSubtable::Pair(part) = part else {
                continue;
            };
            for first in &letters {
                let Some(place) = part.coverage().get(*first) else {
                    continue;
                };
                for second in &letters {
                    let value = match &part {
                        PairAdjustment::Format1 { sets, .. } => sets
                            .get(place)
                            .and_then(|set| set.get(*second))
                            .map(|both| both.0),
                        PairAdjustment::Format2 { classes, matrix, .. } => matrix
                            .get((classes.0.get(*first), classes.1.get(*second)))
                            .map(|both| both.0),
                    };
                    // the first table which knows the pair has the word
                    if let Some(value) = value {
                        found
                            .entry((first.0, second.0))
                            .or_insert(f32::from(value.x_advance) / unit);
                    }
                }
            }
        }
    }
    found.retain(|_, value| *value != 0.0);
    found
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    /// The number of the file.
    file: usize,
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
        Self {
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

/// The capitals are so high in a size of 1.
pub const CAPITALS: f32 = 0.72;

impl Fonts {
    fn measures(file: usize) -> Option<&'static Measures> {
        MEASURES.get(file)?.as_ref()
    }

    /// The letters of size `size` go on so far, pixels.
    pub fn width(&self, text: &str, size: f32, face: Face) -> f32 {
        Self::walk(text, size, face, |_, _, _| {})
    }

    /// Goes along a row of letters: `each` gets the place of the pen, the number of the file and the letter in it. Returns where the
    /// pen ends.
    fn walk(text: &str, size: f32, face: Face, mut each: impl FnMut(f32, usize, GlyphId)) -> f32 {
        let own = face.file();
        let Some(measures) = Self::measures(own) else {
            return 0.0;
        };
        let scale = |measures: &Measures| PxScale::from(size * measures.height);
        let scaled = measures.face.as_scaled(scale(measures));
        let (mut pen, mut last) = (0.0, None);
        for letter in text.chars().filter(|letter| !letter.is_control()) {
            let figure = letter.to_digit(10).filter(|_| face.has_even_figures());
            let even = figure.and_then(|figure| measures.figures[figure as usize]);
            let glyph = even.map_or_else(|| scaled.glyph_id(letter), GlyphId);
            if glyph.0 == 0
                && let Some(spare) = Self::measures(SPARE)
                && let other = spare.face.glyph_id(letter)
                && other.0 != 0
            {
                each(pen, SPARE, other);
                pen += spare.face.as_scaled(scale(spare)).h_advance(other);
                last = None;
                continue;
            }
            if let Some(last) = last {
                pen += measures
                    .pairs
                    .get(&(last, glyph.0))
                    .map_or(0.0, |nearer| nearer * size);
            }
            each(pen, own, glyph);
            pen += scaled.h_advance(glyph);
            last = Some(glyph.0);
        }
        pen
    }

    /// From the top of a row to the foot of its letters, pixels.
    pub fn ascent(&self, size: f32) -> f32 {
        Self::measures(Face::Sans.file()).map_or(size * 0.9, |measures| measures.ascent * size)
    }

    /// From one row to the next, pixels.
    pub fn line(&self, size: f32) -> f32 {
        // the rows of a text to read are 22 for letters of 15
        (size * 1.45).round()
    }

    /// Draws a row whose foot is at `at`: `each` gets every letter with its place.
    pub fn row(&mut self, at: Vec2, text: &str, size: f32, face: Face, mut each: impl FnMut(Vec2, Drawn)) {
        let mut letters = Vec::with_capacity(text.len());
        Self::walk(text, size, face, |pen, file, glyph| {
            letters.push((pen, file, glyph));
        });
        let foot = at.y.round();
        let parts = parts(size);
        for (pen, file, glyph) in letters {
            // to the nearest place, of which the last one is the next pixel
            let x = ((at.x + pen) * parts).round() / parts;
            let whole = x.floor();
            let part = ((x - whole) * 4.0) as u8;
            let key = Key {
                file,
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
        let measures = Self::measures(key.file)?;
        let glyph = Glyph {
            id: key.glyph,
            scale: PxScale::from(f32::from(key.size) / 10.0 * measures.height),
            position: point(f32::from(key.part) / 4.0, 0.0),
        };
        let outline = measures.face.outline_glyph(glyph)?;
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
    pub fn wrap(&self, text: &str, size: f32, face: Face, width: f32) -> Vec<String> {
        let mut rows = Vec::new();
        for paragraph in text.lines() {
            let mut row = String::new();
            for word in held_together(paragraph) {
                let word = word.as_ref();
                let longer = if row.is_empty() {
                    word.to_owned()
                } else {
                    format!("{row} {word}")
                };
                if self.width(&longer, size, face) <= width {
                    row = longer;
                    continue;
                }
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
                for letter in word.chars() {
                    row.push(letter);
                    if row.chars().count() > 1 && self.width(&row, size, face) > width {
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
    pub fn fit(&self, text: &str, size: f32, face: Face, width: f32) -> String {
        if self.width(text, size, face) <= width {
            return text.to_owned();
        }
        let mut letters: Vec<char> = text.chars().collect();
        while letters.pop().is_some() {
            let shorter: String = letters.iter().chain(&['…']).collect();
            if self.width(&shorter, size, face) <= width {
                return shorter;
            }
        }
        String::new()
    }
}

/// The words of a paragraph, with those in one which don't go to different rows: a number with the sign after it, and in Polish a word of
/// one letter with the next.
fn held_together(paragraph: &str) -> Vec<Cow<'_, str>> {
    let is_lone = |word: &str| {
        matches!(
            word,
            "i" | "w" | "z" | "o" | "a" | "u" | "I" | "W" | "Z" | "O" | "A" | "U"
        )
    };
    let mut all: Vec<Cow<'_, str>> = Vec::new();
    let mut waits = false;
    for word in paragraph.split_whitespace() {
        let joins = waits || matches!(word, "%" | "–" | "·");
        match all.last_mut() {
            Some(last) if joins => {
                let last = last.to_mut();
                last.push(' ');
                last.push_str(word);
            }
            _ => all.push(Cow::Borrowed(word)),
        }
        waits = is_lone(word);
    }
    all
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const ALL: [Face; 6] = [
        Face::Sans,
        Face::Medium,
        Face::Strong,
        Face::Data,
        Face::DataStrong,
        Face::Display,
    ];

    #[test]
    fn figures_stand_below_each_other() {
        let fonts = Fonts::default();
        for face in ALL.into_iter().filter(|face| face.has_even_figures()) {
            let width = |text: &str| fonts.width(text, 100.0, face);
            for text in ["1111", "0123", "4567", "8989", "7171"] {
                assert!((width(text) - width("0000")).abs() < 0.1, "{text} in {face:?}");
            }
        }
        let text = |text: &str| fonts.width(text, 100.0, Face::Sans);
        assert!(text("1111") < text("0000"), "in a text they stand as letters do");
    }

    #[test]
    fn letters_which_lean_on_each_other_stand_nearer() {
        let fonts = Fonts::default();
        for face in ALL {
            let width = |text: &str| fonts.width(text, 100.0, face);
            assert!(width("AV") < width("A") + width("V") - 0.5, "{face:?}");
            assert!((width("HH") - 2.0 * width("H")).abs() < 0.5, "{face:?}");
        }
    }

    #[test]
    fn the_size_is_that_of_the_design() {
        // as in the launcher: 15 pixels are the square the letters are drawn in, and a figure of a table is 0.6 of it
        let fonts = Fonts::default();
        assert!((fonts.width("0", 100.0, Face::Data) - 60.0).abs() < 0.2);
        assert!((fonts.width("0", 100.0, Face::Display) - 55.5).abs() < 0.2);
        let mut highest = 0.0_f32;
        let mut own = Fonts::default();
        own.row(Vec2::ZERO, "H", 100.0, Face::Display, |_, letter| {
            highest = highest.max(-letter.offset.y);
        });
        assert!((highest - 100.0 * CAPITALS).abs() < 1.5, "{highest}");
    }

    proptest! {
        #[test]
        fn a_wrapped_text_loses_nothing(text in "[a-zżół ĄĆ.\n]{0,80}", width in -5.0f32..400.0) {
            let fonts = Fonts::default();
            let rows = fonts.wrap(&text, 16.0, Face::Sans, width);
            let letters = |text: &str| text.chars().filter(|letter| !letter.is_whitespace()).collect::<String>();
            prop_assert_eq!(letters(&rows.concat()), letters(&text));
            for row in &rows {
                let fits = fonts.width(row, 16.0, Face::Sans) <= width;
                prop_assert!(fits || row.chars().count() <= 1, "{row} is too wide");
            }
        }
    }

    #[test]
    fn the_font_has_the_letters_of_both_languages() {
        for face in ALL {
            for letter in "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ°–—„”’…←→↑↓·×−‰AZaz09%/:;+?".chars()
            {
                let mut from = None;
                Fonts::walk(&letter.to_string(), 20.0, face, |_, file, glyph| {
                    from = Some((file, glyph.0))
                });
                let (file, glyph) = from.expect("it is drawn");
                assert!(file == face.file() && glyph != 0, "{letter} in {face:?}");
            }
        }
    }

    #[test]
    fn a_letter_the_font_lacks_comes_from_the_other_one() {
        let mut fonts = Fonts::default();
        for letter in "ДЩλΩµ½≤".chars() {
            let mut from = None;
            Fonts::walk(&letter.to_string(), 20.0, Face::Strong, |_, file, glyph| {
                from = Some((file, glyph.0))
            });
            assert!(
                matches!(from, Some((SPARE, glyph)) if glyph != 0),
                "{letter} {from:?}"
            );
        }
        let mut seen = 0;
        fonts.row(Vec2::ZERO, "Щека A", 20.0, Face::Strong, |_, _| seen += 1);
        assert_eq!(seen, 5);
        let width = |text: &str| fonts.width(text, 20.0, Face::Strong);
        assert!((width("ДA") - width("Д") - width("A")).abs() < 0.01);
    }

    #[test]
    fn rows_are_no_wider_than_asked() {
        let fonts = Fonts::default();
        let text = "Pociąg odjeżdża o 10:15 z toru pierwszego.\nNieprawdopodobniejszerozwlekłesłowo";
        let rows = fonts.wrap(text, 16.0, Face::Sans, 120.0);
        assert!(rows.len() > 4);
        for row in &rows {
            assert!(fonts.width(row, 16.0, Face::Sans) <= 120.0, "{row}");
        }
        let letters = |text: &str| text.chars().filter(|letter| !letter.is_whitespace()).count();
        assert_eq!(rows.iter().map(|row| letters(row)).sum::<usize>(), letters(text));
    }

    #[test]
    fn a_text_too_long_ends_with_dots() {
        let fonts = Fonts::default();
        let short = fonts.fit("Próbowice Towarowe", 16.0, Face::Sans, 80.0);
        assert!(short.ends_with('…') && fonts.width(&short, 16.0, Face::Sans) <= 80.0);
        assert_eq!(fonts.fit("Ab", 16.0, Face::Sans, 80.0), "Ab");
    }

    #[test]
    fn letters_are_drawn_once_and_a_full_picture_begins_anew() {
        let mut fonts = Fonts::default();
        let count = |fonts: &mut Fonts| {
            let mut count = 0;
            fonts.row(Vec2::new(10.0, 20.0), "aaa b", 20.0, Face::Sans, |_, _| {
                count += 1
            });
            count
        };
        assert_eq!(count(&mut fonts), 4);
        let version = fonts.version;
        assert_eq!(count(&mut fonts), 4);
        assert_eq!(fonts.version, version);
        for size in 20..400 {
            fonts.row(Vec2::ZERO, "ABCDEFGH", size as f32, Face::Strong, |_, _| {});
        }
        assert!(fonts.full);
        fonts.begin();
        assert_eq!(count(&mut fonts), 4);
    }

    #[test]
    fn what_belongs_together_stays_in_one_row() {
        assert_eq!(
            held_together("od 0 % do 100 %."),
            ["od", "0 %", "do", "100", "%."]
        );
        assert_eq!(
            held_together("Jadę w lewo i z powrotem"),
            ["Jadę", "w lewo", "i z powrotem"]
        );
        assert!(held_together("  ").is_empty());
    }
}
