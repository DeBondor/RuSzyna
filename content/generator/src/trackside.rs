// SPDX-License-Identifier: MPL-2.0
//! Models beside the track: signals, boards, masts of the wires, the barriers of the crossing, buffer stops.
//!
//! They look back along `y`: a model placed with the heading of a track shows its face to a driver who comes that way.

use crate::math::{V3, v};
use crate::mesh::{Kind, Model, Paint, Part, Pivot};
use crate::palette::{cell, paint};
use crate::signs;
use crate::textures::things;

/// The texture of most objects.
pub const THINGS: &str = "testowo/przedmioty";
/// The texture with the signs.
pub const SIGNS: &str = "testowo/znaki";

/// A lamp of a signal: its colour in the palette and of its light.
#[derive(Clone, Copy, Debug)]
struct Lamp {
    cell: u8,
    light: [u8; 3],
}

const GREEN: Lamp = Lamp {
    cell: cell::GREEN_LAMP,
    light: [60, 255, 120],
};
const ORANGE: Lamp = Lamp {
    cell: cell::ORANGE_LAMP,
    light: [255, 160, 30],
};
const RED: Lamp = Lamp {
    cell: cell::RED_LAMP,
    light: [255, 40, 30],
};
const WHITE: Lamp = Lamp {
    cell: cell::WHITE_LAMP,
    light: [255, 250, 230],
};
const BLUE: Lamp = Lamp {
    cell: cell::BLUE,
    light: [60, 110, 255],
};

/// A light at `at` which shines along `way`.
pub fn spot(name: &str, at: V3, way: V3, colour: [u8; 3], reach: f64, cone: f64) -> Part {
    let up = if way.unit().z.abs() > 0.9 {
        v(0.0, 1.0, 0.0)
    } else {
        v(0.0, 0.0, 1.0)
    };
    Part {
        kind: Kind::Spot {
            colour,
            reach,
            cone,
            core: cone * 0.4,
        },
        pivot: Some(Pivot::facing(at, up, -way)),
        ..Part::new(name, "none")
    }
}

/// The parts of one lamp: `Light_On`, with a light in it, and `Light_Off`. It faces back at `at`.
fn lamp(number: usize, at: V3, radius: f64, lamp: Lamp, out: &mut Vec<Part>) {
    let front = at + v(0.0, -0.03, 0.0);
    let on_name = format!("Light_On{number:02}");
    let mut on = Part::new(&on_name, THINGS).shining();
    on.bar(at, front, (radius, radius), 10, paint(lamp.cell));
    let mut off = Part::new(&format!("Light_Off{number:02}"), THINGS);
    off.bar(at, front, (radius, radius), 10, paint(cell::LAMP_OFF));
    let light = spot(
        &format!("swiatlo{number:02}"),
        front + v(0.0, -0.02, 0.0),
        v(0.0, -1.0, 0.0),
        lamp.light,
        12.0,
        90.0,
    )
    .child_of(&on_name);
    out.extend([on, off, light]);
}

/// The hood over a lamp.
fn hood(part: &mut Part, at: V3, radius: f64) {
    let r = radius + 0.02;
    let black = paint(cell::BLACK);
    let deep = v(0.0, -0.2, 0.0);
    let (l, tl, tr, rr) = (
        at + v(-r, 0.0, 0.0),
        at + v(-r * 0.6, 0.0, r),
        at + v(r * 0.6, 0.0, r),
        at + v(r, 0.0, 0.0),
    );
    for (a, b) in [(l, tl), (tl, tr), (tr, rr)] {
        part.sheet([a, b, b + deep, a + deep], black);
    }
}

