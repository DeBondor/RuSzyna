// SPDX-License-Identifier: MPL-2.0
//! The outside of the TEK-4 "Trzmiel", an electric locomotive with two cabs on two bogies.

use super::running::{Bogie, Ends, bogie, both_ends, ends, moving, part};
use super::skins;
use crate::math::{V3, v};
use crate::mesh::{Model, Paint, Part, Pivot, Wall};
use crate::palette::{cell, paint};
use crate::trackside::spot;

/// Half of the length over the buffers.
pub const HALF: f64 = 8.0;
/// Half of the width.
pub const WIDE: f64 = 1.42;
/// The floor of the cabs and of the machine room.
pub const FLOOR: f64 = 1.45;
/// From the middle to the wall between a cab and the machine room.
pub const PARTITION: f64 = 5.1;
/// The doors of a cab: from and to along the vehicle, and how high they reach.
pub const DOOR: (f64, f64, f64) = (5.2, 5.85, 3.3);
/// The side window of a cab.
pub const WINDOW: [f64; 4] = [6.05, 2.4, 6.75, 3.15];
/// Half of the width of the front, where the corners begin, and how far ahead it is.
const FRONT: (f64, f64) = (1.2, 7.4);
/// The bottom and the top of the side walls.
const SIDE: (f64, f64) = (1.15, 3.4);
/// The windscreen begins here and leans back to the top of the wall.
const SILL: f64 = 2.25;
const LEAN: f64 = 0.3;
/// The bogies.
pub const BOGIE: Bogie = Bogie {
    y: 4.3,
    base: 2.9,
    radius: 0.625,
    powered: true,
};
/// The middle of the first pantograph, and how high its arms turn.
pub const PANTOGRAPH: (f64, f64) = (3.5, 4.08);
/// A folded arm reaches so far aside and so far up.
const ARM: (f64, f64) = (1.15, 0.13);

/// The windscreen as the opening of its wall.
const PANES: [[f64; 4]; 2] = [[0.10, 0.14, 1.14, 1.02], [1.26, 0.14, 2.30, 1.02]];

/// The whole outside.
pub fn exterior() -> Model {
    let mut parts = vec![shell(), roof(), under(), pictures()];
    parts.extend(doors());
    for (number, sign) in [(1, 1.0), (2, -1.0)] {
        parts.extend(headlamps(number, sign));
        parts.extend(bogie(
            number,
            &Bogie {
                y: sign * BOGIE.y,
                ..BOGIE
            },
        ));
        parts.extend(pantograph(number, sign * PANTOGRAPH.0));
    }
    parts.extend(ends(&Ends {
        half: HALF,
        beam: 7.42,
        cables: true,
        lamps: (1.42, 0.95),
    }));
    parts.push(glass());
    Model::new(parts)
}

/// The colours of the walls, from their bottom.
const BANDS: [(f64, Paint); 5] = [
    (0.0, paint(cell::BODY_LOW)),
    (0.30, paint(cell::STRIPE)),
    (0.38, paint(cell::BODY)),
    (1.10, paint(cell::STRIPE)),
    (2.06, paint(cell::BODY)),
];

