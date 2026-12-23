// SPDX-License-Identifier: MPL-2.0
//! Small pictures for the invented game, drawn by a few rules: vehicles from the side and landscapes with a track.

/// A picture without compression, as `bmp` has it.
pub struct Canvas {
    width: usize,
    height: usize,
    points: Vec<u32>,
}

impl Canvas {
    /// One colour everywhere.
    pub fn new(width: usize, height: usize, colour: u32) -> Self {
        Self {
            width,
            height,
            points: vec![colour; width * height],
        }
    }

    /// Fills a rectangle, as far as it is inside.
    pub fn fill(&mut self, (left, top): (usize, usize), (width, height): (usize, usize), colour: u32) {
        for y in top..(top + height).min(self.height) {
            let row = y * self.width;
            let (from, to) = (row + left.min(self.width), row + (left + width).min(self.width));
            if let Some(points) = self.points.get_mut(from..to) {
                points.fill(colour);
            }
        }
    }

    /// The file: 24 bits a point, rows from the bottom to the top.
    pub fn bmp(&self) -> Vec<u8> {
        let row = (self.width * 3).next_multiple_of(4);
        let size = row * self.height;
        let mut file = Vec::with_capacity(54 + size);
        file.extend(b"BM");
        for number in [
            54 + size as u32,
            0,
            54,
            40,
            self.width as u32,
            self.height as u32,
            0x18_0001,
        ] {
            file.extend(number.to_le_bytes());
        }
        for number in [0, size as u32, 2835, 2835, 0, 0] {
            file.extend(number.to_le_bytes());
        }
        for line in self.points.chunks(self.width.max(1)).rev() {
            let begin = file.len();
            for point in line {
                let [blue, green, red, _] = point.to_le_bytes();
                file.extend([blue, green, red]);
            }
            file.resize(begin + row, 0);
        }
        file
    }
}

/// What a vehicle looks like from the side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A cab at each end, grilles between them.
    Engine,
    /// Windows all along.
    Coach,
    /// Walls without a roof.
    Open,
    /// Walls and a roof.
    Closed,
    /// A long round tank.
    Tank,
    /// Only a floor.
    Flat,
}

const SKY: u32 = 0xdf_e6ea;
const DARK: u32 = 0x2b_2e33;
const GLASS: u32 = 0x33_4a5c;

/// The colours of a livery: the walls and the stripe.
pub const LIVERIES: [(u32, u32); 6] = [
    (0x2f_6b4a, 0xe8_d9a0),
    (0x9c_2f2a, 0xf0_e2c4),
    (0x2f_4f86, 0xf2_c94c),
    (0xc7_7a2e, 0x4a_3527),
    (0x6d_6f73, 0xc9_3a32),
    (0x3c_7f8c, 0xf4_f1e6),
];

/// A vehicle from the side, 30 points high, as the pictures of the game are.
pub fn vehicle(shape: Shape, metres: f32, livery: usize) -> Vec<u8> {
    let width = (metres * 5.8) as usize;
    let mut canvas = Canvas::new(width, 30, SKY);
    let (wall, stripe) = LIVERIES[livery % LIVERIES.len()];
    let inner = width.saturating_sub(4);
    canvas.fill((2, 23), (inner, 2), DARK);
    match shape {
        Shape::Engine | Shape::Coach | Shape::Closed => {
            canvas.fill((4, 5), (inner - 4, 2), DARK);
            canvas.fill((2, 7), (inner, 16), wall);
        }
        Shape::Open => canvas.fill((2, 12), (inner, 11), wall),
        Shape::Tank => {
            canvas.fill((5, 8), (inner - 6, 13), wall);
            canvas.fill((3, 10), (inner - 2, 9), wall);
            canvas.fill((width / 2 - 3, 5), (6, 3), DARK);
        }
        Shape::Flat => canvas.fill((2, 20), (inner, 3), wall),
    }
    match shape {
        Shape::Engine => {
            canvas.fill((2, 18), (inner, 2), stripe);
            canvas.fill((5, 9), (7, 6), GLASS);
            canvas.fill((width - 12, 9), (7, 6), GLASS);
            for place in (18..width.saturating_sub(20)).step_by(9) {
                canvas.fill((place, 10), (6, 5), DARK);
            }
            canvas.fill((14, 2), (12, 1), DARK);
            canvas.fill((19, 3), (1, 2), DARK);
        }
        Shape::Coach => {
            canvas.fill((2, 17), (inner, 2), stripe);
            for place in (6..width.saturating_sub(9)).step_by(8) {
                canvas.fill((place, 10), (5, 5), GLASS);
            }
        }
        Shape::Open | Shape::Closed => {
            for place in (8..width.saturating_sub(4)).step_by(10) {
                canvas.fill((place, 12), (1, 11), DARK);
            }
        }
        Shape::Tank => canvas.fill((3, 14), (inner - 2, 2), stripe),
        Shape::Flat => {}
    }
    for place in [7, 16, width.saturating_sub(23), width.saturating_sub(14)] {
        canvas.fill((place, 24), (6, 5), DARK);
        canvas.fill((place + 2, 25), (2, 3), 0x8a_8f96);
    }
    canvas.bmp()
}