/// A signal on a mast: its lamps from the top, and the height of the lowest one over the ground.
fn signal(lamps: &[Lamp], lowest: f64, stripes: bool) -> Model {
    let n = lamps.len();
    let mut post = Part::new("slup", THINGS);
    let bottom = lowest - 0.35;
    let top = lowest + 0.42 * (n - 1) as f64 + 0.35;
    post.block(v(-0.3, -0.3, -0.6), v(0.3, 0.3, 0.12), paint(cell::CONCRETE));
    let bands = if stripes { 6 } else { 1 };
    for i in 0..bands {
        let z = |k: usize| 0.1 + (bottom - 0.1) * k as f64 / bands as f64;
        let colour = if stripes && i % 2 == 0 {
            cell::RED
        } else {
            cell::LIGHT_GREY
        };
        post.bar(
            v(0.0, 0.0, z(i)),
            v(0.0, 0.0, z(i + 1)),
            (0.075, 0.075),
            8,
            paint(colour),
        );
    }
    post.bar(
        v(0.0, 0.05, bottom - 0.02),
        v(0.0, 0.05, top - 0.1),
        (0.06, 0.06),
        6,
        paint(cell::SIGNAL_GREY),
    );
    let mut head = Part::new("glowica", THINGS);
    head.block(v(-0.30, -0.10, bottom), v(0.30, 0.0, top), paint(cell::BLACK));
    // the white rim behind it
    head.block(
        v(-0.35, -0.04, bottom - 0.05),
        v(0.35, -0.02, top + 0.05),
        paint(cell::WHITE),
    );
    let mut parts = Vec::new();
    for (i, l) in lamps.iter().enumerate() {
        let at = v(0.0, -0.10, lowest + 0.42 * (n - 1 - i) as f64);
        hood(&mut head, at, 0.10);
        lamp(i, at, 0.10, *l, &mut parts);
    }
    if lowest > 2.0 {
        // steps up to the lamps
        for i in 0..((lowest - 0.6) / 0.3) as usize {
            let z = 0.6 + 0.3 * i as f64;
            post.block(v(-0.2, 0.09, z), v(0.2, 0.12, z + 0.03), paint(cell::SIGNAL_GREY));
        }
        for x in [-0.2, 0.2] {
            post.bar(
                v(x, 0.105, 0.3),
                v(x, 0.105, bottom + 0.2),
                (0.02, 0.02),
                4,
                paint(cell::SIGNAL_GREY),
            );
        }
        post.sides(
            v(-0.2, 0.0, bottom - 0.05),
            v(0.2, 0.12, bottom),
            "td",
            paint(cell::SIGNAL_GREY),
        );
    }
    let mut all = vec![post, head];
    all.extend(parts);
    Model::new(all)
}

/// A main signal: green, orange, red, orange and white from the top.
pub fn main_signal() -> Model {
    signal(&[GREEN, ORANGE, RED, ORANGE, WHITE], 3.9, true)
}

/// A distant signal: green and orange.
pub fn distant_signal() -> Model {
    signal(&[GREEN, ORANGE], 4.1, false)
}

/// A shunting signal near the ground: blue and white.
pub fn shunting_signal() -> Model {
    signal(&[BLUE, WHITE], 0.85, false)
}

/// The white triangles before a distant signal: one to three slanted strips.
pub fn approach_board(strips: usize) -> Model {
    let mut p = Part::new("wskaznik", THINGS);
    p.bar(
        v(0.0, 0.03, -0.5),
        v(0.0, 0.03, 1.9),
        (0.04, 0.04),
        6,
        paint(cell::GREY),
    );
    p.block(v(-0.25, -0.02, 0.9), v(0.25, 0.0, 2.0), paint(cell::WHITE));
    for i in 0..strips {
        let z = 1.05 + 0.3 * i as f64;
        p.quad(
            [
                v(-0.25, -0.03, z),
                v(0.25, -0.03, z + 0.18),
                v(0.25, -0.03, z + 0.30),
                v(-0.25, -0.03, z + 0.12),
            ],
            paint(cell::BLACK),
        );
    }
    Model::new(vec![p])
}

