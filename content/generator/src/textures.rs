// SPDX-License-Identifier: MPL-2.0
//! The textures of the scenery, and the `.mat` files which name them.

use crate::image::{Image, Rgba, shade, solid};
use crate::math::{Dice, cos, sin};
use crate::mesh::Paint;
use crate::palette::{COLOURS, cell, piece};

/// The side of a palette in pixels.
const SIDE: usize = 256;

/// A texture and what it looks like in winter, if that differs.
pub struct Texture {
    /// Its path without the ending, below `textures/testowo/`.
    pub name: &'static str,
    pub summer: Image,
    pub winter: Option<Image>,
}

/// The material for a texture. Paths are given from `textures/` or from the root of the game.
pub fn material(path: &str, winter: bool) -> String {
    if winter {
        format!("texture1: {path}\nwinter:\n{{\n  texture1: {path}_zima\n}}\n")
    } else {
        format!("texture1: {path}\n")
    }
}

/// A texture whose upper left quarter are the cells of a palette. The rest has the colour of the last cell.
pub fn palette(colours: &[[u8; 3]; 48]) -> Image {
    let mut out = Image::new(SIDE, SIDE, solid(colours[47]));
    let cell = SIDE as i64 / 16;
    for (i, c) in colours.iter().enumerate() {
        let (x, y) = ((i % 8) as i64 * cell, (i / 8) as i64 * cell);
        out.rect(x, y, cell, cell, solid(*c));
    }
    out
}

/// Pieces of the picture `przedmioty`, which most objects of the scenery wear.
pub mod things {
    use super::{Paint, SIDE, piece};

    const fn size() -> (f64, f64) {
        (SIDE as f64, SIDE as f64)
    }

    /// Red and white stripes, along a barrier.
    pub fn barrier() -> Paint {
        piece(size(), [129.0, 1.0, 255.0, 15.0])
    }

    /// Slanted yellow and black stripes.
    pub fn danger() -> Paint {
        piece(size(), [129.0, 17.0, 255.0, 31.0])
    }

    /// A window with its frame and curtains.
    pub fn window() -> Paint {
        piece(size(), [128.0, 32.0, 176.0, 96.0])
    }

    /// The door of a house.
    pub fn door() -> Paint {
        piece(size(), [176.0, 32.0, 216.0, 112.0])
    }

    /// A glazed door, for the station.
    pub fn glass_door() -> Paint {
        piece(size(), [216.0, 32.0, 256.0, 112.0])
    }

    /// The face of a clock.
    pub fn clock() -> Paint {
        piece(size(), [0.0, 128.0, 64.0, 192.0])
    }

    /// A steel cabinet with louvres.
    pub fn cabinet() -> Paint {
        piece(size(), [64.0, 128.0, 128.0, 192.0])
    }

    /// The gate of a shed.
    pub fn gate() -> Paint {
        piece(size(), [128.0, 128.0, 192.0, 192.0])
    }
}

