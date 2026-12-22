// SPDX-License-Identifier: MPL-2.0
//! The freight wagons: the open TWE-1 and the covered TWK-1, both on two axles.

use super::running::{Ends, both_ends, ends, part, two_axles};
use super::skins;
use crate::image::{Image, shade, solid};
use crate::math::{Dice, v};
use crate::mesh::{Model, Paint, Part, Wall};
use crate::palette::{cell, paint};

/// Half of the length over the buffers, half of the body, half of the width.
pub const HALF: f64 = 5.2;
const BODY: f64 = 4.55;
const WIDE: f64 = 1.40;
/// The floor over the rail head.
const FLOOR: f64 = 1.24;
/// The distance between the axles.
pub const BASE: f64 = 5.4;
const RADIUS: f64 = 0.46;
/// The walls of the open wagon, and those of the covered one.
const LOW: f64 = 2.75;
const HIGH: f64 = 3.25;

/// The frame with the wheels, brakes and buffers.
fn frame() -> Vec<Part> {
    let mut p = part("ostoja");
    let grey = paint(cell::UNDERFRAME);
    for x in [-1.0, 1.0] {
        p.block(
            v(x - 0.07, -BODY, FLOOR - 0.30),
            v(x + 0.07, BODY, FLOOR - 0.04),
            grey,
        );
    }
    for y in [-3.4, -1.1, 1.1, 3.4] {
        p.block(
            v(-1.3, y - 0.06, FLOOR - 0.24),
            v(1.3, y + 0.06, FLOOR - 0.04),
            grey,
        );
    }
    for y in [-BODY, BODY - 0.1] {
        p.block(v(-1.38, y, FLOOR - 0.38), v(1.38, y + 0.1, FLOOR), grey);
    }
    // the air tank and the rods of the brake
    p.bar(
        v(0.45, -0.9, 0.72),
        v(0.45, 0.3, 0.72),
        (0.17, 0.17),
        10,
        paint(cell::DARK_GREY),
    );
    p.bar(
        v(-0.2, -2.3, 0.70),
        v(-0.2, 2.3, 0.70),
        (0.02, 0.02),
        5,
        paint(cell::STEEL),
    );
    for side in [-1.0, 1.0] {
        // steps for the shunter
        for y in [-BODY + 0.35, BODY - 0.35] {
            p.block(
                v(side * 1.25 - 0.12, y - 0.18, 0.48),
                v(side * 1.25 + 0.12, y + 0.18, 0.51),
                paint(cell::STEEL),
            );
            p.block(
                v(side * 1.25 - 0.02, y - 0.17, 0.5),
                v(side * 1.25 + 0.02, y - 0.14, FLOOR - 0.1),
                grey,
            );
            p.block(
                v(side * 1.25 - 0.02, y + 0.14, 0.5),
                v(side * 1.25 + 0.02, y + 0.17, FLOOR - 0.1),
                grey,
            );
        }
    }
    let mut out = two_axles(&mut p, BASE, RADIUS, FLOOR);
    out.insert(0, p);
    out.extend(ends(&Ends {
        half: HALF,
        beam: BODY + 0.01,
        cables: false,
        lamps: (1.45, 1.05),
    }));
    out
}

fn names(p: &mut Part, x: f64, y: f64, z: f64) {
    for sign in [1.0, -1.0] {
        let mut show = |y: f64, z: f64, wide: f64, high: f64, picture: Paint| {
            let (x, y, half) = (sign * x, sign * y, wide * 0.5 * sign);
            p.quad(
                [
                    v(x, y - half, z),
                    v(x, y + half, z),
                    v(x, y + half, z + high),
                    v(x, y - half, z + high),
                ],
                picture,
            );
        };
        show(y, z, 1.3, 0.31, skins::name());
        show(y, z - 0.18, 1.0, 0.12, skins::note());
    }
}