/// A sign on a post, `height` metres high and with its middle at `middle`. `both` shows it from behind too.
pub fn board(key: &str, height: f64, middle: f64, both: bool) -> Model {
    let width = height * signs::shape(key);
    let mut post = Part::new("slupek", THINGS);
    let posts: &[f64] = if width > 1.4 { &[-0.38, 0.38] } else { &[0.0] };
    for x in posts {
        let x = x * width;
        post.bar(
            v(x, 0.04, -0.5),
            v(x, 0.04, middle + height * 0.4),
            (0.035, 0.035),
            6,
            paint(cell::GREY),
        );
    }
    let (l, r) = (-width * 0.5, width * 0.5);
    let (b, t) = (middle - height * 0.5, middle + height * 0.5);
    post.sides(
        v(l, -0.01, b),
        v(r, 0.005, t),
        if both { "lrtd" } else { "lrtdf" },
        paint(cell::GREY),
    );
    let mut face = Part::new("tablica", SIGNS);
    face.quad(
        [v(l, -0.012, b), v(r, -0.012, b), v(r, -0.012, t), v(l, -0.012, t)],
        signs::paint(key),
    );
    if both {
        face.quad(
            [v(r, 0.08, b), v(l, 0.08, b), v(l, 0.08, t), v(r, 0.08, t)],
            signs::paint(key),
        );
        post.sides(v(l, 0.07, b), v(r, 0.079, t), "lrtdb", paint(cell::GREY));
    }
    Model::new(vec![post, face])
}

/// How high the contact wire is over the rail foot, and how much higher the wire which carries it is at a mast.
pub const CONTACT: f64 = 5.6 + crate::line::RAIL;
pub const CARRIER: f64 = 1.3;

/// The arm which holds the wires `reach` metres away from a mast at `x`, going to the side of the sign of `reach`.
fn arm(p: &mut Part, x: f64, reach: f64, base: f64) {
    let steel = paint(cell::STEEL);
    let way = reach.signum();
    let (contact, carrier) = (CONTACT + base, CONTACT + CARRIER + base);
    let end = v(x + reach, 0.0, carrier + 0.06);
    let root = v(x + 0.12 * way, 0.0, contact + 0.35);
    p.bar(root, end, (0.035, 0.035), 6, steel);
    p.bar(
        v(x + 0.12 * way, 0.0, carrier + 0.45),
        end,
        (0.02, 0.02),
        4,
        steel,
    );
    // the part which holds the contact wire to the side
    let hold = root + (end - root) * 0.35;
    p.bar(
        hold,
        v(x + reach + 0.1 * way, 0.0, contact + 0.28),
        (0.02, 0.02),
        4,
        steel,
    );
    p.bar(
        v(x + reach - 0.7 * way, 0.0, contact + 0.26),
        v(x + reach, 0.0, contact + 0.01),
        (0.012, 0.012),
        4,
        steel,
    );
    // insulators
    for (a, b) in [
        (root, root + (end - root) * 0.14),
        (
            v(x + 0.12 * way, 0.0, carrier + 0.45),
            v(x + 0.12 * way, 0.0, carrier + 0.45) + (end - v(x + 0.12 * way, 0.0, carrier + 0.45)) * 0.12,
        ),
    ] {
        p.bar(a, b, (0.07, 0.07), 6, paint(cell::BROWN));
    }
}

/// A mast at the left of a track: `x` counts from the axis of the track, `z` from the rail foot. `aside` is where the
/// wires hang.
pub fn mast(aside: f64) -> Model {
    let x = -MAST;
    let mut p = Part::new("slup", THINGS);
    p.block(
        v(x - 0.4, -0.4, -1.6),
        v(x + 0.4, 0.4, 0.0),
        paint(cell::CONCRETE),
    );
    let top = CONTACT + CARRIER + 0.9;
    // two channels with plates between them
    for side in [-0.13, 0.13] {
        p.block(
            v(x + side - 0.03, -0.12, 0.0),
            v(x + side + 0.03, 0.12, top),
            paint(cell::SIGNAL_GREY),
        );
    }
    for i in 0..7 {
        let z = 0.5 + 1.1 * f64::from(i);
        for y in [-0.12, 0.11] {
            p.block(
                v(x - 0.10, y, z),
                v(x + 0.10, y + 0.01, z + 0.25),
                paint(cell::SIGNAL_GREY),
            );
        }
    }
    arm(&mut p, x, MAST + aside, 0.0);
    Model::new(vec![p.within(900.0)])
}

