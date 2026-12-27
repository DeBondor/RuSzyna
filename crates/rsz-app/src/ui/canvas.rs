// SPDX-License-Identifier: MPL-2.0
//! What the interface is drawn of: a list of rectangles, letters and pictures, as plain data.

use bytemuck::{Pod, Zeroable};
use rsz_core::glam::{Vec2, Vec4};

use crate::ui::font::{ATLAS, CAPITALS, Face, Fonts};

/// A rectangle, `y` down, pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The left top corner.
    pub min: Vec2,
    /// The right bottom one.
    pub max: Vec2,
}

impl Rect {
    /// By its corner and its size.
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            min: Vec2::new(x, y),
            max: Vec2::new(x + width, y + height),
        }
    }

    /// Width.
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Height.
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// The middle.
    pub fn centre(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Whether a point is in it.
    pub fn contains(&self, point: Vec2) -> bool {
        point.cmpge(self.min).all() && point.cmplt(self.max).all()
    }

    /// The same with its sides moved in.
    pub fn shrunk(&self, by: f32) -> Self {
        Self {
            min: self.min + by,
            max: (self.max - by).max(self.min + by),
        }
    }

    /// What both have.
    pub fn common(&self, other: &Self) -> Self {
        let min = self.min.max(other.min);
        Self {
            min,
            max: self.max.min(other.max).max(min),
        }
    }

    /// Cuts so much off the top and gives it.
    pub fn cut_top(&mut self, height: f32) -> Self {
        let edge = (self.min.y + height).min(self.max.y);
        let top = Self {
            min: self.min,
            max: Vec2::new(self.max.x, edge),
        };
        self.min.y = edge;
        top
    }

    /// Cuts so much off the bottom and gives it.
    pub fn cut_bottom(&mut self, height: f32) -> Self {
        let edge = (self.max.y - height).max(self.min.y);
        let bottom = Self {
            min: Vec2::new(self.min.x, edge),
            max: self.max,
        };
        self.max.y = edge;
        bottom
    }

    /// Cuts so much off the left and gives it.
    pub fn cut_left(&mut self, width: f32) -> Self {
        let edge = (self.min.x + width).min(self.max.x);
        let left = Self {
            min: self.min,
            max: Vec2::new(edge, self.max.y),
        };
        self.min.x = edge;
        left
    }

    /// Cuts so much off the right and gives it.
    pub fn cut_right(&mut self, width: f32) -> Self {
        let edge = (self.max.x - width).max(self.min.x);
        let right = Self {
            min: Vec2::new(edge, self.min.y),
            max: self.max,
        };
        self.max.x = edge;
        right
    }

    /// One of this size in its middle.
    pub fn middle(&self, width: f32, height: f32) -> Self {
        let centre = self.centre();
        Self::new(
            (centre.x - width * 0.5).round(),
            (centre.y - height * 0.5).round(),
            width,
            height,
        )
    }
}

/// How a text lies to its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// It begins there.
    #[default]
    Left,
    /// Its middle is there.
    Centre,
    /// It ends there.
    Right,
}

/// A rectangle as the shader takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Quad {
    /// Left, top, right, bottom, pixels.
    pub rect: [f32; 4],
    /// The same in the picture, 0 to 1.
    pub uv: [f32; 4],
    /// sRGB with opacity, 0 to 1.
    pub colour: [f32; 4],
    /// What of it is seen: left, top, right, bottom, pixels.
    pub window: [f32; 4],
    /// The kind, the radius of the corners, the thickness of an outline (0: filled) or which picture it is, the softness of the edge.
    pub shape: [f32; 4],
}

/// The kinds of quads.
pub const PLAIN: f32 = 0.0;
/// A letter of the picture of the font.
pub const LETTER: f32 = 1.0;
/// One of the pictures given to the painter.
pub const PICTURE: f32 = 2.0;
/// A line from the left top corner of the rectangle to its right bottom one, whichever way these lie.
pub const LINE: f32 = 3.0;
/// A triangle: two corners are in the rectangle, the third one is at the first place of the picture.
pub const TRIANGLE: f32 = 4.0;
/// A ground which gets fainter towards its sides, so far from each as the places of the picture say.
pub const SOFT: f32 = 5.0;

