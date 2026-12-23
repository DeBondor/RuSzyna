// SPDX-License-Identifier: MPL-2.0
//! The coaches TWP-2 "Wilga": one outside for both, and two insides. Everything in them can be walked through, from the
//! platform over the steps to the seats and over the gangway into the next coach.

use super::running::{Bogie, Ends, bogie, both_ends, ends, moving, part};
use super::skins;
use crate::math::v;
use crate::mesh::{Model, Part, Pivot, Wall};
use crate::palette::{cell, paint};

/// Half of the length over the buffers, and to the end wall.
pub const HALF: f64 = 10.0;
pub(super) const BODY: f64 = 9.40;
/// Half of the width, outside and inside.
pub const WIDE: f64 = 1.42;
pub(super) const INNER: f64 = 1.34;
/// The floor over the rail head, and the step behind the doors.
pub const FLOOR: f64 = 1.15;
pub const STEP: f64 = 0.85;
/// The side walls.
pub(super) const SIDE: (f64, f64) = (0.80, 3.45);
/// The middle of the doors from the middle of the coach, half of their width, and their upper edge.
pub const DOOR: f64 = 7.90;
pub(super) const DOOR_HALF: f64 = 0.45;
const DOOR_TOP: f64 = 3.10;
/// The windows: their distance, half of their width, and their lower and upper edge.
pub(super) const PITCH: f64 = 1.6;
const PANE: (f64, f64, f64) = (0.58, 2.02, 2.92);
/// The wall between the entrance and the seats.
pub(super) const PARTITION: f64 = 6.90;
/// The way through the end walls.
pub(super) const GANGWAY: (f64, f64) = (0.45, 3.15);
/// How far the plug doors come out and how far they slide.
pub const PLUG: f64 = 0.10;
pub const SLIDE: f64 = 0.92;
pub(super) const CEILING: f64 = 3.34;
/// Where the stepwell ends inside.
pub(super) const WELL: f64 = 1.04;

/// The bogies.
pub const BOGIE: Bogie = Bogie {
    y: 7.1,
    base: 2.5,
    radius: 0.46,
    powered: false,
};

/// The middles of the windows of one side.
pub(super) fn windows() -> impl Iterator<Item = f64> {
    (0..8).map(|i| PITCH * (f64::from(i) - 3.5))
}

/// The openings of a side wall which goes along `y` from `-BODY`, upward from the bottom of the wall.
pub(super) fn openings() -> Vec<[f64; 4]> {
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
        assert!((e.y - HALF).abs() < 0.03 && e.x < 1.52 && e.z < 4.2, "{e:?}");
    }

    #[test]
    fn every_step_is_low_enough() {
        // the platform is 0.55 m over the rail head
        let levels = [0.55, STEP, FLOOR];
        assert!(levels.windows(2).all(|w| w[1] - w[0] < 0.31));
    }
}
