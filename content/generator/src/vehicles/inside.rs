// SPDX-License-Identifier: MPL-2.0
//! The insides of the coaches TWP-2: the entrances, the seats, the compartments and the ways to the next coach.

use super::coach::{
    BODY, CEILING, DOOR, DOOR_HALF, FLOOR, GANGWAY, INNER, PARTITION, PITCH, SIDE, STEP, WELL, WIDE,
    openings, windows,
};
use crate::image::{Image, shade, solid};
use crate::math::v;
use crate::mesh::{Model, Paint, Part, Wall};
use crate::palette::{COLOURS, cell, paint, piece};
use crate::textures::palette;

/// The texture of the inside.
pub const TEXTURE: &str = "twp2_wnetrze";

/// How the seats are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inside {
    /// Seats at both sides of an aisle.
    Open,
    /// Compartments with a corridor along the left side.
    Compartments,
}

fn own(name: &str) -> Part {
    Part::new(name, TEXTURE)
}

/// The inside of a coach.
pub fn interior(kind: Inside) -> Model {
    let mut parts = vec![lining()];
    let mut entrances = own("corridor0");
    entrance(&mut entrances);
    let mut other = own("");
    entrance(&mut other);
    // the entrance at the other end is the same half a turn around, but the corridor stays on its side
    partition(&mut entrances, kind, 1.0);
    partition(&mut entrances, kind, -1.0);
    other.half_turn();
    entrances.triangles.extend(other.triangles);
    parts.push(entrances);
    let mut seats = own("compartment0");
    match kind {
        Inside::Open => {
            for c in windows() {
                for &(l, r) in benches(kind) {
                    bay(&mut seats, c, l, r);
                    rack(&mut seats, c, if l < 0.0 { l } else { r }, l < 0.0);
                }
            }
            for c in windows().skip(1) {
                // a pole in the aisle at every second row
                if (c - PITCH * 0.5).abs() < 0.1 {
                    let foot = v(0.36, c - PITCH * 0.5, FLOOR);
                    seats.bar(
                        foot,
                        v(foot.x, foot.y, CEILING),
                        (0.017, 0.017),
                        6,
                        paint(cell::YELLOW),
                    );
                }
            }
        }
        Inside::Compartments => {
            for c in windows() {
                for &(l, r) in benches(kind) {
                    bay(&mut seats, c, l, r);
                }
                rack(&mut seats, c, INNER - 0.02, false);
            }
            compartments(&mut seats);
        }
    }
    parts.push(seats);
    Model::new(parts)
}

/// The walls, the ceiling and the floor from end to end.
fn lining() -> Part {
    let mut p = own("corridor1");
    let (bottom, top) = (SIDE.0, 3.20);
    let up = v(0.0, 0.0, top - bottom);
    let openings = openings();
    let bands = [(0.0, paint(cell::DARK_GREY)), (0.47, paint(cell::PANEL))];
    for (corner, across) in [
        (v(INNER, BODY, bottom), v(0.0, -2.0 * BODY, 0.0)),
        (v(-INNER, -BODY, bottom), v(0.0, 2.0 * BODY, 0.0)),
    ] {
        p.wall(&Wall {
            corner,
            across,
            up,
            openings: &openings,
            bands: &bands,
            reveal: 0.03,
            frame: paint(cell::LIGHT_GREY),
        });
    }
    let e = BODY - 0.02;
    let z = CEILING;
    p.quad(
        [v(-1.0, e, z), v(1.0, e, z), v(1.0, -e, z), v(-1.0, -e, z)],
        paint(cell::CEILING),
    );
    for side in [-1.0, 1.0] {
        let q = [
            v(side * 1.0, e, z),
            v(side * INNER, e, top),
            v(side * INNER, -e, top),
            v(side * 1.0, -e, z),
        ];
        p.quad(
            if side > 0.0 { q } else { [q[1], q[0], q[3], q[2]] },
            paint(cell::CEILING),
        );
    }
    // a line of light
    p.sides(
        v(-0.10, -8.8, z - 0.03),
        v(0.10, 8.8, z),
        "lrbfd",
        paint(cell::WARM_LIGHT),
    );
    // the floor, narrower where the steps are
    let inner_edge = DOOR - DOOR_HALF;
    let outer_edge = DOOR + DOOR_HALF;
    for (a, b, half) in [
        (-e, -outer_edge, INNER),
        (-outer_edge, -inner_edge, WELL),
        (-inner_edge, inner_edge, INNER),
        (inner_edge, outer_edge, WELL),
        (outer_edge, e, INNER),
    ] {
        p.quad(
            [
                v(-half, a, FLOOR),
                v(half, a, FLOOR),
                v(half, b, FLOOR),
                v(-half, b, FLOOR),
            ],
            paint(cell::FLOOR),
        );
    }
    p
}

