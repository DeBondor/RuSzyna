// SPDX-License-Identifier: MPL-2.0
//! Letters made of strokes, drawn for this program. They are kept on the card as the distance to their edge, so one picture does for
//! all sizes.
//!
//! A letter lies on a grid: `x` from 0 to the right, `y` from 0 at the foot of the letters up; capitals are 7 high, small letters 5,
//! tails go down to -2. A stroke is a row of points, each two characters: `x` as a digit and `y` as a letter, `a` for -2 up to `l` for
//! 9. Corners are rounded, but not after a `.`.

use std::collections::HashMap;
use std::sync::OnceLock;

use glam::Vec2;

/// Height of a capital letter on the grid.
const CAPITAL: f32 = 7.0;
/// Lowest and highest point of the grid with room for the strokes.
const LOW: f32 = -3.3;
const HIGH: f32 = 10.3;
/// Half of the thickness of a stroke.
const PEN: f32 = 0.42;
/// Texels of the picture for a step of the grid.
const TEXELS: f32 = 4.0;
/// The field reaches this far from the edge, in steps of the grid.
const REACH: f32 = 1.0;
/// Room around a letter in its cell, steps of the grid.
const MARGIN: f32 = PEN + REACH;
const ROUNDING: f32 = 1.6;
const ATLAS_WIDTH: usize = 512;