/// The pictures of the painter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// The large one behind the words of the loading.
    Photo = 0,
    /// The train from its side.
    Train = 1,
}

/// The list, the later over the earlier. Colours are sRGB with opacity.
pub struct Canvas {
    /// The rectangles.
    pub quads: Vec<Quad>,
    /// The letters.
    pub fonts: Fonts,
    /// The texts of this picture which didn't fit into their places, for tests: a translation may be longer than the original.
    pub cut: Vec<String>,
    windows: Vec<Rect>,
    size: Vec2,
    /// How much there is of what is drawn, 0 to 1.
    fade: f32,
    /// How far the shadow of the letters reaches, pixels, and how dark it is, 0 to 1.
    halo: (f32, f32),
}

/// Puts the shadow of the letters from `first` on under them: the same letters in the dark many times over, close around their places.
fn shadow_of(quads: &mut Vec<Quad>, first: usize, reach: f32, part: f32) {
    // how far away, as a share of the reach, how many times around, and how dark each is
    const RINGS: [(f32, usize, f32); 2] = [(0.5, 8, 0.44), (1.0, 12, 0.21)];
    let letters = quads.split_off(first);
    for (away, count, dark) in RINGS {
        for number in 0..count {
            let turn = std::f32::consts::TAU * number as f32 / count as f32;
            let (across, down) = (turn.cos() * reach * away, turn.sin() * reach * away);
            quads.extend(letters.iter().map(|letter| {
                let [left, top, right, foot] = letter.rect;
                Quad {
                    rect: [left + across, top + down, right + across, foot + down],
                    colour: [0.0, 0.004, 0.01, dark * part],
                    ..*letter
                }
            }));
        }
    }
    quads.extend(letters);
}

impl Default for Canvas {
    fn default() -> Self {
        Self {
            quads: Vec::new(),
            fonts: Fonts::default(),
            cut: Vec::new(),
            windows: Vec::new(),
            size: Vec2::new(1280.0, 720.0),
            fade: 1.0,
            halo: (0.0, 0.0),
        }
    }
}

impl Canvas {
    /// Begins a picture of a size, pixels.
    pub fn begin(&mut self, size: Vec2) {
        self.quads.clear();
        self.cut.clear();
        self.windows.clear();
        self.fonts.begin();
        self.size = size;
        self.fade = 1.0;
        self.halo = (0.0, 0.0);
    }

    /// What follows in this picture is only so much there, 0 to 1: a page which comes in.
    pub fn set_fade(&mut self, fade: f32) {
        self.fade = fade.clamp(0.0, 1.0);
    }

    /// The letters which follow have a shadow close around them, which reaches so many pixels: words over the picture need no ground.
    /// `dark` is how much of it there is, 0 to 1. None with a reach of 0.
    pub fn set_halo(&mut self, reach: f32, dark: f32) {
        self.halo = (reach.max(0.0), dark.clamp(0.0, 1.0));
    }

    /// Whether letters have a shadow now.
    pub fn has_halo(&self) -> bool {
        self.halo.0 > 0.0 && self.halo.1 > 0.0
    }

    /// Nothing is cut off any more.
    pub fn uncut(&mut self) {
        self.windows.clear();
    }

    fn faded(&self, colour: Vec4) -> Vec4 {
        colour.with_w(colour.w * self.fade)
    }

    /// The places of all that is drawn, as far as it is seen: for the test of how much the interface covers.
    #[cfg(test)]
    pub fn drawn(&self) -> impl Iterator<Item = Rect> {
        let of = |[left, top, right, bottom]: [f32; 4]| Rect {
            min: Vec2::new(left, top),
            max: Vec2::new(right, bottom),
        };
        self.quads
            .iter()
            .map(move |quad| of(quad.rect).common(&of(quad.window)))
    }

    /// The whole of it.
    pub fn whole(&self) -> Rect {
        Rect {
            min: Vec2::ZERO,
            max: self.size,
        }
    }

    /// What is seen now.
    pub fn window(&self) -> Rect {
        self.windows.last().copied().unwrap_or_else(|| self.whole())
    }

    /// What follows is only seen in `window`, until [`Canvas::pop`].
    pub fn push(&mut self, window: Rect) {
        let window = window.common(&self.window());
        self.windows.push(window);
    }

    /// Ends the last window.
    pub fn pop(&mut self) {
        self.windows.pop();
    }