/// The steps, the end wall and the handrails of the front entrance.
fn entrance(p: &mut Part) {
    let (a, b) = (DOOR - DOOR_HALF, DOOR + DOOR_HALF);
    for side in [-1.0, 1.0] {
        let (x0, x1) = if side > 0.0 { (WELL, WIDE) } else { (-WIDE, -WELL) };
        p.quad(
            [v(x0, a, STEP), v(x1, a, STEP), v(x1, b, STEP), v(x0, b, STEP)],
            paint(cell::STEEL),
        );
        // the riser with a yellow edge, and the ends of the well
        for (z0, z1, colour) in [
            (STEP, FLOOR - 0.04, cell::DARK_GREY),
            (FLOOR - 0.04, FLOOR, cell::YELLOW),
        ] {
            let x = side * WELL;
            let q = [v(x, a, z0), v(x, b, z0), v(x, b, z1), v(x, a, z1)];
            p.quad(
                if side > 0.0 { q } else { [q[1], q[0], q[3], q[2]] },
                paint(colour),
            );
        }
        p.quad(
            [v(x1, a, STEP), v(x0, a, STEP), v(x0, a, FLOOR), v(x1, a, FLOOR)],
            paint(cell::DARK_GREY),
        );
        p.quad(
            [v(x0, b, STEP), v(x1, b, STEP), v(x1, b, FLOOR), v(x0, b, FLOOR)],
            paint(cell::DARK_GREY),
        );
        for y in [a - 0.05, b + 0.05] {
            p.bar(
                v(side * (INNER - 0.06), y, 1.35),
                v(side * (INNER - 0.06), y, 2.4),
                (0.017, 0.017),
                6,
                paint(cell::YELLOW),
            );
        }
    }
    let (half, high) = GANGWAY;
    p.wall(&Wall {
        corner: v(-INNER, BODY - 0.05, FLOOR),
        across: v(2.0 * INNER, 0.0, 0.0),
        up: v(0.0, 0.0, CEILING - FLOOR),
        openings: &[[INNER - half, 0.0, INNER + half, high - FLOOR]],
        bands: &[(0.0, paint(cell::PANEL))],
        reveal: 0.05,
        frame: paint(cell::DARK_GREY),
    });
    // which way out, over the way through
    p.quad(
        [
            v(-0.28, BODY - 0.055, high + 0.01),
            v(0.28, BODY - 0.055, high + 0.01),
            v(0.28, BODY - 0.055, high + 0.15),
            v(-0.28, BODY - 0.055, high + 0.15),
        ],
        picture_piece(0),
    );
    // a bin
    p.block(
        v(0.95, 8.85, FLOOR),
        v(1.25, 9.15, FLOOR + 0.6),
        paint(cell::STEEL),
    );
}

/// The opening between an entrance and the seats, from the left wall.
fn way(kind: Inside) -> (f64, f64) {
    match kind {
        Inside::Open => (INNER - 0.42, INNER + 0.42),
        Inside::Compartments => (0.06, 0.86),
    }
}

