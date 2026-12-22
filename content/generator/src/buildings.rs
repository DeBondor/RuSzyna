// SPDX-License-Identifier: MPL-2.0
//! Models of the stations and of what stands around them: platforms, the footbridge, buildings, lamps, trees.

use crate::line::RAIL;
use crate::math::{V3, cos, rad, sin, v};
use crate::mesh::{Model, Paint, Part, Pivot, Wall};
use crate::palette::{cell, paint};
use crate::signs;
use crate::textures::things;
use crate::trackside::{SIGNS, THINGS, spot};

/// The top of a platform over the rail foot: 0.55 m over the rail head.
pub const PLATFORM: f64 = 0.55 + RAIL;
/// From the axis of the track to the edge of the platform, and to its back.
pub const EDGE: f64 = 1.7;
pub const BACK: f64 = 7.0;
/// The length of one module of a platform.
pub const MODULE: f64 = 30.0;
/// The ground at a station, from the rail foot.
const GROUND: f64 = crate::terrain::FORMATION;

/// How far the deck of the footbridge is over the rail foot. The wires go under it.
pub const DECK: f64 = 7.35 + RAIL;
/// Where the footbridge begins at the left of track 1 and ends on the platform.
pub const BRIDGE: (f64, f64) = (-15.6, 6.7);
const STEP: (f64, f64) = (0.30, 0.17);

/// A module of a platform, whose edge is at `x` = 0 and which goes from `y` = 0 forward. `z` counts from the rail foot.
pub fn platform() -> Model {
    let wide = BACK - EDGE;
    let mut top = Part::new("plyty", "testowo/plyty");
    top.quad(
        [
            v(0.55, 0.0, PLATFORM),
            v(wide, 0.0, PLATFORM),
            v(wide, MODULE, PLATFORM),
            v(0.55, MODULE, PLATFORM),
        ],
        Paint::Tile(2.0),
    );
    let mut p = Part::new("krawedz", THINGS);
    // the edge, the line nobody should cross while a train passes, and the wall under them
    for (a, b, colour) in [(0.0, 0.4, cell::CONCRETE), (0.4, 0.55, cell::YELLOW)] {
        p.quad(
            [
                v(a, 0.0, PLATFORM),
                v(b, 0.0, PLATFORM),
                v(b, MODULE, PLATFORM),
                v(a, MODULE, PLATFORM),
            ],
            paint(colour),
        );
    }
    p.sides(
        v(0.0, 0.0, PLATFORM - 0.16),
        v(wide, MODULE, PLATFORM),
        "lrd",
        paint(cell::CONCRETE),
    );
    let mut wall = Part::new("sciana", "testowo/beton");
    wall.sides(
        v(0.12, 0.0, GROUND - 0.4),
        v(wide - 0.05, MODULE, PLATFORM - 0.1),
        "lr",
        Paint::Tile(2.0),
    );
    Model::new(vec![top, p, wall])
}

/// Steps up along `y` from `from`, `wide` metres to the right of it, with closed sides.
fn steps(p: &mut Part, from: V3, wide: f64, count: usize, rise: f64, solid: bool) {
    let (run, colour) = (STEP.0, paint(cell::CONCRETE));
    for i in 0..count {
        let (y, z) = (from.y + run * i as f64, from.z + rise * i as f64);
        let bottom = if solid { from.z - 0.3 } else { z - 0.12 };
        let end = if i + 1 == count || !solid { "lrbtf" } else { "lrbt" };
        p.sides(
            v(from.x, y, bottom),
            v(from.x + wide, y + run + if solid { 0.0 } else { 0.03 }, z + rise),
            end,
            colour,
        );
        if !solid {
            p.sides(
                v(from.x, y, bottom),
                v(from.x + wide, y + run + 0.03, z + rise),
                "d",
                paint(cell::GREY),
            );
        }
    }
}

/// A railing from `a` to `b`, which are on the floor: a rail at 1.1 m and bars.
fn railing(p: &mut Part, a: V3, b: V3, colour: u8) {
    let up = v(0.0, 0.0, 1.1);
    p.bar(a + up, b + up, (0.03, 0.03), 6, paint(colour));
    let middle = v(0.0, 0.0, 0.55);
    p.bar(a + middle, b + middle, (0.015, 0.015), 4, paint(colour));
    let n = ((b - a).length() / 1.5).ceil().max(1.0) as usize;
    for i in 0..=n {
        let at = a + (b - a) * (i as f64 / n as f64);
        p.bar(at, at + up, (0.025, 0.025), 4, paint(colour));
    }
}

