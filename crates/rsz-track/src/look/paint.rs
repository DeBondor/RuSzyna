// SPDX-License-Identifier: MPL-2.0
//! The pictures of the surfaces, painted in code.

use super::Surface;

/// A picture of a surface and one of how it shines, as large.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Texels, both of whole powers of two.
    pub width: u32,
    /// Texels.
    pub height: u32,
    /// Red, green, blue and opacity of each texel, the first row at `v` 0. sRGB.
    pub colour: Vec<u8>,
    /// How strongly it shines, how smooth it is and how much of a metal it is; the fourth is 255.
    pub gloss: Vec<u8>,
}

/// A value between 0 and 1 for a place.
fn random(x: u32, y: u32, seed: u32) -> f32 {
    let mut state =
        x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    state = (state ^ (state >> 15)).wrapping_mul(0x2c1b_3c6d);
    state = (state ^ (state >> 12)).wrapping_mul(0x297a_2d39);
    (state >> 16) as f32 / 65_535.0
}

/// Smooth spots which go on past the edges of the picture. `cells`: how many across and up.
fn spots(u: f32, v: f32, cells: [u32; 2], seed: u32) -> f32 {
    let (x, y) = (u * cells[0] as f32, v * cells[1] as f32);
    let (fx, fy) = (x.fract(), y.fract());
    let at = |dx: u32, dy: u32| random((x as u32 + dx) % cells[0], (y as u32 + dy) % cells[1], seed);
    let soft = |t: f32| t * t * (3.0 - 2.0 * t);
    let low = at(0, 0) + (at(1, 0) - at(0, 0)) * soft(fx);
    let high = at(0, 1) + (at(1, 1) - at(0, 1)) * soft(fx);
    low + (high - low) * soft(fy)
}

fn between(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// A colour and how it shines at a place of the picture.
type Look = ([f32; 3], [f32; 3]);

fn steel(u: f32, v: f32) -> Look {
    let grain = spots(u, v, [32, 32], 1) * 0.6 + spots(u, v, [8, 8], 2) * 0.4;
    // rust, dark steel with a skin of brown dust, and what the wheels polish
    let rust = between([84.0, 56.0, 40.0], [124.0, 88.0, 64.0], grain);
    let dark = between([58.0, 47.0, 41.0], [84.0, 70.0, 60.0], grain);
    let bright = between(
        [172.0, 173.0, 177.0],
        [205.0, 206.0, 209.0],
        spots(u, v, [64, 2], 3),
    );
    if u < 0.5 {
        (between(rust, dark, u * 2.0), [0.12 + 0.1 * u, 0.2, 0.1])
    } else {
        let t = (u - 0.5) * 2.0;
        (
            between(dark, bright, t),
            [0.2 + 0.7 * t, 0.25 + 0.5 * t, 0.1 + 0.85 * t],
        )
    }
}

fn timber(u: f32, v: f32) -> Look {
    // the grain runs along, dark with tar, with cracks
    let grain = spots(u, v, [4, 64], 4) * 0.6 + spots(u, v, [16, 128], 5) * 0.4;
    let mut colour = between([48.0, 39.0, 32.0], [104.0, 90.0, 76.0], grain);
    let crack = spots(u, v, [3, 48], 6);
    if crack > 0.86 {
        colour = between(colour, [22.0, 18.0, 15.0], (crack - 0.86) * 12.0);
    }
    (colour, [0.08, 0.15, 0.0])
}

fn concrete(u: f32, v: f32) -> Look {
    let grain = spots(u, v, [64, 64], 7) * 0.5 + spots(u, v, [12, 12], 8) * 0.5;
    let mut colour = between([128.0, 124.0, 116.0], [172.0, 168.0, 158.0], grain);
    // brown dust of the brakes about the rails: at the seats, a fifth of the length from the ends
    let seat = (u - 0.21).abs().min((u - 0.79).abs());
    let dust = (1.0 - seat / 0.12).clamp(0.0, 1.0) * (0.35 + 0.4 * spots(u, v, [24, 24], 9));
    colour = between(colour, [104.0, 78.0, 58.0], dust);
    (colour, [0.1, 0.15, 0.0])
}

fn paint(u: f32, v: f32) -> Look {
    let wear = spots(u, v, [32, 16], 10);
    let red = (u * 2.0) as u32 == 0;
    let mut colour = if red {
        [178.0, 34.0, 30.0]
    } else {
        [226.0, 226.0, 220.0]
    };
    if wear > 0.88 {
        colour = between(colour, [96.0, 60.0, 40.0], (wear - 0.88) * 8.0);
    }
    (colour, [0.3, 0.4, 0.0])
}

impl Surface {
    /// Its pictures: `u` and `v` of the meshes go over them, and on past their edges. Rails and other steel go by `u` from rust over dark
    /// steel to bright steel, so that one never repeats across.
    pub fn picture(self) -> Picture {
        let (width, height, look): (u32, u32, fn(f32, f32) -> Look) = match self {
            Self::Steel => (128, 128, steel),
            Self::Timber => (256, 256, timber),
            Self::Concrete => (256, 256, concrete),
            Self::Paint => (128, 64, paint),
        };
        let mut picture = Picture {
            width,
            height,
            colour: Vec::with_capacity((4 * width * height) as usize),
            gloss: Vec::with_capacity((4 * width * height) as usize),
        };
        for y in 0..height {
            for x in 0..width {
                let (u, v) = ((x as f32 + 0.5) / width as f32, (y as f32 + 0.5) / height as f32);
                let (colour, gloss) = look(u, v);
                let speckle = 0.94 + 0.12 * random(x, y, 11);
                picture
                    .colour
                    .extend(colour.map(|c| (c * speckle).clamp(0.0, 255.0) as u8));
                picture.colour.push(255);
                picture
                    .gloss
                    .extend(gloss.map(|g| (g * 255.0).clamp(0.0, 255.0) as u8));
                picture.gloss.push(255);
            }
        }
        picture
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steel_goes_from_rust_to_bright() {
        let picture = Surface::Steel.picture();
        assert_eq!(picture.colour.len(), 128 * 128 * 4);
        assert_eq!(picture.gloss.len(), picture.colour.len());
        let mean = |x: usize, channel: usize| {
            (0..128)
                .map(|y| f32::from(picture.colour[(y * 128 + x) * 4 + channel]))
                .sum::<f32>()
                / 128.0
        };
        // red over blue where it is rusty, none where it is polished
        assert!(mean(2, 0) > 1.6 * mean(2, 2));
        assert!((mean(125, 0) - mean(125, 2)).abs() < 10.0 && mean(125, 1) > 150.0);
        assert!(mean(64, 1) < mean(2, 0) && mean(64, 1) < mean(125, 1));
    }
}