    fn quad(&mut self, rect: Rect, uv: [f32; 4], colour: Vec4, shape: [f32; 4]) {
        let colour = self.faded(colour);
        let window = self.window();
        // the soft edge of a shadow reaches out
        let reach = Rect {
            min: rect.min - shape[3],
            max: rect.max + shape[3],
        };
        let seen = reach.common(&window);
        if seen.width() <= 0.0 || seen.height() <= 0.0 || colour.w <= 0.0 {
            return;
        }
        self.quads.push(Quad {
            rect: [rect.min.x, rect.min.y, rect.max.x, rect.max.y],
            uv,
            colour: colour.to_array(),
            window: [window.min.x, window.min.y, window.max.x, window.max.y],
            shape,
        });
    }

    /// A filled rectangle with round corners.
    pub fn rect(&mut self, rect: Rect, radius: f32, colour: Vec4) {
        self.quad(rect, [0.0; 4], colour, [PLAIN, radius, 0.0, 0.0]);
    }

    /// Its outline, `thickness` wide, inside of it.
    pub fn outline(&mut self, rect: Rect, radius: f32, thickness: f32, colour: Vec4) {
        self.quad(rect, [0.0; 4], colour, [PLAIN, radius, thickness, 0.0]);
    }

    /// The shadow of a rectangle, soft for so many pixels.
    pub fn shadow(&mut self, rect: Rect, radius: f32, softness: f32, colour: Vec4) {
        self.quad(rect, [0.0; 4], colour, [PLAIN, radius, 0.0, softness]);
    }

    /// A ground which ends in nothing: `fades` are how far from its left, top, right and bottom side it gets there, pixels.
    pub fn soft(&mut self, rect: Rect, fades: [f32; 4], colour: Vec4) {
        self.quad(rect, fades, colour, [SOFT, 0.0, 0.0, 0.0]);
    }

    /// A disc.
    pub fn disc(&mut self, centre: Vec2, radius: f32, colour: Vec4) {
        let rect = Rect {
            min: centre - radius,
            max: centre + radius,
        };
        self.rect(rect, radius, colour);
    }

    /// Something whose rectangle doesn't say where it is: `low` and `high` do.
    fn free(&mut self, low: Vec2, high: Vec2, quad: Quad) {
        let window = self.window();
        let seen = Rect { min: low, max: high }.common(&window);
        let is_seen = seen.width() > 0.0 && seen.height() > 0.0 && quad.colour[3] > 0.0;
        let mut quad = quad;
        quad.colour[3] *= self.fade;
        let is_sound = quad.rect.iter().chain(&quad.uv).all(|place| place.is_finite());
        if is_seen && is_sound {
            self.quads.push(Quad {
                window: [window.min.x, window.min.y, window.max.x, window.max.y],
                ..quad
            });
        }
    }

    /// A straight line with round ends.
    pub fn line(&mut self, from: Vec2, to: Vec2, width: f32, colour: Vec4) {
        // thinner than a pixel it is fainter instead, or it would flicker
        let shown = width.max(1.0);
        let colour = Vec4::new(colour.x, colour.y, colour.z, colour.w * (width / shown).max(0.0));
        let half = shown * 0.5;
        self.free(
            from.min(to) - half - 1.0,
            from.max(to) + half + 1.0,
            Quad {
                rect: [from.x, from.y, to.x, to.y],
                uv: [0.0; 4],
                colour: colour.to_array(),
                window: [0.0; 4],
                shape: [LINE, half, 0.0, 0.0],
            },
        );
    }

    /// A filled convex area by its corners in their order.
    pub fn area(&mut self, corners: &[Vec2], colour: Vec4) {
        let Some((first, rest)) = corners.split_first() else {
            return;
        };
        let count = rest.len();
        for (number, pair) in rest.windows(2).enumerate() {
            let [b, c] = [pair[0], pair[1]];
            // only the edges which are those of the whole area are smooth, or the seams would be seen
            let smooth = [number == 0, true, number + 2 == count];
            let edges = (0..3)
                .filter(|edge| smooth[*edge])
                .map(|edge| 1 << edge)
                .sum::<u8>();
            self.free(
                first.min(b).min(c) - 1.0,
                first.max(b).max(c) + 1.0,
                Quad {
                    rect: [first.x, first.y, b.x, b.y],
                    uv: [c.x, c.y, 0.0, 0.0],
                    colour: colour.to_array(),
                    window: [0.0; 4],
                    shape: [TRIANGLE, f32::from(edges), 0.0, 0.0],
                },
            );
        }
    }