/// How far a mast stands from the axis of its track.
pub const MAST: f64 = 3.0;

/// The bottom and the top of the beam of a gantry.
const BEAM: (f64, f64) = (CONTACT + CARRIER + 0.7, CONTACT + CARRIER + 1.3);

/// A gantry over several tracks, with its posts at `left` and `right` of the axis of track 1.
pub fn gantry(left: f64, right: f64) -> Model {
    let grey = paint(cell::SIGNAL_GREY);
    let mut p = Part::new("bramka", THINGS);
    let (low, high) = BEAM;
    for x in [left, right] {
        p.block(
            v(x - 0.45, -0.45, -1.6),
            v(x + 0.45, 0.45, 0.0),
            paint(cell::CONCRETE),
        );
        for side in [-0.18, 0.18] {
            p.sides(
                v(x + side - 0.04, -0.2, 0.0),
                v(x + side + 0.04, 0.2, high),
                "lrbft",
                grey,
            );
        }
        for k in 0..8 {
            let z = 0.4 + 1.0 * f64::from(k);
            for y in [-0.2, 0.19] {
                p.sides(v(x - 0.14, y, z), v(x + 0.14, y + 0.01, z + 0.25), "bf", grey);
            }
        }
    }
    for y in [-0.22, 0.22] {
        for z in [low, high] {
            p.sides(
                v(left, y - 0.04, z - 0.04),
                v(right, y + 0.04, z + 0.04),
                "bftd",
                grey,
            );
        }
        let n = ((right - left) / 1.2).round();
        for i in 0..n as usize {
            let step = (right - left) / n;
            let x = left + step * i as f64;
            let (a, b) = if i % 2 == 0 { (low, high) } else { (high, low) };
            p.bar(v(x, y, a), v(x + step, y, b), (0.025, 0.025), 3, grey);
        }
    }
    Model::new(vec![p.within(1200.0)])
}

/// What hangs from a gantry and holds the wires of one track, which are at `x` = 0.
pub fn hanger() -> Model {
    let grey = paint(cell::SIGNAL_GREY);
    let mut p = Part::new("wieszak", THINGS);
    let post = -1.3;
    p.sides(
        v(post - 0.05, -0.05, CONTACT + 0.2),
        v(post + 0.05, 0.05, BEAM.0),
        "lrbfd",
        grey,
    );
    let carrier = CONTACT + CARRIER + 0.03;
    p.bar(
        v(post, 0.0, carrier),
        v(0.0, 0.0, carrier),
        (0.03, 0.03),
        5,
        paint(cell::BROWN),
    );
    p.bar(
        v(post, 0.0, CONTACT + 0.3),
        v(0.0, 0.0, CONTACT + 0.01),
        (0.018, 0.018),
        4,
        paint(cell::STEEL),
    );
    Model::new(vec![p.within(600.0)])
}

/// What holds the wires under the ceiling of the tunnel, 1.75 m over the contact wire.
pub fn tunnel_bracket(aside: f64) -> Model {
    let mut p = Part::new("wspornik", THINGS);
    let steel = paint(cell::STEEL);
    let low = CONTACT + 0.45;
    p.block(v(-0.05, -0.05, low), v(0.05, 0.05, 7.05), steel);
    p.bar(
        v(0.0, 0.0, low + 0.05),
        v(aside, 0.0, CONTACT + 0.32),
        (0.03, 0.03),
        5,
        paint(cell::BROWN),
    );
    p.bar(
        v(aside, 0.0, CONTACT + 0.32),
        v(aside, 0.0, CONTACT + 0.01),
        (0.015, 0.015),
        4,
        steel,
    );
    Model::new(vec![p.within(300.0)])
}

