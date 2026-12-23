// SPDX-License-Identifier: MPL-2.0
//! Draws the shapes of the map into a picture, without a window and a graphics card.

use image::{Rgb, RgbImage};
use rsz_map::{Align, Role, Shape, Theme};

#[path = "../../../../content/generator/src/font.rs"]
mod font;

/// The size of a letter of the font, dots.
const LETTER: [f32; 2] = [6.0, 11.0];

pub struct Painter {
    pub image: RgbImage,
    theme: Theme,
    /// How much of each pixel the shape being drawn covers.
    cover: Vec<f32>,
}

impl Painter {
    pub fn new([width, height]: [f32; 2], theme: Theme) -> Self {
        let paper = Rgb(Role::Paper.colour(theme));
        let (width, height) = (width as u32, height as u32);
        Self {
            image: RgbImage::from_pixel(width, height, paper),
            theme,
            cover: vec![0.0; (width * height) as usize],
        }
    }

    pub fn draw(&mut self, shapes: &[Shape], [left, top]: [f32; 2]) {
        let moved = |point: &[f32; 2]| [point[0] + left, point[1] + top];
        for shape in shapes {
            match shape {
                Shape::Line {
                    points,
                    role,
                    width,
                    dash,
                } => {
                    let points: Vec<_> = points.iter().map(moved).collect();
                    self.line(&points, *role, *width, *dash);
                }
                Shape::Area { points, role } => {
                    let points: Vec<_> = points.iter().map(moved).collect();
                    self.area(&points, *role);
                }
                Shape::Text {
                    text,
                    at,
                    size,
                    align,
                    role,
                } => self.text(text, moved(at), *size, *align, *role),
            }
        }
    }

    /// Covers the pixels in a box as much as `how` says of their middles, 0 to 1.
    fn fill(&mut self, corners: [f32; 4], how: impl Fn(f32, f32) -> f32) {
        let (width, height) = self.image.dimensions();
        let range = |low: f32, high: f32, most: u32| {
            (low.floor().max(0.0) as u32)..(high.ceil().clamp(0.0, most as f32) as u32)
        };
        for y in range(corners[1], corners[3], height) {
            for x in range(corners[0], corners[2], width) {
                let cover = &mut self.cover[(y * width + x) as usize];
                *cover = cover.max(how(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0));
            }
        }
    }

    /// Paints what is covered, and forgets it.
    fn paint(&mut self, role: Role, corners: [f32; 4]) {
        let colour = role.colour(self.theme);
        let (width, height) = self.image.dimensions();
        let range = |low: f32, high: f32, most: u32| {
            (low.floor().max(0.0) as u32)..(high.ceil().clamp(0.0, most as f32) as u32)
        };
        for y in range(corners[1], corners[3], height) {
            for x in range(corners[0], corners[2], width) {
                let cover = std::mem::take(&mut self.cover[(y * width + x) as usize]);
                if cover > 0.0 {
                    let Rgb(pixel) = self.image.get_pixel_mut(x, y);
                    for (part, new) in pixel.iter_mut().zip(colour) {
                        *part = (f32::from(*part) * (1.0 - cover) + f32::from(new) * cover).round() as u8;
                    }
                }
            }
        }
    }

    fn line(&mut self, points: &[[f32; 2]], role: Role, width: f32, dash: Option<[f32; 2]>) {
        let half = 0.5 * width.max(1.0);
        // a thinner line than a pixel is a paler one
        let strength = width.min(1.0);
        let mut all = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        let mut gone = 0.0;
        for pair in points.windows(2) {
            let [[ax, ay], [bx, by]] = [pair[0], pair[1]];
            let (dx, dy) = (bx - ax, by - ay);
            let length = dx.hypot(dy);
            if length == 0.0 {
                continue;
            }
            let out = half + 1.0;
            let corners = [
                ax.min(bx) - out,
                ay.min(by) - out,
                ax.max(bx) + out,
                ay.max(by) + out,
            ];
            let start = gone;
            self.fill(corners, |x, y| {
                let along = ((x - ax) * dx + (y - ay) * dy) / length;
                if let Some([on, off]) = dash
                    && (start + along).rem_euclid(on + off) > on
                {
                    return 0.0;
                }
                let near = along.clamp(0.0, length) / length;
                let away = (x - ax - dx * near).hypot(y - ay - dy * near);
                (half + 0.5 - away) * strength
            });
            gone += length;
            all = [
                all[0].min(corners[0]),
                all[1].min(corners[1]),
                all[2].max(corners[2]),
                all[3].max(corners[3]),
            ];
        }
        self.paint(role, all);
    }