    /// The large picture of the painter, cut to fill a rectangle. `aspect` is its width by its height, `focus` the place on it, 0 to 1,
    /// which stays in sight whatever is cut away, and `zoom` how much larger it is than it has to be.
    pub fn photo(&mut self, rect: Rect, aspect: f32, focus: Vec2, zoom: f32, colour: Vec4) {
        let own = rect.width() / rect.height().max(1.0);
        let seen = if own > aspect {
            Vec2::new(1.0, aspect / own)
        } else {
            Vec2::new(own / aspect, 1.0)
        } / zoom.max(1.0);
        let low = (focus - seen * 0.5).clamp(Vec2::ZERO, Vec2::ONE - seen);
        let high = low + seen;
        let uv = [low.x, low.y, high.x, high.y];
        self.quad(rect, uv, colour, [PICTURE, 0.0, Slot::Photo as u8 as f32, 0.0]);
    }

    /// The whole picture of the train.
    pub fn train(&mut self, rect: Rect, colour: Vec4) {
        self.quad(
            rect,
            [0.0, 0.0, 1.0, 1.0],
            colour,
            [PICTURE, 0.0, Slot::Train as u8 as f32, 0.0],
        );
    }

    /// A row of text whose foot is at `at`. Returns its width.
    pub fn text(&mut self, at: Vec2, size: f32, face: Face, colour: Vec4, align: Align, text: &str) -> f32 {
        let colour = self.faded(colour);
        let width = self.fonts.width(text, size, face);
        let left = match align {
            Align::Left => at.x,
            Align::Centre => at.x - width * 0.5,
            Align::Right => at.x - width,
        };
        let window = self.window();
        let line = self.fonts.line(size);
        if at.y + line < window.min.y || at.y - line > window.max.y || colour.w <= 0.0 {
            return width;
        }
        let window = [window.min.x, window.min.y, window.max.x, window.max.y];
        let (quads, atlas) = (&mut self.quads, ATLAS as f32);
        let first = quads.len();
        self.fonts
            .row(Vec2::new(left, at.y), text, size, face, |place, letter| {
                let (from, to) = (letter.at / atlas, (letter.at + letter.size) / atlas);
                let end = place + letter.size;
                quads.push(Quad {
                    rect: [place.x, place.y, end.x, end.y],
                    uv: [from.x, from.y, to.x, to.y],
                    colour: colour.to_array(),
                    window,
                    shape: [LETTER, 0.0, 0.0, 0.0],
                });
            });
        let (reach, dark) = self.halo;
        if reach > 0.0 && dark > 0.0 {
            shadow_of(quads, first, reach, dark * colour.w);
        }
        width
    }

    /// A row of text in the middle of the height of a rectangle.
    pub fn text_in(&mut self, rect: Rect, size: f32, face: Face, colour: Vec4, align: Align, text: &str) {
        let whole = text;
        let text = self.fonts.fit(whole, size, face, rect.width());
        if text != whole {
            self.cut.push(whole.to_owned());
        }
        let foot = rect.centre().y + size * CAPITALS * 0.5;
        let x = match align {
            Align::Left => rect.min.x,
            Align::Centre => rect.centre().x,
            Align::Right => rect.max.x,
        };
        self.text(Vec2::new(x, foot), size, face, colour, align, &text);
    }
}