fn shell() -> Part {
    let mut p = part("pudlo");
    let (bottom, top) = SIDE;
    let up = v(0.0, 0.0, top - bottom);
    // the openings of the side: along it, and up from its bottom
    let door = [DOOR.0, FLOOR - bottom, DOOR.1, DOOR.2 - bottom];
    let window = [WINDOW[0], WINDOW[1] - bottom, WINDOW[2], WINDOW[3] - bottom];
    let turned = |o: [f64; 4]| [7.0 - o[2], o[1], 7.0 - o[0], o[3]];
    for (corner, across, openings) in [
        (v(WIDE, 0.0, bottom), v(0.0, 7.0, 0.0), [door, window]),
        (
            v(-WIDE, 7.0, bottom),
            v(0.0, -7.0, 0.0),
            [turned(door), turned(window)],
        ),
    ] {
        p.wall(&Wall {
            corner,
            across,
            up,
            openings: &openings,
            bands: &BANDS,
            reveal: 0.07,
            frame: paint(cell::DARK_GREY),
        });
    }
    let (narrow, nose) = FRONT;
    // the front under the windscreen
    p.wall(&Wall {
        corner: v(narrow, nose, bottom),
        across: v(-2.0 * narrow, 0.0, 0.0),
        up: v(0.0, 0.0, SILL - bottom),
        openings: &[],
        bands: &[
            (0.0, paint(cell::BODY_LOW)),
            (0.30, paint(cell::STRIPE)),
            (0.38, paint(cell::FRONT)),
        ],
        reveal: 0.0,
        frame: paint(cell::DARK_GREY),
    });
    p.wall(&Wall {
        corner: v(narrow, nose, SILL),
        across: v(-2.0 * narrow, 0.0, 0.0),
        up: v(0.0, -LEAN, top - SILL),
        openings: &PANES,
        bands: &[(0.0, paint(cell::STRIPE))],
        reveal: 0.06,
        frame: paint(cell::DARK_GREY),
    });
    for side in [-1.0, 1.0] {
        let corner = |z: f64| v(side * WIDE, 7.0, z);
        let front = |z: f64| {
            v(
                side * narrow,
                nose - LEAN * ((z - SILL) / (top - SILL)).max(0.0),
                z,
            )
        };
        for (a, b, colour) in [
            (bottom, bottom + 0.30, cell::BODY_LOW),
            (bottom + 0.30, bottom + 0.38, cell::STRIPE),
            (bottom + 0.38, SILL, cell::FRONT),
            (SILL, top, cell::STRIPE),
        ] {
            let q = [corner(a), front(a), front(b), corner(b)];
            let q = if side > 0.0 { q } else { [q[1], q[0], q[3], q[2]] };
            p.quad(q, paint(colour));
        }
    }
    // the bottom
    p.sides(
        v(-1.3, 0.0, 0.95),
        v(1.3, 7.2, SIDE.0),
        "lrd",
        paint(cell::UNDERFRAME),
    );
    p.block(v(-1.38, 7.1, 0.82), v(1.38, 7.42, 1.22), paint(cell::UNDERFRAME));
    both_ends(&mut p);
    p
}

fn roof() -> Part {
    let mut p = part("dach");
    // the edge from right to left at the flat part, and where its points end at the front
    let edge = [
        (WIDE, 3.4),
        (1.32, 3.6),
        (0.9, 3.77),
        (0.0, 3.83),
        (-0.9, 3.77),
        (-1.32, 3.6),
        (-WIDE, 3.4),
    ];
    let front = [
        v(WIDE, 7.0, 3.4),
        v(1.2, 7.1, 3.4),
        v(0.9, 7.1, 3.4),
        v(0.0, 7.1, 3.4),
        v(-0.9, 7.1, 3.4),
        v(-1.2, 7.1, 3.4),
        v(-WIDE, 7.0, 3.4),
    ];
    let colour = paint(cell::ROOF);
    for i in 0..6 {
        let at = |k: usize, y: f64| v(edge[k].0, y, edge[k].1);
        p.quad([at(i, 0.0), at(i, 6.6), at(i + 1, 6.6), at(i + 1, 0.0)], colour);
        p.quad(
            [at(i, 6.6), front[i], front[i + 1], at(i + 1, 6.6)],
            paint(cell::BODY),
        );
    }
    // the resistors under a raised roof, with louvres at the sides
    p.sides(v(-0.85, 0.0, 3.7), v(0.85, 1.5, 4.12), "lrft", paint(cell::ROOF));
    for (x, a, b) in [(0.855, 0.05, 1.45), (-0.855, 1.45, 0.05)] {
        p.quad(
            [v(x, a, 3.78), v(x, b, 3.78), v(x, b, 4.08), v(x, a, 4.08)],
            skins::grille(),
        );
    }
    // a hatch, the horns, the wire from the pantograph
    p.block(v(-0.4, 5.2, 3.75), v(0.4, 5.9, 3.90), paint(cell::DARK_GREY));
    for (x, long) in [(-0.35, 0.45), (-0.2, 0.32)] {
        p.bar(
            v(x, 6.2, 3.93),
            v(x, 6.2 + long, 3.93),
            (0.03, 0.08),
            8,
            paint(cell::STEEL),
        );
        p.block(
            v(x - 0.03, 6.25, 3.75),
            v(x + 0.03, 6.32, 3.93),
            paint(cell::DARK_GREY),
        );
    }
    for y in [1.7, 2.6] {
        p.bar(
            v(0.7, y, 3.75),
            v(0.7, y, 4.02),
            (0.07, 0.05),
            6,
            paint(cell::BROWN),
        );
    }
    p.bar(
        v(0.7, 0.0, 4.16),
        v(0.7, 1.55, 4.16),
        (0.018, 0.018),
        4,
        paint(cell::RUST),
    );
    p.bar(
        v(0.7, 1.55, 4.16),
        v(0.7, 2.7, 4.03),
        (0.018, 0.018),
        4,
        paint(cell::RUST),
    );
    // what the pantograph stands on
    let (y, z) = PANTOGRAPH;
    for x in [-0.6, 0.6] {
        p.block(
            v(x - 0.035, y - 0.75, z - 0.10),
            v(x + 0.035, y + 0.75, z - 0.03),
            paint(cell::STEEL),
        );
        for end in [-0.65, 0.65] {
            p.bar(
                v(x, y + end, 3.68),
                v(x, y + end, z - 0.10),
                (0.07, 0.05),
                6,
                paint(cell::BROWN),
            );
        }
    }
    p.bar(v(-0.6, y, z), v(0.6, y, z), (0.03, 0.03), 6, paint(cell::STEEL));
    both_ends(&mut p);
    p
}

