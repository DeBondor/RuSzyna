// SPDX-License-Identifier: MPL-2.0
//! The coaches TWP-2 "Wilga": one outside for both, and two insides. Everything in them can be walked through, from the
//! platform over the steps to the seats and over the gangway into the next coach.

use super::running::{Bogie, Ends, bogie, both_ends, ends, moving, part};
use super::skins;
use crate::image::{Image, shade, solid};
use crate::math::v;
use crate::mesh::{Model, Paint, Part, Pivot, Wall};
use crate::palette::{COLOURS, cell, paint, piece};
use crate::textures::palette;

/// Half of the length over the buffers, and to the end wall.
pub const HALF: f64 = 10.0;
const BODY: f64 = 9.40;
/// Half of the width, outside and inside.
pub const WIDE: f64 = 1.42;
const INNER: f64 = 1.34;
/// The floor over the rail head, and the step behind the doors.
pub const FLOOR: f64 = 1.15;
pub const STEP: f64 = 0.85;
/// The side walls.
const SIDE: (f64, f64) = (0.80, 3.45);
/// The middle of the doors from the middle of the coach, half of their width, and their upper edge.
pub const DOOR: f64 = 7.90;
const DOOR_HALF: f64 = 0.45;
const DOOR_TOP: f64 = 3.10;
/// The windows: their distance, half of their width, and their lower and upper edge.
const PITCH: f64 = 1.6;
const PANE: (f64, f64, f64) = (0.58, 2.02, 2.92);
/// The wall between the entrance and the seats.
const PARTITION: f64 = 6.90;
/// The way through the end walls.
const GANGWAY: (f64, f64) = (0.45, 3.15);
/// How far the plug doors come out and how far they slide.
pub const PLUG: f64 = 0.10;
pub const SLIDE: f64 = 0.92;
const CEILING: f64 = 3.34;
/// Where the stepwell ends inside.
const WELL: f64 = 1.04;

/// The bogies.
pub const BOGIE: Bogie = Bogie {
    y: 7.1,
    base: 2.5,
    radius: 0.46,
    powered: false,
};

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

/// The middles of the windows of one side.
fn windows() -> impl Iterator<Item = f64> {
    (0..8).map(|i| PITCH * (f64::from(i) - 3.5))
}

/// The openings of a side wall which goes along `y` from `-BODY`, upward from the bottom of the wall.
fn openings() -> Vec<[f64; 4]> {
    let bottom = SIDE.0;
    let mut out: Vec<[f64; 4]> = windows()
        .map(|c| {
            [
                c - PANE.0 + BODY,
                PANE.1 - bottom,
                c + PANE.0 + BODY,
                PANE.2 - bottom,
            ]
        })
        .collect();
    for c in [-DOOR, DOOR] {
        out.push([
            c - DOOR_HALF + BODY,
            STEP - bottom,
            c + DOOR_HALF + BODY,
            DOOR_TOP - bottom,
        ]);
    }
    out
}

/// The outside of both coaches.
pub fn exterior() -> Model {
    let mut parts = vec![shell(), under()];
    parts.extend(doors());
    for (number, sign) in [(1, 1.0), (2, -1.0)] {
        parts.extend(bogie(
            number,
            &Bogie {
                y: sign * BOGIE.y,
                ..BOGIE
            },
        ));
        parts.extend(passage(number, sign));
    }
    parts.extend(ends(&Ends {
        half: HALF,
        beam: BODY + 0.02,
        cables: true,
        lamps: (1.36, 1.0),
    }));
    let mut glass = part("szyby").glass();
    for side in [-1.0, 1.0] {
        let x = side * (WIDE - 0.03);
        for c in windows() {
            let (a, b) = (c - PANE.0, c + PANE.0);
            glass.sheet(
                [v(x, a, PANE.1), v(x, b, PANE.1), v(x, b, PANE.2), v(x, a, PANE.2)],
                paint(cell::WINDOW_DARK),
            );
        }
    }
    parts.push(glass);
    Model::new(parts)
}