/// The end of a platform, which goes back from `y` = 0: steps to the ground beside the building side, closed towards the
/// track. `mirrored` is the end on the other side, for a model turned by half a turn.
pub fn platform_end(mirrored: bool) -> Model {
    let wide = BACK - EDGE;
    let side = |x: f64| if mirrored { wide - x } else { x };
    let count = 5;
    // the last step up is the platform itself
    let rise = (PLATFORM - GROUND) / (count + 1) as f64;
    let mut p = Part::new("schody", THINGS);
    let start = -STEP.0 * count as f64;
    let left = side(wide - 2.4).min(side(wide - 0.4));
    steps(&mut p, v(left, start, GROUND), 2.0, count, rise, true);
    // the wall beside the steps
    let mut wall = Part::new("sciana", "testowo/beton");
    wall.quad(
        [
            v(0.05, 0.0, GROUND - 0.4),
            v(wide - 0.05, 0.0, GROUND - 0.4),
            v(wide - 0.05, 0.0, PLATFORM - 0.1),
            v(0.05, 0.0, PLATFORM - 0.1),
        ],
        Paint::Tile(2.0),
    );
    p.quad(
        [
            v(0.0, 0.0, PLATFORM - 0.16),
            v(wide, 0.0, PLATFORM - 0.16),
            v(wide, 0.0, PLATFORM),
            v(0.0, 0.0, PLATFORM),
        ],
        paint(cell::CONCRETE),
    );
    let top = |x: f64| v(side(x), 0.05, PLATFORM);
    railing(&mut p, top(0.7), top(wide - 2.5), cell::YELLOW);
    for x in [left, left + 2.0] {
        railing(&mut p, v(x, start, GROUND), v(x, 0.0, PLATFORM), cell::YELLOW);
    }
    Model::new(vec![p, wall])
}