/// The arms and the strip of a pantograph, folded. Its lower arms turn around their feet, the upper ones around the knees.
fn pantograph(number: usize, y: f64) -> Vec<Part> {
    let z = PANTOGRAPH.1;
    let (aside, rise) = ARM;
    let red = paint(cell::RED);
    let mut out = Vec::new();
    for (half, sign) in [(1, -1.0), (2, 1.0)] {
        let foot = v(0.0, y, z);
        let knee = v(0.0, y + sign * aside, z + rise);
        let top = v(0.0, y, z + 2.0 * rise);
        let (low, high) = (format!("pantrd{half}_{number}"), format!("pantrg{half}_{number}"));
        let x = |p: V3, x: f64| p + v(x, 0.0, 0.0);
        let mut lower = moving(&low, Pivot::at(foot));
        let mut upper = moving(&high, Pivot::at(knee)).child_of(&low);
        for side in [-1.0, 1.0] {
            lower.bar(x(foot, side * 0.5), x(knee, side * 0.36), (0.032, 0.026), 6, red);
            upper.bar(x(knee, side * 0.36), x(top, side * 0.46), (0.02, 0.016), 5, red);
        }
        lower.bar(
            x(knee, -0.38),
            x(knee, 0.38),
            (0.022, 0.022),
            6,
            paint(cell::STEEL),
        );
        upper.bar(x(knee, -0.36), x(top, 0.46), (0.01, 0.01), 4, red);
        out.extend([lower, upper]);
        if half == 1 {
            let mut strip = moving(&format!("pantsl_{number}"), Pivot::at(top)).child_of(&high);
            for dy in [-0.16, 0.16] {
                let c = |x: f64, z: f64| top + v(x, dy, z);
                strip.block(
                    c(-0.55, 0.02),
                    c(0.55, 0.055) + v(0.0, 0.03, 0.0),
                    paint(cell::DARK_GREY),
                );
                for side in [-1.0, 1.0] {
                    strip.bar(
                        c(side * 0.55, 0.035),
                        c(side * 0.78, -0.02),
                        (0.017, 0.017),
                        5,
                        paint(cell::STEEL),
                    );
                    strip.bar(
                        c(side * 0.78, -0.02),
                        c(side * 0.90, -0.14),
                        (0.017, 0.017),
                        5,
                        paint(cell::STEEL),
                    );
                }
            }
            for side in [-0.46, 0.46] {
                strip.bar(
                    top + v(side, -0.16, 0.02),
                    top + v(side, 0.16, 0.02),
                    (0.014, 0.014),
                    4,
                    red,
                );
            }
            out.push(strip);
        }
    }
    out
}