/// The wall between an entrance and the seats, seen from both sides.
fn partition(p: &mut Part, kind: Inside, sign: f64) {
    let (l, r) = way(kind);
    let top = 3.12;
    let width = 2.0 * INNER;
    let y = sign * PARTITION;
    for (corner, across, opening) in [
        (
            v(-INNER, y - 0.025, FLOOR),
            v(width, 0.0, 0.0),
            [l, 0.0, r, top - FLOOR],
        ),
        (
            v(INNER, y + 0.025, FLOOR),
            v(-width, 0.0, 0.0),
            [width - r, 0.0, width - l, top - FLOOR],
        ),
    ] {
        p.wall(&Wall {
            corner,
            across,
            up: v(0.0, 0.0, CEILING - FLOOR),
            openings: &[opening],
            bands: &[(0.0, paint(cell::WOOD))],
            reveal: 0.025,
            frame: paint(cell::STEEL),
        });
    }
    // the class, beside the way through
    let x = r - INNER + 0.25;
    let out = y + sign * 0.03;
    let half = 0.14 * -sign;
    p.quad(
        [
            v(x - half, out, 2.3),
            v(x + half, out, 2.3),
            v(x + half, out, 2.58),
            v(x - half, out, 2.58),
        ],
        picture_piece(1),
    );
}

/// A place to sit: its middle, and whether one looks to the front of the coach there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub x: f64,
    pub y: f64,
    pub ahead: bool,
}

/// From where to where the benches at a window go across the coach.
fn benches(kind: Inside) -> &'static [(f64, f64)] {
    match kind {
        Inside::Open => &[(-INNER + 0.02, -0.33), (0.33, INNER - 0.02)],
        Inside::Compartments => &[(-0.42, INNER - 0.02)],
    }
}

/// The number of the seats of a bench.
fn seats_of(l: f64, r: f64) -> usize {
    ((r - l) / 0.48).floor().max(1.0) as usize
}

/// All seats of a coach.
pub fn seats(kind: Inside) -> Vec<Seat> {
    let mut out = Vec::new();
    for c in windows() {
        for &(l, r) in benches(kind) {
            let n = seats_of(l, r);
            for (way, ahead) in [(1.0, true), (-1.0, false)] {
                for i in 0..n {
                    out.push(Seat {
                        x: l + (r - l) * (i as f64 + 0.5) / n as f64,
                        y: c + way * (0.31 - PITCH * 0.5),
                        ahead,
                    });
                }
            }
        }
    }
    out
}

/// Two benches which face each other at a window, from the left end `l` to the right end `r`.
fn bay(p: &mut Part, middle: f64, l: f64, r: f64) {
    let (cloth, back) = (picture_piece(2), paint(cell::SEAT_BACK));
    let half = PITCH * 0.5;
    let n = seats_of(l, r);
    let wide = (r - l) / n as f64;
    for (y, way) in [(middle - half, 1.0), (middle + half, -1.0)] {
        // the back begins a little off the middle between two windows, where the neighbours' backs are
        let at = |d: f64| y + way * d;
        let span = |a: f64, b: f64| (at(a).min(at(b)), at(a).max(at(b)));
        for i in 0..n {
            let (a, b) = (l + wide * i as f64 + 0.01, l + wide * (i + 1) as f64 - 0.01);
            let (y0, y1) = span(0.10, 0.52);
            p.block(v(a, y0, FLOOR + 0.36), v(b, y1, FLOOR + 0.46), cloth);
            let (y0, y1) = span(0.02, 0.10);
            p.block(v(a, y0, FLOOR + 0.40), v(b, y1, FLOOR + 1.14), cloth);
            // a white cloth for the head
            let front = at(0.104);
            let (a, b) = if way > 0.0 { (b, a) } else { (a, b) };
            p.quad(
                [
                    v(a, front, FLOOR + 0.92),
                    v(b, front, FLOOR + 0.92),
                    v(b, front, FLOOR + 1.12),
                    v(a, front, FLOOR + 1.12),
                ],
                paint(cell::WHITE),
            );
        }
        let (y0, y1) = span(0.0, 0.46);
        for x in [l, r - 0.04] {
            p.block(v(x, y0, FLOOR), v(x + 0.04, y1, FLOOR + 0.36), back);
        }
        let (y0, y1) = span(0.0, 0.03);
        p.block(v(l, y0, FLOOR + 0.3), v(r, y1, FLOOR + 1.16), back);
    }
    // a small table under the window
    let (a, b) = if l < 0.0 && r < 0.0 {
        (l, l + 0.28)
    } else {
        (r - 0.28, r)
    };
    p.block(
        v(a, middle - 0.18, FLOOR + 0.70),
        v(b, middle + 0.18, FLOOR + 0.73),
        paint(cell::WOOD),
    );
}