/// A buffer stop. Trains come from behind it, along `y`, and touch it at `y` = 0.
pub fn buffer_stop() -> Model {
    let mut p = Part::new("koziol", THINGS);
    let rust = paint(cell::RUST);
    for x in [-0.75, 0.75] {
        // bent rails and their supports
        p.bar(v(x, 0.35, 0.1), v(x, 0.35, 1.45), (0.07, 0.07), 6, rust);
        p.bar(v(x, 1.9, 0.1), v(x, 0.4, 1.2), (0.07, 0.07), 6, rust);
        p.bar(v(x, 0.0, 0.18), v(x, 2.0, 0.18), (0.06, 0.06), 6, rust);
        // the discs for the buffers, 1.05 m over the rail head and 1.75 m apart
        let z = 1.05 + crate::line::RAIL;
        p.bar(
            v(x.signum() * 0.875, 0.3, z),
            v(x.signum() * 0.875, 0.0, z),
            (0.2, 0.2),
            10,
            paint(cell::DARK_GREY),
        );
    }
    p.sides(v(-1.3, 0.2, 1.0), v(1.3, 0.32, 1.45), "lrtdf", paint(cell::RED));
    p.quad(
        [
            v(-1.3, 0.2, 1.0),
            v(1.3, 0.2, 1.0),
            v(1.3, 0.2, 1.45),
            v(-1.3, 0.2, 1.45),
        ],
        things::barrier(),
    );
    Model::new(vec![p])
}

/// The submodel which the events of the crossing turn, and the angle around its `y` when it is down.
pub const BOOM: &str = "ramie";
pub const BOOM_DOWN: f64 = 87.0;

/// A barrier whose boom stands up and comes down to the right, with two red lamps which blink in turns.
pub fn barrier() -> Model {
    let mut post = Part::new("slupek", THINGS);
    post.block(v(-0.35, -0.3, -0.5), v(0.35, 0.3, 0.1), paint(cell::CONCRETE));
    post.block(v(-0.2, 0.06, 0.1), v(0.2, 0.36, 1.15), paint(cell::YELLOW));
    post.bar(
        v(-0.45, 0.2, -0.3),
        v(-0.45, 0.2, 3.1),
        (0.05, 0.05),
        8,
        paint(cell::LIGHT_GREY),
    );
    // the crossed boards
    for way in [-1.0, 1.0] {
        let (dx, dz) = (0.45, 0.22 * way);
        let c = v(-0.45, 0.12 - 0.01 * way, 2.85);
        let up = v(-0.06 * way, 0.0, 0.11);
        for (inset, colour, y) in [(0.0, cell::WHITE, 0.0), (0.24, cell::RED, -0.004)] {
            let k = 1.0 - inset;
            let u = up * k;
            let (a, b) = (v(-dx * k, y, -dz * k), v(dx * k, y, dz * k));
            post.sheet([c + a - u, c + b - u, c + b + u, c + a + u], paint(colour));
        }
    }
    let mut sign = Part::new("tablica", SIGNS);
    sign.quad(
        [
            v(-0.7, 0.13, 1.5),
            v(-0.2, 0.13, 1.5),
            v(-0.2, 0.13, 1.95),
            v(-0.7, 0.13, 1.95),
        ],
        signs::paint("PRZEJAZD"),
    );
    post.block(v(-0.8, 0.12, 2.08), v(-0.1, 0.16, 2.42), paint(cell::BLACK));
    let mut parts = vec![post, sign];
    for (i, x) in [-0.62, -0.28].into_iter().enumerate() {
        lamp(i, v(x, 0.12, 2.25), 0.11, RED, &mut parts);
    }
    let mut boom = Part::moving(BOOM, THINGS, Pivot::at(v(0.0, 0.0, 0.95)));
    let along = |z: f64| v(0.0, 0.0, 0.95 + z);
    boom.block(v(-0.08, -0.05, 0.25), v(0.08, 0.05, 0.95), paint(cell::DARK_GREY));
    for i in 0..5 {
        let (a, b) = (0.9 * f64::from(i), 0.9 * f64::from(i + 1));
        let colour = if i % 2 == 0 { cell::RED } else { cell::WHITE };
        boom.bar(along(a), along(b), (0.05, 0.05), 6, paint(colour));
    }
    parts.push(boom);
    Model::new(parts)
}