fn shell() -> Part {
    let mut p = part("pudlo");
    let (bottom, top) = SIDE;
    let up = v(0.0, 0.0, top - bottom);
    let openings = openings();
    let bands = [
        (0.0, paint(cell::BODY_LOW)),
        (0.42, paint(cell::STRIPE)),
        (0.50, paint(cell::BODY)),
        (1.10, paint(cell::STRIPE)),
        (2.24, paint(cell::BODY)),
    ];
    // the coach is alike from both ends, so the same openings do for both sides
    for (corner, across) in [
        (v(WIDE, -BODY, bottom), v(0.0, 2.0 * BODY, 0.0)),
        (v(-WIDE, BODY, bottom), v(0.0, -2.0 * BODY, 0.0)),
    ] {
        p.wall(&Wall {
            corner,
            across,
            up,
            openings: &openings,
            bands: &bands,
            reveal: 0.06,
            frame: paint(cell::DARK_GREY),
        });
    }
    // the names between the windows and the doors, on boards which stand a little off the wall
    for (x, sign) in [(WIDE + 0.004, 1.0), (-WIDE - 0.004, -1.0)] {
        for (y, wide, high, z, picture) in [
            (0.0, 1.9, 0.45, 1.36, skins::name()),
            (4.0, 1.4, 0.16, 1.50, skins::note()),
            (-4.0, 0.5, 0.5, 1.33, skins::animal()),
        ] {
            let half = wide * 0.5 * sign;
            let y = y * sign;
            p.quad(
                [
                    v(x, y - half, z),
                    v(x, y + half, z),
                    v(x, y + half, z + high),
                    v(x, y - half, z + high),
                ],
                picture,
            );
        }
    }
    let mut end = part("");
    let profile = [
        (WIDE, top),
        (1.30, 3.64),
        (0.95, 3.82),
        (0.45, 3.92),
        (-0.45, 3.92),
        (-0.95, 3.82),
        (-1.30, 3.64),
        (-WIDE, top),
    ];
    let (half, high) = GANGWAY;
    end.wall(&Wall {
        corner: v(WIDE, BODY, bottom),
        across: v(-2.0 * WIDE, 0.0, 0.0),
        up,
        openings: &[[WIDE - half, FLOOR - bottom, WIDE + half, high - bottom]],
        bands: &[(0.0, paint(cell::BODY_LOW)), (0.50, paint(cell::FRONT))],
        reveal: 0.06,
        frame: paint(cell::DARK_GREY),
    });
    for w in profile.windows(2) {
        end.tri(
            [
                v(w[1].0, BODY, w[1].1),
                v(w[0].0, BODY, w[0].1),
                v(0.0, BODY, top),
            ],
            paint(cell::FRONT),
        );
        end.quad(
            [
                v(w[0].0, 0.0, w[0].1),
                v(w[0].0, BODY, w[0].1),
                v(w[1].0, BODY, w[1].1),
                v(w[1].0, 0.0, w[1].1),
            ],
            paint(cell::ROOF),
        );
    }
    // ventilators
    for i in 0..4 {
        let y = 1.2 + 2.0 * f64::from(i);
        end.block(
            v(-0.22, y - 0.3, 3.88),
            v(0.22, y + 0.3, 4.03),
            paint(cell::DARK_GREY),
        );
    }
    for side in [-1.0, 1.0] {
        // handrails at the doors
        for y in [DOOR - DOOR_HALF - 0.09, DOOR + DOOR_HALF + 0.09] {
            let x = side * (WIDE + 0.04);
            end.bar(
                v(x, y, 1.05),
                v(x, y, 1.95),
                (0.015, 0.015),
                5,
                paint(cell::YELLOW),
            );
        }
    }
    both_ends(&mut end);
    p.triangles.extend(end.triangles);
    p
}

fn under() -> Part {
    let mut p = part("podwozie");
    let dark = paint(cell::UNDERFRAME);
    p.sides(v(-1.38, -BODY, 0.82), v(1.38, BODY, 0.9), "d", dark);
    for x in [-0.55, 0.45] {
        p.block(v(x, -BODY, 0.72), v(x + 0.1, BODY, 0.86), dark);
    }
    p.block(v(-1.3, -2.2, 0.32), v(-0.7, 0.4, 0.80), paint(cell::DARK_GREY));
    p.block(v(0.7, -0.4, 0.32), v(1.3, 2.6, 0.80), paint(cell::DARK_GREY));
    p.bar(
        v(1.0, -2.6, 0.56),
        v(1.0, -0.7, 0.56),
        (0.20, 0.20),
        10,
        paint(cell::GREY),
    );
    p.bar(
        v(-1.0, 0.8, 0.56),
        v(-1.0, 2.2, 0.56),
        (0.20, 0.20),
        10,
        paint(cell::GREY),
    );
    for side in [-1.0, 1.0] {
        for y in [-DOOR, DOOR] {
            // the lowest step, for the ground beside the track
            let (a, b) = if side > 0.0 { (1.24, 1.50) } else { (-1.50, -1.24) };
            p.block(v(a, y - 0.4, 0.47), v(b, y + 0.4, 0.50), paint(cell::STEEL));
            for end in [-0.42, 0.40] {
                p.block(
                    v(side * 1.27 - 0.015, y + end, 0.47),
                    v(side * 1.27 + 0.015, y + end + 0.02, 0.84),
                    dark,
                );
            }
        }
    }
    p
}