fn things_picture() -> Image {
    let mut p = palette(&COLOURS);
    let (glass, side) = (i64::from(cell::GLASS), p.width as i64 / 16);
    p.rect(glass % 8 * side, glass / 8 * side, side, side, [44, 54, 64, 90]);
    let (red, white, black, yellow) = (
        solid([196, 32, 28]),
        solid([240, 240, 236]),
        solid([26, 26, 28]),
        solid([240, 192, 30]),
    );
    for x in 0..128 {
        p.rect(128 + x, 0, 1, 16, if x / 16 % 2 == 0 { red } else { white });
        for y in 0..16 {
            let c = if (x + y) / 8 % 2 == 0 { yellow } else { black };
            p.set(128 + x, 16 + y, c);
        }
    }
    // the window
    let frame = solid([238, 236, 228]);
    p.rect(128, 32, 48, 64, solid([52, 66, 80]));
    for i in 0..10 {
        // the sky in the panes
        p.rect(132 + i * 2, 36 + i * 4, 40 - i * 4, 2, solid([84, 104, 122]));
    }
    p.rect(132, 36, 8, 56, solid([214, 208, 190]));
    p.rect(164, 36, 8, 56, solid([214, 208, 190]));
    p.frame([128, 32, 48, 64], 4, frame);
    p.rect(150, 32, 4, 64, frame);
    p.rect(128, 52, 48, 3, frame);
    // the doors
    let wood = [104, 64, 38];
    p.rect(176, 32, 40, 80, solid(wood));
    p.frame([176, 32, 40, 80], 3, solid(shade(wood, -0.3)));
    for y in [38, 74] {
        p.rect(183, y, 26, 30, solid(shade(wood, 0.18)));
        p.frame([183, y, 26, 30], 2, solid(shade(wood, -0.2)));
    }
    p.rect(208, 70, 4, 3, yellow);
    let green = [40, 84, 66];
    p.rect(216, 32, 40, 80, solid(green));
    p.rect(221, 38, 13, 44, solid([70, 92, 108]));
    p.rect(238, 38, 13, 44, solid([70, 92, 108]));
    p.rect(235, 32, 2, 80, solid(shade(green, -0.4)));
    p.rect(230, 88, 3, 8, yellow);
    p.rect(239, 88, 3, 8, yellow);
    // the clock, without hands
    p.rect(0, 128, 64, 64, solid([60, 62, 66]));
    p.disc(32, 160, 31, black);
    p.disc(32, 160, 28, white);
    for i in 0..12 {
        let a = f64::from(i) * std::f64::consts::PI / 6.0;
        let (x, y) = (32.0 + sin(a) * 24.0, 160.0 - cos(a) * 24.0);
        p.disc(
            x.round() as i64,
            y.round() as i64,
            if i % 3 == 0 { 2 } else { 1 },
            black,
        );
    }
    // the cabinet
    let steel = [156, 162, 160];
    p.rect(64, 128, 64, 64, solid(steel));
    p.frame([64, 128, 64, 64], 2, solid(shade(steel, -0.35)));
    p.rect(95, 128, 2, 64, solid(shade(steel, -0.35)));
    for y in 0..5 {
        p.rect(70, 136 + y * 4, 20, 2, solid(shade(steel, -0.5)));
        p.rect(102, 136 + y * 4, 20, 2, solid(shade(steel, -0.5)));
    }
    p.rect(90, 160, 3, 8, black);
    // the gate
    let gate = [92, 72, 54];
    p.rect(128, 128, 64, 64, solid(gate));
    for x in 0..8 {
        p.rect(128 + x * 8, 128, 1, 64, solid(shade(gate, -0.35)));
    }
    p.rect(159, 128, 2, 64, black);
    for y in [138, 180] {
        p.rect(128, y, 64, 3, solid(shade(gate, -0.45)));
    }
    p
}

/// A ground of one colour with spots.
fn ground(side: usize, colour: [u8; 3], seed: u64, share: f64, depth: f64) -> Image {
    let mut out = Image::new(side, side, solid(colour));
    out.speckle(&mut Dice::new(seed), share, depth);
    out
}

fn grass(colour: [u8; 3], blades: [u8; 3], seed: u64) -> Image {
    let mut out = ground(128, colour, seed, 0.35, 0.10);
    let mut dice = Dice::new(seed + 1);
    for _ in 0..620 {
        let (x, y) = (dice.below(128) as i64, dice.below(128) as i64);
        let c = solid(shade(blades, [-0.12, 0.0, 0.14][dice.below(3)]));
        for i in 0..2 + dice.below(3) as i64 {
            out.set_around(x + i / 3, y - i, c);
        }
    }
    out
}

fn pebbles(image: &mut Image, dice: &mut Dice, colour: [u8; 3], n: usize, place: impl Fn(i64, i64) -> bool) {
    for _ in 0..n {
        let (x, y) = (dice.below(image.width) as i64, dice.below(image.height) as i64);
        if !place(x, y) {
            continue;
        }
        let light = [-0.22, -0.1, 0.05, 0.18][dice.below(4)];
        let c = solid(shade(colour, light));
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            image.set_around(x + i, y + j, c);
        }
        image.set_around(x + 1, y + 2, solid(shade(colour, light - 0.3)));
    }
}

/// Ballast 4.8 m wide and 2.4 m long, with four sleepers or, for turnouts, without them.
fn ballast(sleepers: bool, snow: bool) -> Image {
    let stone = if snow { [196, 198, 204] } else { [132, 124, 116] };
    let mut out = Image::new(256, 128, solid(stone));
    let mut dice = Dice::new(31);
    pebbles(&mut out, &mut dice, stone, 5200, |_, _| true);
    if sleepers {
        let concrete = [168, 164, 156];
        let half = (1.25 / 4.8 * 256.0) as i64;
        for i in 0..4 {
            let y = 4 + i * 32;
            out.rect(128 - half, y, 2 * half, 14, solid(concrete));
            out.rect(128 - half, y + 13, 2 * half, 1, solid(shade(concrete, -0.4)));
            for side in [-1, 1] {
                // where the rails are fastened
                let x = 128 + side * (0.75 / 4.8 * 256.0) as i64;
                out.rect(x - 8, y + 3, 16, 8, solid(shade(concrete, -0.35)));
            }
        }
    }
    out
}