/// The open wagon.
pub fn open() -> Model {
    let mut p = part("skrzynia");
    let thick = 0.05;
    let board = skins::boards();
    // the floor and the walls from both sides
    p.block(
        v(-WIDE, -BODY, FLOOR - 0.04),
        v(WIDE, BODY, FLOOR),
        paint(cell::WOOD),
    );
    let mut half = part("");
    // the picture of the boards is four times as long as it is high, so a wall needs several
    let n = 4;
    for i in 0..n {
        let step = 2.0 * BODY / f64::from(n);
        let (a, b) = (-BODY + step * f64::from(i), -BODY + step * f64::from(i + 1));
        half.quad(
            [
                v(WIDE, a, FLOOR),
                v(WIDE, b, FLOOR),
                v(WIDE, b, LOW),
                v(WIDE, a, LOW),
            ],
            board,
        );
        let x = WIDE - thick;
        half.quad(
            [v(x, b, FLOOR), v(x, a, FLOOR), v(x, a, LOW), v(x, b, LOW)],
            board,
        );
    }
    half.quad(
        [
            v(WIDE, BODY, FLOOR),
            v(-WIDE, BODY, FLOOR),
            v(-WIDE, BODY, LOW),
            v(WIDE, BODY, LOW),
        ],
        board,
    );
    let y = BODY - thick;
    half.quad(
        [
            v(-WIDE, y, FLOOR),
            v(WIDE, y, FLOOR),
            v(WIDE, y, LOW),
            v(-WIDE, y, LOW),
        ],
        board,
    );
    // the rail on top and the posts
    let rim = paint(cell::BODY_LOW);
    half.block(
        v(WIDE - 0.08, -BODY - 0.03, LOW),
        v(WIDE + 0.04, BODY + 0.03, LOW + 0.07),
        rim,
    );
    half.block(v(-WIDE, BODY - 0.08, LOW), v(WIDE, BODY + 0.04, LOW + 0.07), rim);
    for i in 0..7 {
        let y = -BODY + 0.05 + (2.0 * BODY - 0.1) / 6.0 * f64::from(i);
        half.block(v(WIDE, y - 0.05, FLOOR - 0.1), v(WIDE + 0.06, y + 0.05, LOW), rim);
    }
    for x in [-0.7, 0.7] {
        half.block(v(x - 0.05, BODY, FLOOR), v(x + 0.05, BODY + 0.05, LOW), rim);
    }
    both_ends(&mut half);
    p.triangles.extend(half.triangles);
    // a plate for the name between two posts
    p.block(
        v(-WIDE - 0.065, -0.72, 1.62),
        v(-WIDE, 0.72, 2.12),
        paint(cell::BODY),
    );
    p.block(
        v(WIDE, -0.72, 1.62),
        v(WIDE + 0.065, 0.72, 2.12),
        paint(cell::BODY),
    );
    names(&mut p, WIDE + 0.07, 0.0, 1.80);
    let mut parts = frame();
    parts.push(p);
    Model::new(parts)
}

/// The texture of the coal.
pub const COAL: &str = "wegiel";

/// Lumps which shine a little.
pub fn coal_picture() -> Image {
    let mut p = Image::new(64, 64, solid([34, 34, 38]));
    let mut dice = Dice::new(31);
    p.speckle(&mut dice, 0.6, 0.35);
    for _ in 0..70 {
        let (x, y) = (dice.below(64) as i64, dice.below(64) as i64);
        let colour = solid(shade([58, 58, 66], dice.range(-0.4, 0.4)));
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1), (2, 1), (1, 2)] {
            p.set_around(x + dx, y + dy, colour);
        }
    }
    p
}

/// The load of the open wagon: coal in two heaps.
pub fn coal() -> Model {
    let mut p = Part::new("wegiel", COAL);
    let mut dice = Dice::new(8);
    let (nx, ny) = (6, 18);
    let (wide, long) = (WIDE - 0.05, BODY - 0.05);
    let mut heights = Vec::new();
    for j in 0..=ny {
        for i in 0..=nx {
            let (x, y) = (
                f64::from(i) / f64::from(nx) * 2.0 - 1.0,
                f64::from(j) / f64::from(ny) * 2.0 - 1.0,
            );
            // two heaps, lower at the walls
            let heap = 1.0 - (y.abs() * 2.0 - 1.0).powi(2);
            let z = 2.05 + (1.0 - x * x) * (0.25 + 0.55 * heap) + dice.range(-0.05, 0.05);
            heights.push(v(x * wide, y * long, z));
        }
    }
    let at = |i: i32, j: i32| heights[(j * (nx + 1) + i) as usize];
    for j in 0..ny {
        for i in 0..nx {
            p.quad(
                [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)],
                Paint::Tile(1.4),
            );
        }
    }
    Model::new(vec![p])
}