/// The four doors: odd numbers are on the left, 1 and 2 in front.
fn doors() -> Vec<Part> {
    let mut out = Vec::new();
    for (row, along) in [(0, 1.0), (1, -1.0)] {
        for (side, number) in [(-1.0, 1), (1.0, 2)] {
            let c = v(side * (WIDE - 0.025), along * DOOR, STEP);
            // they come out along their own x and slide along their z, towards the middle of the coach
            let slide = v(0.0, -along, 0.0);
            let pivot = Pivot::facing(c, slide.cross(v(side, 0.0, 0.0)), slide);
            let mut p = moving(&format!("door{}", 2 * row + number), pivot);
            let (a, b, top) = (DOOR_HALF - 0.005, 0.02, DOOR_TOP - 0.005);
            let block = |p: &mut Part, y0: f64, y1: f64, z0: f64, z1: f64| {
                p.block(
                    v(c.x - b, c.y + y0, z0),
                    v(c.x + b, c.y + y1, z1),
                    paint(cell::DOOR),
                );
            };
            block(&mut p, -a, a, STEP + 0.005, 1.95);
            block(&mut p, -a, a, 2.88, top);
            block(&mut p, -a, -0.27, 1.95, 2.88);
            block(&mut p, 0.27, a, 1.95, 2.88);
            p.block(
                v(c.x + side * b - 0.012, c.y - along * 0.36, 1.70),
                v(c.x + side * b + 0.012, c.y - along * 0.30, 1.84),
                paint(cell::GREEN),
            );
            // the pane is opaque on purpose: glass must be in a part of its own, which would not move with the door
            p.sheet(
                [
                    v(c.x, c.y - 0.27, 1.95),
                    v(c.x, c.y + 0.27, 1.95),
                    v(c.x, c.y + 0.27, 2.88),
                    v(c.x, c.y - 0.27, 2.88),
                ],
                paint(cell::WINDOW_DARK),
            );
            out.push(p);
        }
    }
    out
}

/// The gangway: bellows and a bridge when the coaches are joined, and else a closed door.
fn passage(number: usize, sign: f64) -> [Part; 2] {
    let (half, high) = GANGWAY;
    let mut on = part(&format!("cpass{number}_on"));
    let mut off = part(&format!("cpass{number}_off"));
    let folds = 5;
    let rubber = paint(cell::RUBBER);
    for i in 0..folds {
        let step = (HALF - BODY) / f64::from(folds);
        let y0 = BODY + step * f64::from(i);
        let (y0, y1) = (sign * y0, sign * (y0 + step * 0.7));
        let (a, b) = (y0.min(y1), y0.max(y1));
        let out = 0.12;
        for (min, max) in [
            (v(-half - out, a, FLOOR - 0.1), v(-half, b, high + out)),
            (v(half, a, FLOOR - 0.1), v(half + out, b, high + out)),
            (v(-half, a, high), v(half, b, high + out)),
        ] {
            on.block(min, max, rubber);
        }
        // the membrane between the folds
        let (a, b) = (sign * BODY, sign * HALF);
        let (a, b) = (a.min(b), a.max(b));
        if i == 0 {
            for x in [-half - 0.06, half + 0.06] {
                on.sheet(
                    [v(x, a, FLOOR), v(x, b, FLOOR), v(x, b, high), v(x, a, high)],
                    rubber,
                );
            }
            let z = high + 0.06;
            on.sheet(
                [v(-half, a, z), v(half, a, z), v(half, b, z), v(-half, b, z)],
                rubber,
            );
            on.block(v(-half, a, FLOOR - 0.05), v(half, b, FLOOR), paint(cell::STEEL));
        }
    }
    let y = sign * (BODY - 0.03);
    off.block(
        v(-half, y - 0.02, FLOOR),
        v(half, y + 0.02, high),
        paint(cell::GREY),
    );
    off.block(
        v(sign * 0.30, y + sign * 0.02 - 0.015, 2.10),
        v(sign * 0.30 + 0.05, y + sign * 0.02 + 0.015, 2.22),
        paint(cell::STEEL),
    );
    [on, off]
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::running::extent;

    #[test]
    fn doors_open_outward_and_towards_the_middle() {
        for p in doors() {
            let axes = p.pivot.unwrap();
            let left = axes.at.x < 0.0;
            assert_eq!(axes.x.x < 0.0, left, "{}", p.name);
            assert!(axes.z.y * axes.at.y < 0.0, "{}", p.name);
            let number: u8 = p.name.trim_start_matches("door").parse().unwrap();
            assert_eq!(number % 2 == 1, left, "odd doors are on the left");
        }
    }

    #[test]
    fn open_doors_do_not_cover_a_window() {
        let edge = DOOR - DOOR_HALF - SLIDE;
        assert!(edge > PITCH * 3.5 + PANE.0);
    }

    #[test]
    fn it_fits_the_gauge_and_its_length() {
        let e = extent(&exterior());
        assert!((e.y - HALF).abs() < 0.01 && e.x < 1.52 && e.z < 4.2, "{e:?}");
    }

    #[test]
    fn every_step_is_low_enough() {
        // the platform is 0.55 m over the rail head
        let levels = [0.55, STEP, FLOOR];
        assert!(levels.windows(2).all(|w| w[1] - w[0] < 0.31));
    }
}