fn rail() -> Image {
    let rust = [104, 66, 46];
    let mut out = ground(64, rust, 5, 0.3, 0.14);
    for x in 0..64_i64 {
        let u = x as f64 / 64.0;
        if (0.40..0.60).contains(&u) {
            let shine = if (0.44..0.56).contains(&u) {
                [198, 202, 208]
            } else {
                [146, 144, 142]
            };
            out.rect(x, 0, 1, 64, solid(shine));
        }
    }
    out
}

/// Blocks of stone or bricks in rows, each row half a block further.
fn masonry(colour: [u8; 3], joint: [u8; 3], (w, h): (i64, i64), seed: u64) -> Image {
    let mut out = Image::new(128, 128, solid(joint));
    let mut dice = Dice::new(seed);
    for (row, y) in (0..128).step_by(h as usize).enumerate() {
        for x in (0..128).step_by(w as usize) {
            let c = solid(shade(colour, [-0.14, -0.05, 0.03, 0.10][dice.below(4)]));
            let left = x + if row % 2 == 0 { 0 } else { w / 2 };
            for j in 0..h - 1 {
                for i in 0..w - 1 {
                    out.set_around(left + i, y + j, c);
                }
            }
        }
    }
    out
}

fn roof_tiles(snow: bool) -> Image {
    let tile = if snow { [226, 230, 236] } else { [150, 66, 44] };
    let mut out = Image::new(64, 64, solid(tile));
    for y in 0..64_i64 {
        for x in 0..64_i64 {
            let light = match (x % 8, y % 16) {
                (_, 0 | 1) => -0.35,
                (0, _) => -0.25,
                (3 | 4, _) => 0.12,
                _ => 0.0,
            };
            out.set(x, y, solid(shade(tile, if snow { light * 0.4 } else { light })));
        }
    }
    out
}

fn asphalt() -> Image {
    let mut out = ground(128, [78, 80, 84], 41, 0.4, 0.10);
    // the road is 5.5 m wide and the picture 6 m
    for x in [9, 118] {
        for y in 0..128 {
            if y % 32 < 20 {
                out.rect(x, y, 2, 1, solid([206, 206, 200]));
            }
        }
    }
    out
}

/// Slabs of a platform, 0.5 m each.
fn slabs() -> Image {
    let slab = [164, 162, 156];
    let mut out = ground(128, slab, 51, 0.3, 0.05);
    for i in 0..4 {
        out.rect(i * 32, 0, 1, 128, solid(shade(slab, -0.3)));
        out.rect(0, i * 32, 128, 1, solid(shade(slab, -0.3)));
    }
    out
}

const NOTHING: Rgba = [70, 90, 50, 0];

/// A tree with leaves: a trunk, and a crown of many small clumps.
fn leafy(leaves: Option<[u8; 3]>, seed: u64) -> Image {
    let clear = leaves.map_or([90, 80, 70, 0], |[r, g, b]| [r, g, b, 0]);
    let mut out = Image::new(128, 128, clear);
    let mut dice = Dice::new(seed);
    let bark = [92, 74, 56];
    out.rect(61, 74, 6, 54, solid(bark));
    out.rect(65, 74, 2, 54, solid(shade(bark, -0.3)));
    for i in 0..26 {
        // branches, which show in winter
        let from = 100 - i * 2;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let length = 18.0 + dice.range(0.0, 22.0);
        for k in 0..length as i64 {
            let x = 64 + (side * k as f64 * 0.8) as i64;
            out.rect(
                x,
                from - k,
                if k < 12 { 2 } else { 1 },
                1,
                solid(shade(bark, -0.1)),
            );
        }
    }
    let Some(leaves) = leaves else {
        return out;
    };
    for _ in 0..620 {
        let a = dice.range(0.0, std::f64::consts::TAU);
        let r = dice.unit().sqrt();
        let (x, y) = (64.0 + sin(a) * r * 52.0, 50.0 - cos(a) * r * 44.0);
        // lighter where the sun is
        let light = (50.0 - y) / 44.0 * 0.22 + dice.range(-0.16, 0.12);
        out.disc(
            x as i64,
            y as i64,
            3 + dice.below(3) as i64,
            solid(shade(leaves, light)),
        );
    }
    out
}