/// The footbridge at station A: from the platform over all tracks. `y` = 0 is its middle; both stairs go down backward.
pub fn footbridge() -> Model {
    let steel = paint(cell::SIGNAL_GREY);
    let mut p = Part::new("kladka", THINGS);
    let mut deck = Part::new("pomost", "testowo/plyty");
    let (l, r) = BRIDGE;
    deck.quad(
        [
            v(l, -1.0, DECK),
            v(r, -1.0, DECK),
            v(r, 1.0, DECK),
            v(l, 1.0, DECK),
        ],
        Paint::Tile(2.0),
    );
    p.sides(
        v(l, -1.0, DECK - 0.18),
        v(r, 1.0, DECK),
        "lrbfd",
        paint(cell::CONCRETE),
    );
    for y in [-1.0, 0.9] {
        p.block(v(l, y, DECK - 0.55), v(r, y + 0.1, DECK - 0.12), steel);
    }
    // the stairs: two flights with a landing; the platform is higher than the ground on the other side
    let ends = [(l, GROUND), (r - 2.0, PLATFORM)];
    for (x, bottom) in ends {
        let count = ((DECK - bottom) / STEP.1).round() as usize;
        let rise = (DECK - bottom) / count as f64;
        let half = count / 2;
        let upper = -1.0 - STEP.0 * (count - half - 1) as f64;
        let middle = bottom + rise * half as f64;
        steps(&mut p, v(x, upper, middle), 2.0, count - half - 1, rise, false);
        let landing = upper - 1.5;
        p.block(
            v(x, landing, middle - 0.15),
            v(x + 2.0, upper + 0.03, middle),
            paint(cell::CONCRETE),
        );
        let lower = landing - STEP.0 * (half - 1) as f64;
        steps(&mut p, v(x, lower, bottom), 2.0, half - 1, rise, false);
        for (side, inner) in [(x + 0.03, 1.0), (x + 1.97, -1.0)] {
            let foot = |y: f64, z: f64| v(side, y, z);
            railing(&mut p, foot(lower, bottom), foot(landing, middle), cell::GREEN);
            railing(&mut p, foot(landing, middle), foot(upper, middle), cell::GREEN);
            railing(&mut p, foot(upper, middle), foot(-1.0, DECK), cell::GREEN);
            // the beams under the steps
            let beam = |a: V3, b: V3, p: &mut Part| {
                let (x0, x1) = if inner > 0.0 {
                    (side - 0.03, side + 0.05)
                } else {
                    (side - 0.05, side + 0.03)
                };
                let down = v(0.0, 0.0, -0.30);
                let at = |x: f64, q: V3| v(x, q.y, q.z);
                p.sheet([at(x0, a) + down, at(x0, b) + down, at(x0, b), at(x0, a)], steel);
                p.sheet([at(x1, a) + down, at(x1, b) + down, at(x1, b), at(x1, a)], steel);
                p.quad(
                    [
                        at(x0, a) + down,
                        at(x0, b) + down,
                        at(x1, b) + down,
                        at(x1, a) + down,
                    ],
                    steel,
                );
            };
            beam(foot(lower, bottom + 0.05), foot(landing, middle), &mut p);
            beam(foot(upper, middle), foot(-1.0, DECK - rise), &mut p);
        }
        // posts under the landing and the deck
        for y in [landing + 0.1, upper - 0.1] {
            for dx in [0.1, 1.9] {
                p.bar(
                    v(x + dx, y, bottom - 0.5),
                    v(x + dx, y, middle - 0.1),
                    (0.07, 0.07),
                    6,
                    steel,
                );
            }
        }
        for y in [-0.85, 0.85] {
            for dx in [0.15, 1.85] {
                p.bar(
                    v(x + dx, y, bottom - 0.5),
                    v(x + dx, y, DECK - 0.15),
                    (0.11, 0.11),
                    8,
                    steel,
                );
            }
        }
    }
    let at = |x: f64, y: f64| v(x, y, DECK);
    railing(&mut p, at(l, 0.97), at(r, 0.97), cell::GREEN);
    railing(&mut p, at(l + 2.0, -0.97), at(r - 2.0, -0.97), cell::GREEN);
    railing(&mut p, at(l + 0.03, -1.0), at(l + 0.03, 1.0), cell::GREEN);
    railing(&mut p, at(r - 0.03, -1.0), at(r - 0.03, 1.0), cell::GREEN);
    // plates which keep hands away from the wires
    for x in [-7.0, -2.0] {
        for y in [-1.0, 1.0] {
            let c = |x: f64, z: f64| v(x, y, DECK + z);
            p.sheet(
                [c(x, 0.1), c(x + 4.0, 0.1), c(x + 4.0, 1.9), c(x, 1.9)],
                paint(cell::LIGHT_GREY),
            );
        }
    }
    let mut sign = Part::new("tablica", SIGNS);
    sign.sheet(
        [
            v(-1.2, -1.02, DECK + 0.6),
            v(1.2, -1.02, DECK + 0.6),
            v(1.2, -1.02, DECK + 1.8),
            v(-1.2, -1.02, DECK + 1.8),
        ],
        signs::paint("NAPIECIE"),
    );
    Model::new(vec![p, deck, sign])
}

/// What a house looks like.
#[derive(Clone, Copy, Debug)]
pub struct House {
    pub wide: f64,
    pub deep: f64,
    pub floors: usize,
    pub walls: u8,
    /// Where the door is, from the left end.
    pub door: f64,
}