fn under() -> Part {
    let mut p = part("podwozie");
    // tanks and batteries between the bogies
    p.block(v(0.75, -1.7, 0.35), v(1.3, 1.7, 0.95), paint(cell::DARK_GREY));
    p.block(v(-1.3, -0.2, 0.35), v(-0.75, 1.7, 0.95), paint(cell::DARK_GREY));
    p.bar(
        v(-1.0, -1.7, 0.7),
        v(-1.0, -0.4, 0.7),
        (0.22, 0.22),
        10,
        paint(cell::GREY),
    );
    let mut end = part("");
    // a plate which pushes snow aside, and steps for the shunter
    end.sheet(
        [
            v(1.2, 7.3, 0.28),
            v(-1.2, 7.3, 0.28),
            v(-1.2, 7.18, 0.66),
            v(1.2, 7.18, 0.66),
        ],
        paint(cell::BODY_LOW),
    );
    for side in [-1.0, 1.0] {
        end.block(
            v(side * 1.1 - 0.05, 7.05, 0.5),
            v(side * 1.1 + 0.05, 7.12, 0.95),
            paint(cell::UNDERFRAME),
        );
        // the steps to the doors
        let y = (DOOR.0 + DOOR.1) * 0.5;
        for z in STEPS {
            let (a, b) = if side > 0.0 { (1.16, 1.46) } else { (-1.46, -1.16) };
            end.block(v(a, y - 0.24, z - 0.03), v(b, y + 0.24, z), paint(cell::STEEL));
        }
        for dy in [-0.25, 0.25] {
            end.bar(
                v(side * 1.18, y + dy, STEPS[0] - 0.03),
                v(side * 1.18, y + dy, 1.0),
                (0.02, 0.02),
                5,
                paint(cell::UNDERFRAME),
            );
        }
        for y in [DOOR.0 - 0.09, DOOR.1 + 0.07] {
            let x = side * (WIDE + 0.05);
            end.bar(
                v(x, y, 1.35),
                v(x, y, 2.75),
                (0.016, 0.016),
                5,
                paint(cell::YELLOW),
            );
        }
        // a rail across the front under the windows
        end.bar(
            v(side * 0.35, 7.46, 2.12),
            v(side * 1.1, 7.46, 2.12),
            (0.015, 0.015),
            5,
            paint(cell::YELLOW),
        );
    }
    let mut other = end.clone();
    other.half_turn();
    p.triangles.extend(end.triangles);
    p.triangles.extend(other.triangles);
    p
}

/// The steps under the doors of the cabs, from the rail head.
pub const STEPS: [f64; 3] = [0.45, 0.80, 1.13];

/// The leaves of the four doors: 1 and 2 at the front cab, 1 and 3 on the left.
fn doors() -> Vec<Part> {
    let mut out = Vec::new();
    for (cab, sign) in [(0, 1.0), (1, -1.0)] {
        for (side, number) in [(-1.0, 1), (1.0, 2)] {
            let (a, b) = (sign * DOOR.0, sign * DOOR.1);
            let x = side * (WIDE - 0.02);
            // the hinge is at the edge next to the front, and the leaf turns inward around the hinge's own x
            let hinge = Pivot::facing(v(x, b, FLOOR), v(0.0, -sign, 0.0), v(-side, 0.0, 0.0));
            let mut p = moving(&format!("drzwi_kabiny{}", 2 * cab + number), hinge);
            let (min, max) = (
                v(x - 0.02, a.min(b) + 0.005, FLOOR),
                v(x + 0.02, a.max(b) - 0.005, DOOR.2),
            );
            let middle = 2.35;
            // the lower half, and a frame around the window of the upper one
            p.block(min, v(max.x, max.y, middle), paint(cell::DOOR));
            p.block(v(min.x, min.y, 3.1), max, paint(cell::DOOR));
            for y in [(min.y, min.y + 0.09), (max.y - 0.09, max.y)] {
                p.sides(
                    v(min.x, y.0, middle),
                    v(max.x, y.1, 3.1),
                    "lrbf",
                    paint(cell::DOOR),
                );
            }
            let handle = if sign > 0.0 { max.y - 0.1 } else { min.y + 0.1 };
            p.block(
                v(x + side * 0.02 - 0.012, handle - 0.05, 2.1),
                v(x + side * 0.04 + 0.012, handle + 0.05, 2.13),
                paint(cell::STEEL),
            );
            out.push(p);
        }
    }
    out
}