/// A spruce.
fn spruce(needles: [u8; 3], snow: bool) -> Image {
    let [r, g, b] = needles;
    let mut out = Image::new(64, 128, [r, g, b, 0]);
    let mut dice = Dice::new(77);
    out.rect(30, 108, 4, 20, solid([84, 62, 44]));
    for tier in 0..12_i64 {
        let top = 2 + tier * 9;
        let wide = 5.0 + tier as f64 * 2.3;
        for y in 0..16_i64 {
            let half = (wide * (y as f64 + 2.0) / 17.0) as i64 + dice.below(3) as i64;
            let c = if snow && y < 5 {
                [226, 232, 238]
            } else {
                shade(needles, 0.16 - y as f64 * 0.028)
            };
            out.rect(32 - half, top + y, 2 * half, 1, solid(c));
        }
    }
    out
}

fn bush(leaves: [u8; 3]) -> Image {
    let [r, g, b] = leaves;
    let mut out = Image::new(64, 64, [r, g, b, 0]);
    let mut dice = Dice::new(88);
    for _ in 0..260 {
        let a = dice.range(0.0, std::f64::consts::PI);
        let far = dice.unit().sqrt() * 25.0;
        let (x, y) = (32.0 + cos(a) * far, 60.0 - sin(a) * far * 1.7);
        let c = solid(shade(leaves, dice.range(-0.2, 0.2) + (40.0 - y) / 160.0));
        out.disc(x as i64, y as i64, 2 + dice.below(2) as i64, c);
    }
    out
}

fn wire_fence() -> Image {
    let mut out = Image::new(64, 64, NOTHING);
    let wire = solid([104, 116, 108]);
    for i in 0..64 {
        for k in (0..64).step_by(16) {
            for t in 0..2 {
                out.set_around(i + k + t, i, wire);
                out.set_around(k - i + t, i, wire);
            }
        }
    }
    out.rect(0, 0, 64, 3, wire);
    out
}

/// All textures of the scenery.
pub fn all() -> Vec<Texture> {
    let one = |name, summer| Texture {
        name,
        summer,
        winter: None,
    };
    let two = |name, summer, winter| Texture {
        name,
        summer,
        winter: Some(winter),
    };
    let snow = || ground(64, [226, 230, 236], 9, 0.2, 0.03);
    vec![
        one("przedmioty", things_picture()),
        one("znaki", crate::signs::picture()),
        two("trawa", grass([92, 116, 58], [112, 140, 66], 1), snow()),
        two(
            "zwir",
            ground(64, [126, 118, 108], 3, 0.7, 0.18),
            ground(64, [206, 208, 212], 3, 0.5, 0.08),
        ),
        two("podsypka", ballast(true, false), ballast(true, true)),
        two("podsypka_zwr", ballast(false, false), ballast(false, true)),
        one("szyna", rail()),
        one("asfalt", asphalt()),
        two("pobocze", grass([112, 110, 78], [126, 130, 80], 6), snow()),
        one("kamien", masonry([140, 134, 124], [96, 92, 86], (32, 16), 11)),
        one("cegla", masonry([164, 84, 62], [190, 178, 164], (16, 8), 12)),
        one("beton", ground(64, [158, 156, 150], 13, 0.35, 0.05)),
        one("plyty", slabs()),
        two("dachowka", roof_tiles(false), roof_tiles(true)),
        two("lipa", leafy(Some([82, 122, 48]), 61), leafy(None, 61)),
        two("brzoza", leafy(Some([128, 148, 62]), 62), leafy(None, 62)),
        two("swierk", spruce([42, 84, 54], false), spruce([42, 84, 54], true)),
        two("krzak", bush([74, 110, 50]), bush([150, 142, 130])),
        one("siatka", wire_fence()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_have_their_colours() {
        let p = palette(&COLOURS);
        // the middle of the cell 10, in the second row
        assert_eq!(p.get(2 * 16 + 8, 16 + 8), solid(COLOURS[10]));
        assert_eq!(p.get(7 * 16 + 8, 5 * 16 + 8), solid(COLOURS[47]));
    }

    #[test]
    fn sides_are_powers_of_two() {
        for t in all() {
            for i in [Some(&t.summer), t.winter.as_ref()].into_iter().flatten() {
                assert!(
                    i.width.is_power_of_two() && i.height.is_power_of_two(),
                    "{}",
                    t.name
                );
            }
        }
    }

    #[test]
    fn trees_have_holes() {
        for t in all() {
            let clear = t.summer.pixels.iter().any(|p| p[3] == 0);
            assert_eq!(
                clear,
                matches!(t.name, "lipa" | "brzoza" | "swierk" | "krzak" | "siatka"),
                "{}",
                t.name
            );
        }
    }

    #[test]
    fn shelter_glass_is_translucent() {
        let things = things_picture();
        let (glass, side) = (usize::from(cell::GLASS), things.width / 16);
        assert_eq!(
            things.get(glass % 8 * side + side / 2, glass / 8 * side + side / 2)[3],
            90
        );
    }
}