/// A house whose front is at the back of the model (`y` = 0) and looks back along `y`; `x` = 0 is its middle.
pub fn house(h: &House) -> Model {
    let storey = 3.0;
    let height = 0.4 + storey * h.floors as f64;
    let (l, r) = (-h.wide * 0.5, h.wide * 0.5);
    let mut p = Part::new("dom", THINGS);
    let bands = [(0.0, paint(cell::PLINTH)), (2.4, paint(h.walls))];
    let up = v(0.0, 0.0, height + 2.0);
    let mut side = |corner: V3, across: V3| {
        p.wall(&Wall {
            corner,
            across,
            up,
            openings: &[],
            bands: &bands,
            reveal: 0.0,
            frame: paint(h.walls),
        });
    };
    // the walls go two metres into the ground, for slopes
    side(v(l, 0.0, -2.0), v(h.wide, 0.0, 0.0));
    side(v(r, 0.0, -2.0), v(0.0, h.deep, 0.0));
    side(v(r, h.deep, -2.0), v(-h.wide, 0.0, 0.0));
    side(v(l, h.deep, -2.0), v(0.0, -h.deep, 0.0));
    let ridge = height + h.deep * 0.42;
    let middle = h.deep * 0.5;
    p.tri(
        [v(r, 0.0, height), v(r, h.deep, height), v(r, middle, ridge)],
        paint(h.walls),
    );
    p.tri(
        [v(l, h.deep, height), v(l, 0.0, height), v(l, middle, ridge)],
        paint(h.walls),
    );
    let mut roof = Part::new("dach", "testowo/dachowka");
    let out = 0.45;
    let drop = out * 0.84;
    for (y0, lean) in [(-out, 1.0), (h.deep + out, -1.0)] {
        let (a, b) = (v(l - out, y0, height - drop), v(r + out, y0, height - drop));
        let (c, d) = (v(r + out, middle, ridge), v(l - out, middle, ridge));
        let q = if lean > 0.0 { [a, b, c, d] } else { [b, a, d, c] };
        roof.quad(q, Paint::Tile(2.4));
        let down = v(0.0, 0.0, -0.12);
        let under = [q[1] + down, q[0] + down, q[3] + down, q[2] + down];
        p.quad(under, paint(cell::DARK_BROWN));
        p.quad([q[0] + down, q[1] + down, q[1], q[0]], paint(cell::BROWN));
        p.quad([q[1] + down, q[2] + down, q[2], q[1]], paint(cell::BROWN));
        p.quad([q[3] + down, q[0] + down, q[0], q[3]], paint(cell::BROWN));
    }
    // windows and doors lie on the walls
    let pane = |p: &mut Part, at: V3, across: V3, size: (f64, f64), picture: Paint| {
        let out = across.cross(v(0.0, 0.0, 1.0)).unit() * 0.03;
        let (w, t) = (across.unit() * (size.0 * 0.5), v(0.0, 0.0, size.1));
        p.quad(
            [at - w + out, at + w + out, at + w + t + out, at - w + t + out],
            picture,
        );
    };
    let (ahead, back) = (v(1.0, 0.0, 0.0), v(-1.0, 0.0, 0.0));
    let count = ((h.wide - 1.2) / 2.6).floor().max(1.0) as usize;
    let pitch = h.wide / count as f64;
    for floor in 0..h.floors {
        let z = 1.3 + storey * floor as f64;
        for i in 0..count {
            let x = l + pitch * (i as f64 + 0.5);
            if floor > 0 || (x - l - h.door).abs() > 1.4 {
                pane(&mut p, v(x, 0.0, z), ahead, (1.1, 1.45), things::window());
            }
            pane(&mut p, v(x, h.deep, z), back, (1.1, 1.45), things::window());
        }
        for (x, across) in [(r, v(0.0, 1.0, 0.0)), (l, v(0.0, -1.0, 0.0))] {
            pane(&mut p, v(x, middle, z), across, (1.1, 1.45), things::window());
        }
    }
    let door = l + h.door;
    pane(&mut p, v(door, 0.0, 0.42), ahead, (1.05, 2.1), things::door());
    p.block(
        v(door - 0.9, -1.0, -0.6),
        v(door + 0.9, 0.0, 0.20),
        paint(cell::CONCRETE),
    );
    p.block(
        v(door - 0.9, -0.6, 0.2),
        v(door + 0.9, 0.0, 0.40),
        paint(cell::CONCRETE),
    );
    let chimney = v(r - h.wide * 0.3, middle + 0.4, ridge);
    let mut brick = Part::new("komin", "testowo/cegla");
    brick.block(
        chimney - v(0.35, 0.3, 1.4),
        chimney + v(0.35, 0.3, 0.9),
        Paint::Tile(1.0),
    );
    Model::new(vec![p.within(1500.0), roof.within(1500.0), brick.within(700.0)])
}

