// SPDX-License-Identifier: MPL-2.0
//! Windows one sees through from side to side get dark glass. Without it the page behind shows in them, and a cab with white holes
//! looks like a wreck.

use rsz_texture::Image;

/// The dark behind the glass, and how much of it there is.
const DARK: [f32; 3] = [38.0, 43.0, 49.0];
const COVER: f32 = 0.88;
/// A pixel less opaque than this lets something through.
const WHOLE: u8 = 250;
/// Windows are so far over the rail, metres.
const HEIGHTS: std::ops::Range<f32> = 1.25..4.4;
/// There is so much of a wall over a window and below it, metres. Between the rungs of a ladder and the arms of a pantograph there isn't.
const WALL: f32 = 0.16;
/// It is no farther from a hole than this, metres: the other panes of a window are between.
const FAR: f32 = 1.4;
/// The part of the columns of a window which have such walls.
const WALLED: f32 = 0.85;
/// Smaller ones are cracks between parts, square metres.
const SMALLEST: f32 = 0.01;

struct Holes<'i> {
    image: &'i Image,
    width: usize,
    height: usize,
    seen: Vec<bool>,
}

impl Holes<'_> {
    fn is_hole(&self, place: usize) -> bool {
        self.image
            .rgba
            .get(place * 4 + 3)
            .is_some_and(|alpha| *alpha < WHOLE)
    }

    /// All pixels which hang together with one, and whether they reach the edge of the picture.
    fn around(&mut self, first: usize) -> (Vec<usize>, bool) {
        let (mut found, mut is_open) = (vec![first], false);
        self.seen[first] = true;
        let mut next = 0;
        while let Some(place) = found.get(next).copied() {
            next += 1;
            let (x, y) = (place % self.width, place / self.width);
            if x == 0 || y == 0 || x + 1 == self.width || y + 1 == self.height {
                is_open = true;
            }
            let beside = [
                (x > 0).then(|| place - 1),
                (x + 1 < self.width).then(|| place + 1),
                (y > 0).then(|| place - self.width),
                (y + 1 < self.height).then(|| place + self.width),
            ];
            for other in beside.into_iter().flatten() {
                if !self.seen[other] && self.is_hole(other) {
                    self.seen[other] = true;
                    found.push(other);
                }
            }
        }
        (found, is_open)
    }

    /// Whether there is a wall so `thick` in a column among these rows, which go away from a hole. Bars of the window and other panes may
    /// come first.
    fn has_wall(&self, x: usize, rows: impl Iterator<Item = usize>, thick: usize) -> bool {
        let mut solid = 0;
        for y in rows {
            solid = if self.is_hole(y * self.width + x) {
                0
            } else {
                solid + 1
            };
            if solid == thick {
                return true;
            }
        }
        false
    }

    /// Whether most columns of a hole have a wall above and below, no farther than `far`.
    fn is_walled(&self, hole: &[usize], thick: usize, far: usize) -> bool {
        let mut columns = std::collections::BTreeMap::new();
        for place in hole {
            let (x, y) = (place % self.width, place / self.width);
            let (top, foot) = columns.entry(x).or_insert((y, y));
            (*top, *foot) = (y.min(*top), y.max(*foot));
        }
        let walled = columns.iter().filter(|(x, (top, foot))| {
            let above = (top.saturating_sub(far)..*top).rev();
            let below = foot + 1..(foot + 1 + far).min(self.height);
            self.has_wall(**x, above, thick) && self.has_wall(**x, below, thick)
        });
        walled.count() as f32 >= columns.len() as f32 * WALLED
    }
}

/// Puts the dark behind the windows. The rail is `rail` pixels over the foot, and a metre has `scale` pixels.
pub fn darken(image: &mut Image, rail: u32, scale: f32) {
    let (width, height) = (image.width as usize, image.height as usize);
    if width * height == 0 || image.rgba.len() != width * height * 4 {
        return;
    }
    let mut holes = Holes {
        image,
        width,
        height,
        seen: vec![false; width * height],
    };
    let thick = ((WALL * scale) as usize).max(1);
    let far = (FAR * scale) as usize;
    let up = |y: usize| (height as f32 - rail as f32 - y as f32) / scale;
    let mut windows = Vec::new();
    for place in 0..width * height {
        if holes.seen[place] || !holes.is_hole(place) {
            continue;
        }
        let (hole, is_open) = holes.around(place);
        let is_large = hole.len() as f32 >= SMALLEST * scale * scale;
        let at_height = || {
            let rows = hole.iter().map(|place| place / width);
            let (top, foot) = rows.fold((height, 0), |(top, foot), y| (top.min(y), foot.max(y)));
            HEIGHTS.contains(&up(top)) && HEIGHTS.contains(&up(foot))
        };
        if !is_open && is_large && at_height() && holes.is_walled(&hole, thick, far) {
            windows.extend(hole);
        }
    }
    for place in windows {
        if let Some(pixel) = image.rgba.get_mut(place * 4..place * 4 + 4) {
            let own = f32::from(pixel[3]) / 255.0;
            let behind = (1.0 - own) * COVER;
            let whole = own + behind;
            for (channel, dark) in pixel.iter_mut().zip(DARK) {
                *channel = ((f32::from(*channel) * own + dark * behind) / whole).round() as u8;
            }
            pixel[3] = (whole * 255.0).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: f32 = 20.0;

    /// A vehicle 80 pixels long and high with some holes: left, top, right, bottom.
    fn vehicle(holes: &[[usize; 4]]) -> Image {
        let mut rgba = [200, 100, 50, 255].repeat(80 * 80);
        for [left, top, right, foot] in holes {
            for y in *top..*foot {
                for x in *left..*right {
                    rgba[(y * 80 + x) * 4..][..4].fill(0);
                }
            }
        }
        Image {
            width: 80,
            height: 80,
            rgba,
        }
    }

    fn alpha(image: &Image, x: usize, y: usize) -> u8 {
        image.rgba[(y * 80 + x) * 4 + 3]
    }

    #[test]
    fn a_window_is_dark() {
        let mut image = vehicle(&[[10, 16, 30, 32]]);
        darken(&mut image, 0, SCALE);
        assert_eq!(alpha(&image, 20, 20), 224);
        assert_eq!(image.rgba[(20 * 80 + 20) * 4..][..3], [38, 43, 49]);
        assert_eq!(image.rgba[..4], [200, 100, 50, 255]);
    }

    #[test]
    fn a_window_may_have_bars() {
        let mut image = vehicle(&[[10, 16, 30, 23], [10, 24, 30, 36]]);
        darken(&mut image, 0, SCALE);
        assert_eq!((alpha(&image, 20, 18), alpha(&image, 20, 30)), (224, 224));
    }

    #[test]
    fn other_holes_stay_open() {
        // under the frame, open to the side, and between bars with nothing over them
        let mut image = vehicle(&[
            [10, 64, 30, 74],
            [60, 20, 80, 32],
            [10, 0, 30, 15],
            [10, 16, 30, 24],
        ]);
        let before = image.clone();
        darken(&mut image, 0, SCALE);
        assert_eq!(image.rgba, before.rgba);
    }

    #[test]
    fn a_picture_of_nothing_is_left_alone() {
        let mut image = Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        darken(&mut image, 8, 40.0);
        let mut image = vehicle(&[[0, 0, 80, 80]]);
        darken(&mut image, 8, 40.0);
        assert!(image.rgba.iter().all(|byte| *byte == 0));
    }
}