fn pictures() -> Part {
    let mut p = part("napisy");
    // panels of louvres and the names on the sides
    for (x, sign) in [(WIDE + 0.006, 1.0), (-WIDE - 0.006, -1.0)] {
        let mut show = |y: f64, z: f64, wide: f64, high: f64, picture: Paint| {
            let half = wide * 0.5 * sign;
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
        for i in 0..4 {
            show(1.1 + 1.1 * f64::from(i), 2.42, 0.85, 0.75, skins::grille());
            show(-1.1 - 1.1 * f64::from(i), 2.42, 0.85, 0.75, skins::grille());
        }
        show(0.0, 1.62, 2.2, 0.52, skins::name());
        show(3.2, 1.62, 1.6, 0.18, skins::note());
        show(-3.2, 1.58, 0.62, 0.62, skins::animal());
    }
    let (_, nose) = FRONT;
    for sign in [1.0, -1.0] {
        let y = sign * (nose + 0.006);
        let mut show = |z: f64, wide: f64, high: f64, picture: Paint| {
            let half = -wide * 0.5 * sign;
            p.quad(
                [
                    v(-half, y, z),
                    v(half, y, z),
                    v(half, y, z + high),
                    v(-half, y, z + high),
                ],
                picture,
            );
        };
        show(1.58, 0.9, 0.21, skins::name());
        show(1.80, 0.34, 0.34, skins::animal());
    }
    p
}

fn headlamps(number: usize, sign: f64) -> Vec<Part> {
    let mut housing = part(&format!("oprawy{number}"));
    let mut out = Vec::new();
    // 1 is above, 2 on the right and 3 on the left of somebody inside who looks out of this end
    for (which, x, y, z) in [(1, 0.0, 7.0, 3.62), (2, 0.86, 7.4, 1.82), (3, -0.86, 7.4, 1.82)] {
        let at = v(sign * x, sign * y, z);
        let out_by = |d: f64| at + v(0.0, sign * d, 0.0);
        housing.bar(
            out_by(-0.12),
            out_by(0.05),
            (0.15, 0.15),
            12,
            paint(cell::DARK_GREY),
        );
        let on_name = format!("headlamp{number}{which}_on");
        let mut on = part(&on_name).shining();
        on.bar(
            out_by(0.04),
            out_by(0.06),
            (0.12, 0.12),
            12,
            paint(cell::WHITE_LAMP),
        );
        let mut off = part(&format!("headlamp{number}{which}_off"));
        off.bar(
            out_by(0.04),
            out_by(0.06),
            (0.12, 0.12),
            12,
            paint(cell::LIGHT_GREY),
        );
        let beam = spot(
            &format!("reflektor{number}{which}"),
            out_by(0.08),
            v(0.0, sign, -0.03),
            [255, 244, 214],
            60.0,
            70.0,
        )
        .child_of(&on_name);
        out.extend([on, off, beam]);
    }
    out.insert(0, housing);
    out
}

/// All panes, in one part which is drawn after everything else.
fn glass() -> Part {
    let mut p = part("szyby").glass();
    let dark = paint(cell::WINDOW_DARK);
    let (narrow, nose) = FRONT;
    let up = v(0.0, -LEAN, SIDE.1 - SILL).unit();
    for [l, b, r, t] in PANES {
        let at = |x: f64, z: f64| v(narrow - x, nose - 0.03, SILL) + up * z;
        p.sheet([at(l, b), at(r, b), at(r, t), at(l, t)], dark);
    }
    for side in [-1.0, 1.0] {
        let x = side * (WIDE - 0.03);
        for [a, b, c, d] in [WINDOW, [DOOR.0 + 0.08, 2.35, DOOR.1 - 0.08, 3.1]] {
            p.sheet([v(x, a, b), v(x, c, b), v(x, c, d), v(x, a, d)], dark);
        }
    }
    both_ends(&mut p);
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::running::extent;

    #[test]
    fn it_fits_the_gauge_and_its_length() {
        let e = extent(&exterior());
        assert!((e.y - HALF).abs() < 0.03, "{e:?}");
        assert!(e.x < 1.55 && e.z < 4.6, "{e:?}");
    }

    #[test]
    fn the_strip_hangs_on_the_arms() {
        let parts = pantograph(1, 3.5);
        let strip = parts.iter().find(|p| p.name == "pantsl_1").unwrap();
        let upper = parts
            .iter()
            .find(|p| Some(&p.name) == strip.parent.as_ref())
            .unwrap();
        let lower = parts
            .iter()
            .find(|p| Some(&p.name) == upper.parent.as_ref())
            .unwrap();
        assert_eq!(lower.name, "pantrd1_1");
        // the first arm goes backward and the second comes back
        let y = |p: &Part| p.pivot.unwrap().at.y;
        assert!(y(upper) < y(lower) && (y(strip) - y(lower)).abs() < 1e-9);
    }
}