/// The building of a station. Its front, with a canopy, looks back along `y` at the platform, whose top is `z` = 0.
pub fn station(name: &str) -> Model {
    let mut model = house(&House {
        wide: 22.0,
        deep: 9.0,
        floors: 2,
        walls: cell::PLASTER_WARM,
        door: 11.0,
    });
    let mut p = Part::new("wiata", THINGS);
    // the canopy
    p.block(v(-9.0, -3.2, 3.25), v(9.0, 0.0, 3.4), paint(cell::GREEN));
    p.sides(
        v(-9.05, -3.25, 3.1),
        v(9.05, 0.0, 3.45),
        "lrb",
        paint(cell::CREAM),
    );
    for i in 0..4 {
        let x = -8.4 + 5.6 * f64::from(i);
        p.bar(
            v(x, -2.8, -1.0),
            v(x, -2.8, 3.25),
            (0.08, 0.08),
            8,
            paint(cell::GREEN),
        );
        p.bar(
            v(x, -2.8, 2.6),
            v(x, -2.0, 3.25),
            (0.04, 0.04),
            5,
            paint(cell::GREEN),
        );
    }
    // the main door between two others
    for (x, picture) in [
        (0.0, things::glass_door()),
        (-5.9, things::glass_door()),
        (5.9, things::door()),
    ] {
        let half = if x == 0.0 { 0.9 } else { 0.6 };
        p.quad(
            [
                v(x - half, -0.06, 0.41),
                v(x + half, -0.06, 0.41),
                v(x + half, -0.06, 2.75),
                v(x - half, -0.06, 2.75),
            ],
            picture,
        );
    }
    let mut signs_part = Part::new("tablice", SIGNS);
    let mut sign = |key: &str, x: f64, z: f64, tall: f64, y: f64| {
        let half = tall * signs::shape(key) * 0.5;
        signs_part.quad(
            [
                v(x - half, y, z),
                v(x + half, y, z),
                v(x + half, y, z + tall),
                v(x - half, y, z + tall),
            ],
            signs::paint(key),
        );
    };
    sign(name, 0.0, 3.6, 0.9, -3.27);
    sign("POCZEKALNIA", 2.2, 2.15, 0.45, -0.06);
    sign("KASA", -4.5, 2.15, 0.45, -0.06);
    sign("WC", 7.4, 2.15, 0.45, -0.06);
    sign("ROZKLAD", -2.4, 2.0, 0.4, -0.06);
    sign("PLAN", -2.4, 1.1, 0.8, -0.06);
    model.parts.extend([p, signs_part]);
    // the clock on the front, whose hands the game moves
    let at = v(8.0, -0.05, 4.95);
    let mut face = Part::new("tarcza", THINGS);
    let q = |half: f64, y: f64| {
        [
            at + v(-half, y, -half),
            at + v(half, y, -half),
            at + v(half, y, half),
            at + v(-half, y, half),
        ]
    };
    face.quad(q(0.55, -0.05), things::clock());
    face.sides(
        at + v(-0.55, -0.049, -0.55),
        at + v(0.55, 0.05, 0.55),
        "lrtd",
        paint(cell::GREY),
    );
    model.parts.push(face);
    model.parts.extend(clock_hands(at + v(0.0, -0.06, 0.0), 0.42));
    model
}

/// The hands of a clock which looks back along `y`. They turn around their own `y`, from the top.
pub fn clock_hands(at: V3, long: f64) -> Vec<Part> {
    let mut out = Vec::new();
    for (name, length, thick, y) in [("ClockHhand", 0.62, 0.09, 0.0), ("ClockMhand", 0.95, 0.06, -0.01)] {
        let c = at + v(0.0, y, 0.0);
        let mut hand = Part::moving(name, THINGS, Pivot::at(c));
        let (w, l) = (thick * long * 0.5, length * long);
        hand.quad(
            [
                c + v(-w, 0.0, -l * 0.15),
                c + v(w, 0.0, -l * 0.15),
                c + v(w, 0.0, l),
                c + v(-w, 0.0, l),
            ],
            paint(cell::BLACK),
        );
        out.push(hand);
    }
    out
}