/// The housing of the bell and the relays beside the crossing.
pub fn relay_box() -> Model {
    let mut p = Part::new("szafa", THINGS);
    p.block(v(-0.7, -0.45, -0.4), v(0.7, 0.45, 0.1), paint(cell::CONCRETE));
    p.sides(
        v(-0.6, -0.35, 0.1),
        v(0.6, 0.35, 1.5),
        "lrft",
        paint(cell::LIGHT_GREY),
    );
    p.quad(
        [
            v(-0.6, -0.35, 0.1),
            v(0.6, -0.35, 0.1),
            v(0.6, -0.35, 1.5),
            v(-0.6, -0.35, 1.5),
        ],
        things::cabinet(),
    );
    Model::new(vec![p])
}

/// The motor and the rods beside the points of a turnout, at the left of its track.
pub fn point_machine() -> Model {
    let mut p = Part::new("naped", THINGS);
    p.block(v(-2.1, 0.3, 0.02), v(-1.35, 0.95, 0.30), paint(cell::SIGNAL_GREY));
    p.bar(
        v(-1.4, 0.5, 0.1),
        v(0.7, 0.5, 0.1),
        (0.02, 0.02),
        4,
        paint(cell::STEEL),
    );
    p.bar(
        v(-1.4, 0.75, 0.1),
        v(0.7, 0.75, 0.1),
        (0.02, 0.02),
        4,
        paint(cell::STEEL),
    );
    Model::new(vec![p.within(200.0)])
}

/// The plate with the name of a signal, and nothing else.
pub fn plate(key: &str) -> Model {
    let mut face = Part::new("tabliczka", SIGNS);
    let paint = signs::paint(key);
    face.quad(
        [
            v(-0.2, -0.1, 2.6),
            v(0.2, -0.1, 2.6),
            v(0.2, -0.1, 3.0),
            v(-0.2, -0.1, 3.0),
        ],
        paint,
    );
    let mut back = Part::new("tyl", THINGS);
    back.sides(
        v(-0.2, -0.099, 2.6),
        v(0.2, -0.08, 3.0),
        "f",
        Paint::Cell(cell::GREY),
    );
    Model::new(vec![face, back])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signals_have_a_lit_and_a_dark_lens_for_every_lamp() {
        for (m, n) in [(main_signal(), 5), (distant_signal(), 2), (shunting_signal(), 2)] {
            for i in 0..n {
                for name in [format!("Light_On{i:02}"), format!("Light_Off{i:02}")] {
                    assert_eq!(m.parts.iter().filter(|p| p.name == name).count(), 1, "{name}");
                }
            }
        }
    }

    #[test]
    fn arms_reach_the_wires() {
        for aside in [-0.25, 0.25] {
            let m = mast(aside);
            let found = m.parts[0]
                .triangles
                .iter()
                .flat_map(|t| t.corners)
                .any(|c| (c.at - v(aside, 0.0, CONTACT + 0.01)).length() < 0.02);
            assert!(found);
        }
    }

    #[test]
    fn the_boom_is_long_enough_for_the_road() {
        let boom = barrier().parts.into_iter().find(|p| p.name == BOOM).unwrap();
        let top = boom
            .triangles
            .iter()
            .flat_map(|t| t.corners)
            .map(|c| c.at.z)
            .fold(0.0, f64::max);
        assert!(top > 5.0);
    }
}