    fn area(&mut self, points: &[[f32; 2]], role: Role) {
        let bounds = points
            .iter()
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |all, [x, y]| {
                [all[0].min(*x), all[1].min(*y), all[2].max(*x), all[3].max(*y)]
            });
        let corners = [bounds[0] - 1.0, bounds[1] - 1.0, bounds[2] + 1.0, bounds[3] + 1.0];
        let turn: f32 = (0..points.len())
            .map(|at| {
                let ([ax, ay], [bx, by]) = (points[at], points[(at + 1) % points.len()]);
                ax * by - bx * ay
            })
            .sum();
        self.fill(corners, |x, y| {
            let inside = |at: usize| {
                let ([ax, ay], [bx, by]) = (points[at], points[(at + 1) % points.len()]);
                let length = (bx - ax).hypot(by - ay);
                if length == 0.0 {
                    return f32::MAX;
                }
                ((bx - ax) * (y - ay) - (by - ay) * (x - ax)) / length * turn.signum()
            };
            (0..points.len()).map(inside).fold(f32::MAX, f32::min) + 0.5
        });
        self.paint(role, corners);
    }

    fn text(&mut self, text: &str, at: [f32; 2], size: f32, align: Align, role: Role) {
        // a dot is a whole pixel or more, or the letters fall apart
        let dot = (size / 12.0).max(1.0);
        let step = LETTER[0] * dot;
        let width = step * text.chars().count() as f32;
        let left = match align {
            Align::Left => at[0],
            Align::Middle => at[0] - 0.5 * width,
            Align::Right => at[0] - width,
        };
        let (left, top) = (left.round(), (at[1] - 0.5 * LETTER[1] * dot).round());
        // a rim of the paper first, so that it can be read over lines
        for (role, rim) in [(Role::Paper, 1.0), (role, 0.0)] {
            for (place, letter) in text.chars().enumerate() {
                for (row, bits) in glyph(letter).into_iter().enumerate() {
                    for column in (0..5).filter(|column| bits & (0x10 >> column) != 0) {
                        let x = left + step * place as f32 + dot * column as f32;
                        let y = top + dot * row as f32;
                        let [x, y, right, low] = [x - rim, y - rim, x + dot + rim, y + dot + rim];
                        let corners = [x, y, right, low];
                        let part = |low: f32, high: f32, at: f32| {
                            (high.min(at + 0.5) - low.max(at - 0.5)).clamp(0.0, 1.0)
                        };
                        self.fill(corners, |px, py| part(x, right, px) * part(y, low, py));
                    }
                }
            }
            self.paint(
                role,
                [
                    left - 1.0,
                    top - 1.0,
                    left + width + 1.0,
                    top + LETTER[1] * dot + 1.0,
                ],
            );
        }
    }
}

/// The letters the font of the signs lacks are here.
fn glyph(letter: char) -> [u8; 11] {
    let rows = match letter {
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '~' => [0b00000, 0b00000, 0b01000, 0b10101, 0b00010, 0b00000, 0b00000],
        '_' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111],
        '<' => [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010],
        '>' => [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        '#' => [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010],
        '\u{2030}' => [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b11011, 0b01011],
        _ => return font::glyph(letter),
    };
    let mut all = [0; 11];
    all[2..9].copy_from_slice(&rows);
    all
}
