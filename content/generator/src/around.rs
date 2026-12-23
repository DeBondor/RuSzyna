// SPDX-License-Identifier: MPL-2.0
//! Models of what stands around the line: trees, fences, cars.

use crate::math::{cos, rad, sin, v};
use crate::mesh::{Model, Paint, Part};
use crate::palette::{cell, paint};
use crate::trackside::THINGS;

/// A tree of crossed pictures, `tall` metres high.
pub fn tree(texture: &str, tall: f64, wide: f64) -> Model {
    let mut p = Part::new("drzewo", texture);
    for i in 0..3 {
        let a = rad(60.0 * f64::from(i));
        let d = v(cos(a), sin(a), 0.0) * (wide * 0.5);
        let up = v(0.0, 0.0, tall);
        let low = v(0.0, 0.0, -0.1);
        p.sheet(
            [low - d, low + d, d + up, up - d],
            Paint::Piece([0.0, 0.0, 1.0, 1.0]),
        );
    }
    Model::new(vec![p.within(1200.0)])
}

/// A panel of a wire fence, 5 m long, from `x` = 0 to the right.
pub fn fence() -> Model {
    let mut p = Part::new("slupek", THINGS);
    p.bar(
        v(0.0, 0.0, -0.6),
        v(0.0, 0.0, 1.55),
        (0.035, 0.035),
        6,
        paint(cell::GREEN),
    );
    let mut net = Part::new("siatka", "testowo/siatka");
    net.sheet(
        [
            v(0.0, 0.0, 0.0),
            v(5.0, 0.0, 0.0),
            v(5.0, 0.0, 1.5),
            v(0.0, 0.0, 1.5),
        ],
        Paint::Piece([0.0, 0.0, 10.0, 3.0]),
    );
    Model::new(vec![p.within(500.0), net.within(400.0)])
}

/// A small car, to stand by the road. Of no make.
pub fn car(body: u8) -> Model {
    let mut p = Part::new("auto", THINGS);
    p.block(v(-0.85, -2.0, 0.35), v(0.85, 2.0, 0.85), paint(body));
    let roof = [
        v(-0.72, -1.55, 0.85),
        v(0.72, -1.55, 0.85),
        v(0.72, 0.95, 0.85),
        v(-0.72, 0.95, 0.85),
    ];
    let top = [
        v(-0.6, -1.1, 1.42),
        v(0.6, -1.1, 1.42),
        v(0.6, 0.35, 1.42),
        v(-0.6, 0.35, 1.42),
    ];
    for i in 0..4 {
        let j = (i + 1) % 4;
        p.quad([roof[i], roof[j], top[j], top[i]], paint(cell::WINDOW_DARK));
    }
    p.quad(top, paint(body));
    for (x, y) in [(-0.85, -1.25), (0.65, -1.25), (-0.85, 1.25), (0.65, 1.25)] {
        p.bar(
            v(x, y, 0.31),
            v(x + 0.2, y, 0.31),
            (0.31, 0.31),
            10,
            paint(cell::RUBBER),
        );
    }
    for x in [-0.6, 0.6] {
        p.block(
            v(x - 0.15, 2.0, 0.58),
            v(x + 0.15, 2.02, 0.72),
            paint(cell::WHITE),
        );
        p.block(
            v(x - 0.15, -2.02, 0.58),
            v(x + 0.15, -2.0, 0.72),
            paint(cell::RED),
        );
    }
    Model::new(vec![p.within(600.0)])
}