/// A colour from `0xRRGGBB` and its opacity.
pub fn colour(code: u32, opacity: f32) -> Vec4 {
    let part = |shift: u32| (code >> shift & 255) as f32 / 255.0;
    Vec4::new(part(16), part(8), part(0), opacity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutting_a_rectangle() {
        let mut rect = Rect::new(10.0, 10.0, 100.0, 50.0);
        assert_eq!(rect.cut_top(20.0), Rect::new(10.0, 10.0, 100.0, 20.0));
        assert_eq!(rect.cut_left(30.0), Rect::new(10.0, 30.0, 30.0, 30.0));
        assert_eq!(rect.cut_right(1000.0), Rect::new(40.0, 30.0, 70.0, 30.0));
        assert_eq!(rect.width(), 0.0);
    }

    #[test]
    fn what_is_outside_of_the_window_is_left_out() {
        let mut canvas = Canvas::default();
        canvas.begin(Vec2::new(100.0, 100.0));
        canvas.push(Rect::new(0.0, 0.0, 50.0, 50.0));
        canvas.push(Rect::new(40.0, 40.0, 50.0, 50.0));
        assert_eq!(canvas.window(), Rect::new(40.0, 40.0, 10.0, 10.0));
        canvas.rect(Rect::new(0.0, 0.0, 30.0, 30.0), 0.0, Vec4::ONE);
        assert!(canvas.quads.is_empty());
        canvas.pop();
        canvas.rect(Rect::new(0.0, 0.0, 30.0, 30.0), 0.0, Vec4::ONE);
        assert_eq!(canvas.quads.len(), 1);
    }

    #[test]
    fn lines_and_areas_may_lie_any_way() {
        let mut canvas = Canvas::default();
        canvas.begin(Vec2::new(100.0, 100.0));
        canvas.line(Vec2::new(90.0, 10.0), Vec2::new(10.0, 90.0), 2.0, Vec4::ONE);
        canvas.line(Vec2::new(-90.0, 10.0), Vec2::new(-10.0, 90.0), 2.0, Vec4::ONE);
        canvas.line(Vec2::new(f32::NAN, 10.0), Vec2::new(10.0, 90.0), 2.0, Vec4::ONE);
        assert_eq!(canvas.quads.len(), 1);
        // a thin one is faint and not lost
        canvas.line(Vec2::ZERO, Vec2::new(50.0, 0.0), 0.5, Vec4::ONE);
        assert_eq!((canvas.quads[1].colour[3], canvas.quads[1].shape[1]), (0.5, 0.5));
        canvas.quads.clear();
        let corners = [[10.0, 10.0], [50.0, 10.0], [50.0, 50.0], [10.0, 50.0]].map(Vec2::from);
        canvas.area(&corners, Vec4::ONE);
        // the seam between the two triangles isn't smooth, the outline is
        let edges: Vec<f32> = canvas.quads.iter().map(|quad| quad.shape[1]).collect();
        assert_eq!(edges, [3.0, 6.0]);
        canvas.area(&corners[..2], Vec4::ONE);
        assert_eq!(canvas.quads.len(), 2);
    }

    #[test]
    fn a_photo_fills_its_place_and_keeps_its_focus_in_sight() {
        let mut canvas = Canvas::default();
        canvas.begin(Vec2::new(100.0, 100.0));
        for (aspect, focus) in [(3.0, [0.1, 0.5]), (0.3, [0.9, 0.95]), (1.0, [0.5, 0.5])] {
            canvas.quads.clear();
            let focus = Vec2::from(focus);
            canvas.photo(canvas.whole(), aspect, focus, 1.03, Vec4::ONE);
            let [left, top, right, bottom] = canvas.quads[0].uv;
            assert!(left >= 0.0 && top >= 0.0 && right <= 1.001 && bottom <= 1.001);
            assert!((left..=right).contains(&focus.x) && (top..=bottom).contains(&focus.y));
            // nothing is pressed or drawn out
            let shown = (right - left) * aspect / (bottom - top);
            assert!((shown - 1.0).abs() < 1e-3, "{shown}");
        }
    }

    #[test]
    fn a_text_lies_where_it_is_put() {
        let mut canvas = Canvas::default();
        canvas.begin(Vec2::new(500.0, 100.0));
        let at = Vec2::new(250.0, 50.0);
        let width = canvas.text(at, 20.0, Face::Sans, Vec4::ONE, Align::Right, "Testowo");
        let right = canvas.quads.iter().map(|quad| quad.rect[2]).fold(0.0, f32::max);
        let left = canvas.quads.iter().map(|quad| quad.rect[0]).fold(1e9, f32::min);
        assert!((right - 250.0).abs() < 3.0 && (left - (250.0 - width)).abs() < 3.0);
    }

    #[test]
    fn colours() {
        assert_eq!(colour(0xff_0080, 0.5), Vec4::new(1.0, 0.0, 128.0 / 255.0, 0.5));
    }
}