/// The covered wagon. Its doors are shut.
pub fn covered() -> Model {
    let mut p = part("pudlo");
    let mut half = part("");
    let board = skins::boards();
    let rim = paint(cell::BODY_LOW);
    // the wall beside the door, twice, and the end
    let door = 0.95;
    for (a, b) in [(-BODY, -door), (door, BODY)] {
        let middle = (a + b) * 0.5;
        for (a, b) in [(a, middle), (middle, b)] {
            half.quad(
                [
                    v(WIDE, a, FLOOR),
                    v(WIDE, b, FLOOR),
                    v(WIDE, b, HIGH),
                    v(WIDE, a, HIGH),
                ],
                board,
            );
        }
    }
    half.quad(
        [
            v(WIDE, BODY, FLOOR),
            v(-WIDE, BODY, FLOOR),
            v(-WIDE, BODY, HIGH),
            v(WIDE, BODY, HIGH),
        ],
        board,
    );
    // the door stands out of the wall and hangs on a rail
    let x = WIDE + 0.05;
    half.sides(
        v(WIDE - 0.02, -door - 0.03, FLOOR),
        v(x, door + 0.03, HIGH - 0.1),
        "rbftd",
        paint(cell::DOOR),
    );
    for y in [-door, -0.02, door - 0.04] {
        half.block(v(x, y, FLOOR), v(x + 0.02, y + 0.06, HIGH - 0.1), rim);
    }
    half.block(
        v(WIDE, -door - 0.1, HIGH - 0.12),
        v(x + 0.05, BODY - 0.5, HIGH - 0.05),
        paint(cell::STEEL),
    );
    half.block(
        v(x, -door + 0.12, 2.1),
        v(x + 0.04, -door + 0.4, 2.14),
        paint(cell::STEEL),
    );
    half.bar(
        v(x + 0.03, 0.2, 2.0),
        v(x + 0.03, 0.6, 2.35),
        (0.012, 0.012),
        5,
        paint(cell::STEEL),
    );
    for y in [-BODY + 0.05, -2.75, 2.75, BODY - 0.05] {
        half.block(
            v(WIDE, y - 0.05, FLOOR - 0.1),
            v(WIDE + 0.05, y + 0.05, HIGH),
            rim,
        );
    }
    // openings for air under the roof
    for y in [-3.6, -1.9, 1.9, 3.6] {
        half.quad(
            [
                v(WIDE + 0.004, y - 0.35, 2.85),
                v(WIDE + 0.004, y + 0.35, 2.85),
                v(WIDE + 0.004, y + 0.35, 3.1),
                v(WIDE + 0.004, y - 0.35, 3.1),
            ],
            skins::grille(),
        );
    }
    for x in [-0.7, 0.7] {
        half.block(v(x - 0.05, BODY, FLOOR), v(x + 0.05, BODY + 0.05, HIGH), rim);
    }
    // half of the arched roof
    let profile = [
        (WIDE + 0.06, HIGH - 0.02),
        (1.2, HIGH + 0.28),
        (0.65, HIGH + 0.50),
        (0.0, HIGH + 0.57),
    ];
    let e = BODY + 0.08;
    for w in profile.windows(2) {
        let at = |k: usize, y: f64| v(w[k].0, y, w[k].1);
        half.quad([at(0, -e), at(0, e), at(1, e), at(1, -e)], paint(cell::ROOF));
        half.tri([at(1, e), at(0, e), v(0.0, e, HIGH - 0.02)], paint(cell::BODY));
        half.tri([at(0, -e), at(1, -e), v(0.0, -e, HIGH - 0.02)], paint(cell::BODY));
    }
    // the edge of the roof from below, and the boards one walks on
    half.quad(
        [
            v(WIDE, -e, HIGH - 0.02),
            v(WIDE, e, HIGH - 0.02),
            v(WIDE + 0.06, e, HIGH - 0.02),
            v(WIDE + 0.06, -e, HIGH - 0.02),
        ],
        paint(cell::DARK_GREY),
    );
    both_ends(&mut half);
    p.wall(&Wall {
        corner: v(-WIDE, BODY, FLOOR - 0.04),
        across: v(2.0 * WIDE, 0.0, 0.0),
        up: v(0.0, -2.0 * BODY, 0.0),
        openings: &[],
        bands: &[(0.0, paint(cell::UNDERFRAME))],
        reveal: 0.0,
        frame: rim,
    });
    p.triangles.extend(half.triangles);
    names(&mut p, WIDE + 0.056, -2.75, 1.95);
    let mut parts = frame();
    parts.push(p);
    Model::new(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::running::extent;

    #[test]
    fn they_fit_the_gauge_and_their_length() {
        for m in [open(), covered()] {
            let e = extent(&m);
            assert!((e.y - HALF).abs() < 0.03 && e.x < 1.6 && e.z < 4.3, "{e:?}");
        }
    }

    #[test]
    fn the_coal_stays_in_the_wagon() {
        let e = extent(&coal());
        assert!(e.x < WIDE && e.y < BODY && e.z < 3.0, "{e:?}");
    }
}