/// A shed for goods, with a ramp in front.
pub fn goods_shed() -> Model {
    let (w, d, h) = (16.0, 8.0, 4.2);
    let mut wall = Part::new("sciany", "testowo/cegla");
    wall.sides(v(-w * 0.5, 0.0, -1.0), v(w * 0.5, d, h), "lrbf", Paint::Tile(1.0));
    let mut p = Part::new("magazyn", THINGS);
    let (l, r, m, top) = (-w * 0.5, w * 0.5, d * 0.5, h + 1.6);
    p.tri([v(r, 0.0, h), v(r, d, h), v(r, m, top)], paint(cell::BROWN));
    p.tri([v(l, d, h), v(l, 0.0, h), v(l, m, top)], paint(cell::BROWN));
    let slope = 1.6 / m;
    for (y, turn) in [(-1.4, false), (d + 0.4, true)] {
        let out = if turn { 0.4 } else { 1.4 };
        let z = h - out * slope;
        let (a, b, c, e) = (
            v(l - 0.4, y, z),
            v(r + 0.4, y, z),
            v(r + 0.4, m, top),
            v(l - 0.4, m, top),
        );
        p.sheet(
            if turn { [b, a, e, c] } else { [a, b, c, e] },
            paint(cell::DARK_GREY),
        );
    }
    p.block(v(l, -2.0, -1.0), v(r, 0.0, 0.75), paint(cell::CONCRETE));
    for x in [-4.0, 4.0] {
        p.quad(
            [
                v(x - 1.4, -0.03, 0.75),
                v(x + 1.4, -0.03, 0.75),
                v(x + 1.4, -0.03, 3.4),
                v(x - 1.4, -0.03, 3.4),
            ],
            things::gate(),
        );
    }
    p.quad(
        [
            v(l, -2.01, 0.55),
            v(r, -2.01, 0.55),
            v(r, -2.01, 0.75),
            v(l, -2.01, 0.75),
        ],
        things::danger(),
    );
    // a few crates
    for (x, y, s) in [(-1.2, -1.0, 0.8), (-0.3, -0.9, 0.6), (0.9, -1.1, 0.9)] {
        p.block(v(x, y, 0.75), v(x + s, y + s, 0.75 + s), paint(cell::WOOD));
    }
    Model::new(vec![wall, p])
}

/// The substation which feeds the wires.
pub fn substation() -> Model {
    let mut wall = Part::new("sciany", "testowo/cegla");
    wall.sides(v(-6.0, 0.0, -1.5), v(6.0, 7.0, 4.6), "lrbf", Paint::Tile(1.0));
    let mut p = Part::new("podstacja", THINGS);
    p.block(v(-6.3, -0.3, 4.6), v(6.3, 7.3, 4.9), paint(cell::DARK_GREY));
    for x in [-3.5, 0.0, 3.5] {
        let z = [
            v(x - 1.0, -0.03, 0.1),
            v(x + 1.0, -0.03, 0.1),
            v(x + 1.0, -0.03, 2.4),
            v(x - 1.0, -0.03, 2.4),
        ];
        p.quad(z, things::cabinet());
        for k in [-0.5, 0.0, 0.5] {
            p.bar(
                v(x + k, 1.0, 4.9),
                v(x + k, 1.0, 5.7),
                (0.09, 0.05),
                6,
                paint(cell::BROWN),
            );
        }
    }
    let mut sign = Part::new("tablice", SIGNS);
    for (key, x) in [("PODSTACJA", -1.75), ("NAPIECIE", 1.75)] {
        sign.quad(
            [
                v(x - 0.7, -0.04, 2.6),
                v(x + 0.7, -0.04, 2.6),
                v(x + 0.7, -0.04, 3.3),
                v(x - 0.7, -0.04, 3.3),
            ],
            signs::paint(key),
        );
    }
    Model::new(vec![wall, p, sign])
}

/// A lamp on a post, whose light goes on in the dark.
pub fn lamp(height: f64) -> Model {
    let mut p = Part::new("latarnia", THINGS);
    p.bar(
        v(0.0, 0.0, -0.4),
        v(0.0, 0.0, height),
        (0.08, 0.05),
        8,
        paint(cell::GREEN),
    );
    p.bar(
        v(0.0, 0.0, height - 0.1),
        v(-0.9, 0.0, height + 0.12),
        (0.04, 0.03),
        6,
        paint(cell::GREEN),
    );
    let head = v(-1.15, 0.0, height + 0.1);
    p.sides(
        head - v(0.38, 0.14, 0.0),
        head + v(0.38, 0.14, 0.12),
        "lrbft",
        paint(cell::GREEN),
    );
    let glass = |part: &mut Part, colour| {
        part.sides(
            head - v(0.34, 0.11, 0.05),
            head + v(0.34, 0.11, 0.0),
            "lrbfd",
            paint(colour),
        );
    };
    let mut on = Part::new("Light_On00", THINGS).shining();
    glass(&mut on, cell::WARM_LIGHT);
    let mut off = Part::new("Light_Off00", THINGS);
    glass(&mut off, cell::LIGHT_GREY);
    let light = spot(
        "swiatlo00",
        head - v(0.0, 0.0, 0.08),
        v(0.0, 0.0, -1.0),
        [255, 214, 150],
        22.0,
        150.0,
    )
    .child_of("Light_On00");
    Model::new(vec![p, on, off, light])
}