/// A landscape with hills, a forest and a track, others for each number.
pub fn landscape(number: usize) -> Vec<u8> {
    let (width, height) = (320, 180);
    let skies = [
        (0x8f_b3cc, 0xe6_dcc0),
        (0xe0_9a62, 0xf5_d79a),
        (0xa9_b7bd, 0xd5_d8d4),
        (0x6d_96bd, 0xcf_e0e8),
    ];
    let (high, low) = skies[number % skies.len()];
    let mut canvas = Canvas::new(width, height, high);
    let between = |part: usize| {
        let mix = |shift: u32| {
            let (one, other) = ((high >> shift) & 0xff, (low >> shift) & 0xff);
            ((one * (110 - part as u32) + other * part as u32) / 110) << shift
        };
        mix(16) | mix(8) | mix(0)
    };
    for y in 0..110 {
        canvas.fill((0, y), (width, 1), between(y));
    }
    let turn = number as f32 * 1.7;
    for x in 0..width {
        let at = x as f32;
        let hill = 88.0 + 14.0 * (at / 47.0 + turn).sin() + 6.0 * (at / 19.0 + turn * 2.0).sin();
        canvas.fill((x, hill as usize), (1, height), 0x7d_9198);
        let forest = 108.0 + 5.0 * (at / 31.0 - turn).sin() + 3.0 * (at / 5.0 + turn).sin();
        canvas.fill((x, forest as usize), (1, height), 0x3f_5b4c);
        let field = 124.0 + 2.0 * (at / 70.0 + turn).sin();
        canvas.fill((x, field as usize), (1, height), 0x9a_a36b);
    }
    // the track comes from the forest and grows wider
    for y in 124..height {
        let near = (y - 120) as f32;
        let middle = 160.0 + near * ((number % 5) as f32 - 2.0) * 0.35;
        let half = near * 0.62;
        let from = (middle - half).max(0.0) as usize;
        canvas.fill(
            (from, y),
            ((half * 2.0) as usize, 1),
            if y % 6 < 2 { 0x6b_5f52 } else { 0x9c_958a },
        );
        let rail = (near * 0.06) as usize + 1;
        for side in [-0.62, 0.62] {
            canvas.fill(
                ((middle + half * side).max(0.0) as usize, y),
                (rail, 1),
                0x3a_3b3e,
            );
        }
    }
    canvas.bmp()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_a_file_of_the_right_size() {
        let mut canvas = Canvas::new(3, 2, 0x01_0203);
        canvas.fill((2, 1), (9, 9), 0xff_0000);
        canvas.fill((9, 9), (9, 9), 0);
        let file = canvas.bmp();
        assert_eq!(file.len(), 54 + 2 * 12);
        assert_eq!(&file[..2], b"BM");
        // the lower row comes first, blue before red
        assert_eq!(&file[54..63], [3, 2, 1, 3, 2, 1, 0, 0, 0xff]);
        for shape in [
            Shape::Engine,
            Shape::Coach,
            Shape::Open,
            Shape::Closed,
            Shape::Tank,
            Shape::Flat,
        ] {
            assert!(vehicle(shape, 6.0, 9).len() > 54);
        }
        assert_eq!(landscape(3).len(), 54 + 320 * 3 * 180);
    }
}