/// Letters, their widths and strokes.
const LETTERS: &str = "\
A 5 0c.2j.3j.5c 1e4e
B 5 0c.0j.3j5j5g.3g.0g 3g.5g5c0c.
C 5 5h5j0j0c5c5e
D 5 0c.0j.5j5c0c.
E 4 4j.0j.0c.4c 0g.3g
F 4 4j.0j.0c 0g.3g
G 5 5h5j0j0c5c5f.3f
H 5 0c.0j 5c.5j 0g.5g
I 0 0c.0j
J 4 4j.4c0c0e
K 5 0c.0j 5j.0f 2g.5c
L 4 0j.0c.4c
M 6 0c.0j.3e.6j.6c
N 5 0c.0j.5c.5j
O 5 2j0j0c5c5j2j
P 5 0c.0j.5j5f0f.
Q 5 2j0j0c5c5j2j 3e.5c
R 5 0c.0j.5j5f0f. 2f.5c
S 5 5h5j0j0g5g5c0c0e
T 5 0j.5j 2c.2j
U 5 0j.0c5c5j
V 5 0j.2c.3c.5j
W 7 0j.2c.3h.4h.5c.7j
X 5 0c.5j 0j.5c
Y 5 0j.2f.5j 2f.2c
Z 5 0j.5j.0c.5c
a 4 0h4h4c 4f0f0c4c
b 4 0j.0c 0h4h4c0c
c 4 4h0h0c4c
d 4 4j.4c 4h0h0c4c
e 4 0e.4e4h0h0c4c
f 3 3j1j1c. 0h.3h
g 4 4h.4a0a 4h0h0c4c
h 4 0j.0c 0h4h4c.
i 0 0c.0h 0j.0j
j 1 1h.1a0a 1j.1j
k 4 0j.0c 4h.0e 1f.4c
l 1 0j.0c1c
m 6 0h.0c 0h3h3c. 3h6h6c.
n 4 0h.0c 0h4h4c.
o 4 2h0h0c4c4h2h
p 4 0h.0a 0h4h4c0c
q 4 4h.4a 4h0h0c4c
r 3 0h.0c 0g0h3h
s 4 4h0h0e4f4c0c.
t 3 1j.1c3c 0h.3h
u 4 0h.0c4c 4h.4c
v 4 0h.2c.4h
w 6 0h.1c.3g.5c.6h
x 4 0c.4h 0h.4c
y 4 0h.0c4c 4h.4a0a
z 4 0h.4h.0c.4c
0 5 2j0j0c5c5j2j
1 2 0h.2j.2c
2 5 0h0j5j5g0c.5c
3 5 0j.5j5g.2g 3g5g5c0c0d
4 5 3j.0e.5e 4g.4c
5 5 5j.0j.0g.5g5c0c
6 5 4j0j0c5c5g0g
7 5 0j.5j.2c
8 5 2g0g0j5j5g2g0g0c5c5g2g
9 5 5f0f0j5j5c1c
! 0 0f.0j 0c.0c
\" 2 0h.0j 2h.2j
# 6 1c.2j 4c.5j 0h.6h 0e.6e
$ 5 5i0i0g5g5d0d 2b.2k
% 6 0i.0i 1j.1j 1h.1h 0c.6j 6d.6d 5e.5e 5c.5c
& 6 6f6c0c0g3g4j1j1h.6c
' 0 0h.0j
( 2 2k0i0c2a
) 2 0k2i2c0a
* 4 2e.2j 0f.4i 0i.4f
+ 4 0f.4f 2d.2h
, 1 1c.0a
- 3 0f.3f
. 0 0c.0c
/ 4 0b.4k
: 0 0d.0d 0h.0h
; 1 1c.0a 1h.1h
< 4 4h.0f.4d
= 4 0e.4e 0g.4g
> 4 0h.4f.0d
? 5 0h0j5j5g2g2e. 2c.2c
@ 7 5e.5h3h3e7e7j0j0c6c
[ 2 2k.0k.0a.2a
\\ 4 0k.4b
] 2 0k.2k.2a.0a
^ 4 0h.2j.4h
_ 5 0b.5b
` 1 0k.1i
{ 3 3k1k1f0f1f1a3a
| 0 0a.0k
} 3 0k2k2f3f2f2a0a
~ 5 0f0g2g3e5e5f
\u{105} 4 0h4h4c 4f0f0c4c 4c.3a4a.
\u{107} 4 4h0h0c4c 2j.3k
\u{119} 4 0e.4e4h0h0c4c 3c.2a3a.
\u{142} 2 1j.1c2c 0e.2g
\u{144} 4 0h.0c 0h4h4c. 2j.3k
\u{f3} 4 2h0h0c4c4h2h 2j.3k
\u{15b} 4 4h0h0e4f4c0c. 2j.3k
\u{17a} 4 0h.4h.0c.4c 2j.3k
\u{17c} 4 0h.4h.0c.4c 2j.2j
\u{104} 5 0c.2j.3j.5c 1e4e 5c.4a5a.
\u{106} 5 5h5j0j0c5c5e 2k.3l
\u{118} 4 4j.0j.0c.4c 0g.3g 4c.3a4a.
\u{141} 5 1j.1c.5c 0e.3h
\u{143} 5 0c.0j.5c.5j 2k.3l
\u{d3} 5 2j0j0c5c5j2j 2k.3l
\u{15a} 5 5h5j0j0g5g5c0c0e 2k.3l
\u{179} 5 0j.5j.0c.5c 2k.3l
\u{17b} 5 0j.5j.0c.5c 2l.2l
\u{b0} 3 1j0j0h3h3j1j
\u{b7} 0 0f.0f
\u{2013} 5 0f.5f
\u{2014} 8 0f.8f
\u{2026} 6 0c.0c 3c.3c 6c.6c
\u{201e} 3 1c.0a 3c.2a
\u{201d} 3 1j.0h 3j.2h
\u{2019} 1 1j.0h
\u{2192} 6 0f.6f 4h.6f.4d
\u{2190} 6 6f.0f 2h.0f.2d
\u{2191} 4 2c.2j 0h.2j.4h
\u{2193} 4 2j.2c 0e.2c.4e
\u{25a1} 5 0c.0j.5j.5c.0c.
";

/// A letter in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    /// Distance to the next letter for a capital 1 high.
    pub advance: f32,
    /// Corners of its quad from its place on the line, for a capital 1 high: left, top, right, bottom, `y` down.
    pub quad: [f32; 4],
    /// The same corners in the picture, 0 to 1.
    pub uv: [f32; 4],
}

/// The letters with their picture.
#[derive(Debug)]
pub struct Font {
    glyphs: HashMap<char, Glyph>,
    /// Size of the picture.
    pub size: (u32, u32),
    /// Distances: 128 is the edge, 255 one step of [`Font::steps`] inside of it.
    pub texels: Vec<u8>,
}

struct Strokes {
    letter: char,
    width: f32,
    lines: Vec<(Vec2, Vec2)>,
}

/// The points of a stroke and whether the corner at each is rounded.
fn points(stroke: &str) -> Vec<(Vec2, bool)> {
    let mut points: Vec<(Vec2, bool)> = Vec::new();
    let mut letters = stroke.chars();
    while let Some(x) = letters.next() {
        if x == '.' {
            if let Some(last) = points.last_mut() {
                last.1 = false;
            }
            continue;
        }
        let x = x.to_digit(10).unwrap_or(0) as f32;
        let y = letters
            .next()
            .map_or(0.0, |y| (y as u32 as f32) - ('c' as u32 as f32));
        points.push((Vec2::new(x, y), true));
    }
    points
}

/// The lines of a stroke with its corners rounded.
fn lines_of(stroke: &str, lines: &mut Vec<(Vec2, Vec2)>) {
    let points = points(stroke);
    let Some(&(mut last, _)) = points.first() else {
        return;
    };
    if points.len() == 1 || points.iter().all(|point| point.0 == last) {
        lines.push((last, last));
        return;
    }
    for index in 1..points.len() {
        let (point, round) = points[index];
        let next = points.get(index + 1).filter(|_| round);
        let Some(&(next, _)) = next else {
            lines.push((last, point));
            last = point;
            continue;
        };
        let (back, ahead) = (points[index - 1].0 - point, next - point);
        let (from, to) = (
            point + back.normalize_or_zero() * ROUNDING.min(back.length() * 0.5),
            point + ahead.normalize_or_zero() * ROUNDING.min(ahead.length() * 0.5),
        );
        lines.push((last, from));
        let mut before = from;
        for step in 1..=6 {
            let t = step as f32 / 6.0;
            // a little fuller than a parabola, nearer to a circle
            let weight = 1.25;
            let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t) * weight, t * t);
            let spot = (from * a + point * b + to * c) / (a + b + c);
            lines.push((before, spot));
            before = spot;
        }
        last = to;
    }
}

fn read() -> Vec<Strokes> {
    LETTERS
        .lines()
        .filter_map(|line| {
            let mut letters = line.chars();
            let letter = letters.next()?;
            let mut words = letters.as_str().split_whitespace();
            let width = words.next()?.parse().ok()?;
            let mut lines = Vec::new();
            words.for_each(|stroke| lines_of(stroke, &mut lines));
            Some(Strokes { letter, width, lines })
        })
        .collect()
}

fn distance(point: Vec2, (a, b): (Vec2, Vec2)) -> f32 {
    let along = b - a;
    let t = ((point - a).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
    point.distance(a + along * t)
}

impl Font {
    /// The letters. They are made once.
    pub fn get() -> &'static Self {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(Self::make)
    }

    fn make() -> Self {
        let height = ((HIGH - LOW) * TEXELS).ceil() as usize;
        let letters = read();
        let cell = |letter: &Strokes| ((letter.width + 2.0 * MARGIN) * TEXELS).ceil() as usize;
        // rows of letters
        let (mut x, mut row) = (0, 0);
        let mut places = Vec::with_capacity(letters.len());
        for letter in &letters {
            let width = cell(letter);
            if x + width > ATLAS_WIDTH {
                (x, row) = (0, row + 1);
            }
            places.push((x, row * height));
            x += width;
        }
        let size = (ATLAS_WIDTH, (row + 1) * height);
        let mut texels = vec![0; size.0 * size.1];
        let mut glyphs = HashMap::with_capacity(letters.len());
        for (letter, &(left, top)) in letters.iter().zip(&places) {
            let width = cell(letter);
            for y in 0..height {
                for x in 0..width {
                    let point = Vec2::new(
                        (x as f32 + 0.5) / TEXELS - MARGIN,
                        HIGH - (y as f32 + 0.5) / TEXELS,
                    );
                    let nearest = letter
                        .lines
                        .iter()
                        .map(|line| distance(point, *line))
                        .fold(f32::INFINITY, f32::min);
                    let inside = (PEN - nearest) / REACH;
                    texels[(top + y) * size.0 + left + x] = (128.0 + 127.0 * inside).clamp(0.0, 255.0) as u8;
                }
            }
            let uv = [
                left as f32 / size.0 as f32,
                top as f32 / size.1 as f32,
                (left + width) as f32 / size.0 as f32,
                (top + height) as f32 / size.1 as f32,
            ];
            let right = width as f32 / TEXELS - MARGIN;
            let bottom = height as f32 / TEXELS - HIGH;
            let glyph = Glyph {
                advance: (letter.width + 2.0) / CAPITAL,
                quad: [-MARGIN, -HIGH, right, bottom].map(|value| value / CAPITAL),
                uv,
            };
            glyphs.insert(letter.letter, glyph);
        }
        Self {
            glyphs,
            size: (size.0 as u32, size.1 as u32),
            texels,
        }
    }

    /// A letter; an empty box for one there is none of. `None` for spaces.
    pub fn glyph(&self, letter: char) -> Option<&Glyph> {
        if letter.is_whitespace() {
            return None;
        }
        self.glyphs.get(&letter).or_else(|| self.glyphs.get(&'\u{25a1}'))
    }

    /// Distance to the next letter for capitals 1 high.
    pub fn advance(&self, letter: char) -> f32 {
        self.glyph(letter).map_or(4.0 / CAPITAL, |glyph| glyph.advance)
    }

    /// Steps of the field in a pixel for capitals so many pixels high.
    pub fn steps(capital: f32) -> f32 {
        // 0 to 1 of the texture is 2 * REACH steps of the grid
        2.0 * REACH * capital / CAPITAL
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_letters_of_english_and_polish_are_there() {
        let font = Font::get();
        let polish = "\u{105}\u{107}\u{119}\u{142}\u{144}\u{f3}\u{15b}\u{17a}\u{17c}";
        let ascii = (33..127_u8).map(char::from);
        for letter in ascii.chain(polish.chars()).chain(polish.to_uppercase().chars()) {
            assert!(font.glyphs.contains_key(&letter), "{letter:?}");
        }
        assert!(font.glyph(' ').is_none());
        assert_eq!(font.glyph('\u{4e00}'), font.glyphs.get(&'\u{25a1}'));
    }

    #[test]
    fn letters_have_strokes_in_their_cells_and_nothing_at_the_edges() {
        let font = Font::get();
        let (width, height) = (font.size.0 as usize, font.size.1 as usize);
        assert_eq!(font.texels.len(), width * height);
        for (letter, glyph) in &font.glyphs {
            let cell = |at: usize, size: usize| (glyph.uv[at] * size as f32).round() as usize;
            let (left, top, right, bottom) =
                (cell(0, width), cell(1, height), cell(2, width), cell(3, height));
            let texel = |x: usize, y: usize| font.texels[y * width + x];
            let ink = (top..bottom)
                .flat_map(|y| (left..right).map(move |x| (x, y)))
                .filter(|&(x, y)| texel(x, y) > 128);
            assert!(ink.count() >= 4, "{letter:?} is empty");
            for y in top..bottom {
                assert!(
                    texel(left, y) < 100 && texel(right - 1, y) < 100,
                    "{letter:?} is cut"
                );
            }
            for x in left..right {
                assert!(
                    texel(x, top) < 110 && texel(x, bottom - 1) < 110,
                    "{letter:?} is cut"
                );
            }
        }
    }
}