/// A bench with a back; whoever sits on it looks back along `y`.
pub fn bench() -> Model {
    let mut p = Part::new("lawka", THINGS);
    for x in [-0.75, 0.75] {
        p.block(
            v(x - 0.04, 0.0, 0.0),
            v(x + 0.04, 0.45, 0.42),
            paint(cell::DARK_GREY),
        );
        p.block(
            v(x - 0.04, 0.42, 0.0),
            v(x + 0.04, 0.50, 0.88),
            paint(cell::DARK_GREY),
        );
    }
    for i in 0..3 {
        let y = 0.01 + 0.14 * f64::from(i);
        p.block(v(-0.95, y, 0.42), v(0.95, y + 0.12, 0.46), paint(cell::WOOD));
    }
    for z in [0.56, 0.74] {
        p.block(v(-0.95, 0.38, z), v(0.95, 0.42, z + 0.12), paint(cell::WOOD));
    }
    Model::new(vec![p.within(400.0)])
}

/// A bin for litter.
pub fn bin() -> Model {
    let mut p = Part::new("kosz", THINGS);
    p.bar(
        v(0.0, 0.0, 0.0),
        v(0.0, 0.0, 0.75),
        (0.17, 0.21),
        8,
        paint(cell::GREEN),
    );
    p.bar(
        v(0.0, 0.0, 0.75),
        v(0.0, 0.0, 0.8),
        (0.23, 0.23),
        8,
        paint(cell::DARK_GREY),
    );
    Model::new(vec![p.within(300.0)])
}

/// A shelter with a glass wall and a bench, open towards the track (back along `y`).
pub fn shelter() -> Model {
    let mut p = Part::new("wiata", THINGS);
    let green = paint(cell::GREEN);
    for (x, y) in [(-2.4, 0.1), (2.4, 0.1), (-2.4, 1.6), (2.4, 1.6)] {
        p.block(v(x - 0.04, y - 0.04, 0.0), v(x + 0.04, y + 0.04, 2.35), green);
    }
    p.block(v(-2.7, -0.3, 2.35), v(2.7, 1.9, 2.45), paint(cell::DARK_GREY));
    p.block(v(-2.4, 1.57, 0.1), v(2.4, 1.63, 0.18), green);
    let mut glass = Part::new("szyby", THINGS).glass();
    glass.sheet(
        [
            v(-2.36, 1.6, 0.2),
            v(2.36, 1.6, 0.2),
            v(2.36, 1.6, 2.3),
            v(-2.36, 1.6, 2.3),
        ],
        paint(cell::BLUE),
    );
    let mut seat = Part::new("lawka", THINGS);
    let bench = bench();
    for part in &bench.parts {
        seat.add_moved(part, &Pivot::at(v(0.0, 1.0, 0.0)));
    }
    Model::new(vec![p, seat, glass])
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn highest(m: &Model) -> f64 {
        m.parts
            .iter()
            .flat_map(|p| &p.triangles)
            .flat_map(|t| t.corners)
            .fold(f64::MIN, |h, c| h.max(c.at.z))
    }

    #[test]
    fn the_steps_reach_the_deck_and_the_platform() {
        // every level surface of the stairs lies one step over another, down to where they begin
        let m = footbridge();
        for bottom in [GROUND, PLATFORM] {
            let mut levels: Vec<f64> = m
                .parts
                .iter()
                .flat_map(|p| &p.triangles)
                .filter(|t| {
                    let c = t.corners.map(|c| c.at);
                    let n = (c[1] - c[0]).cross(c[2] - c[0]).unit();
                    let left = c.iter().all(|q| q.x < 0.0);
                    n.z > 0.99 && (left == (bottom == GROUND)) && c[0].z <= DECK
                })
                .map(|t| t.corners[0].at.z)
                .chain([bottom, DECK])
                .collect();
            levels.sort_by(f64::total_cmp);
            assert!(levels.windows(2).all(|w| w[1] - w[0] < 0.18), "{levels:?}");
        }
    }

    #[test]
    fn houses_are_as_high_as_their_floors() {
        let one = House {
            wide: 9.0,
            deep: 8.0,
            floors: 1,
            walls: cell::PLASTER,
            door: 4.5,
        };
        let two = House { floors: 2, ..one };
        assert!((highest(&house(&two)) - highest(&house(&one)) - 3.0).abs() < 1e-9);
    }
}