/// A rack for luggage over the window.
fn rack(p: &mut Part, middle: f64, wall: f64, left: bool) {
    let way = if left { 1.0 } else { -1.0 };
    let steel = paint(cell::STEEL);
    let half = PITCH * 0.5 - 0.04;
    for i in 0..4 {
        let x = wall + way * (0.05 + 0.10 * f64::from(i));
        p.bar(
            v(x, middle - half, 3.02),
            v(x, middle + half, 3.02),
            (0.009, 0.009),
            4,
            steel,
        );
    }
    for y in [middle - half, middle + half] {
        p.bar(
            v(wall, y, 2.99),
            v(wall + way * 0.36, y, 3.04),
            (0.011, 0.011),
            4,
            steel,
        );
    }
}

/// The walls of the compartments: between them, and to the corridor on the left with a way into each.
fn compartments(p: &mut Part) {
    let corridor = -0.46;
    let end = PITCH * 4.0;
    let mut y = -end;
    for i in 0..=8 {
        let c = y;
        p.block(
            v(corridor, c - 0.012, FLOOR),
            v(INNER, c + 0.012, CEILING),
            paint(cell::WOOD),
        );
        y += PITCH;
        if i == 8 {
            break;
        }
        // beside the way in the wall is glazed from the seats up
        for (a, b) in [(c, c + 0.45), (c + PITCH - 0.45, c + PITCH)] {
            p.block(
                v(corridor - 0.012, a, FLOOR),
                v(corridor + 0.012, b, FLOOR + 1.2),
                paint(cell::WOOD),
            );
            p.block(
                v(corridor - 0.012, a, 3.1),
                v(corridor + 0.012, b, CEILING),
                paint(cell::WOOD),
            );
        }
        for d in [0.45, PITCH - 0.45] {
            p.bar(
                v(corridor, c + d, FLOOR),
                v(corridor, c + d, CEILING),
                (0.02, 0.02),
                6,
                paint(cell::STEEL),
            );
        }
    }
    p.bar(
        v(-INNER + 0.06, -end, FLOOR + 1.0),
        v(-INNER + 0.06, end, FLOOR + 1.0),
        (0.015, 0.015),
        6,
        paint(cell::STEEL),
    );
}

const PIECES: [[f64; 4]; 3] = [
    // a sign for the way, the number of the class, the cloth of the seats
    [129.0, 1.0, 255.0, 31.0],
    [129.0, 33.0, 191.0, 95.0],
    [129.0, 129.0, 255.0, 255.0],
];

fn picture_piece(i: usize) -> Paint {
    piece((256.0, 256.0), PIECES[i])
}

/// The texture of the inside.
pub fn picture() -> Image {
    let mut p = palette(&COLOURS);
    let white = solid([244, 244, 238]);
    p.rect(128, 0, 128, 32, solid([20, 108, 66]));
    p.text(132, 2, 1, "DO NASTĘPNEGO WAGONU", white);
    p.text(132, 15, 1, "TO THE NEXT COACH", white);
    p.rect(128, 32, 64, 64, solid([36, 78, 140]));
    p.text(151, 38, 4, "2", white);
    p.frame([130, 34, 60, 60], 2, white);
    // stripes and small lozenges
    let cloth = [92, 60, 116];
    p.rect(128, 128, 128, 128, solid(cloth));
    for y in 0..128 {
        for x in 0..128_i64 {
            let (a, b) = ((x + y) % 16, (x - y).rem_euclid(16));
            if a < 2 && b < 9 {
                p.set(128 + x, 128 + y, solid([206, 158, 60]));
            } else if a == 8 || b == 12 {
                p.set(128 + x, 128 + y, solid(shade(cloth, 0.22)));
            }
        }
    }
    p
}
