// SPDX-License-Identifier: MPL-2.0
//! What all vehicles have: bogies or axles, buffers, couplers and hoses, the lamps and boards at the end of a train.
//!
//! A vehicle is built with `x` to the right, `y` forward, `z` up from the rail head, and `y` = 0 in the middle.

use crate::math::{V3, v};
use crate::mesh::{Model, Paint, Part, Pivot};
use crate::palette::{cell, paint};
use crate::trackside::spot;

/// The texture of the vehicle itself, which its skin gives.
pub const SKIN: &str = "-1";
/// The height of the buffers and couplers.
const BUFFER: f64 = 1.05;

/// A part of the vehicle with its skin.
pub fn part(name: &str) -> Part {
    Part::new(name, SKIN)
}

/// A part the game moves, with its skin.
pub fn moving(name: &str, pivot: Pivot) -> Part {
    Part::moving(name, SKIN, pivot)
}

/// Adds everything a part has once more, turned by half a turn: the other end of a vehicle whose ends are alike.
pub fn both_ends(p: &mut Part) {
    let mut other = p.clone();
    other.half_turn();
    p.triangles.extend(other.triangles);
}

/// A wheelset. The game turns it around its own `x`, which has to point to the left side for a positive angle to roll it
/// forward.
fn wheelset(number: usize, y: f64, radius: f64) -> Part {
    let at = v(0.0, y, radius);
    let turned = Pivot::facing(at, v(0.0, -1.0, 0.0), v(0.0, 0.0, 1.0));
    let mut p = moving(&format!("wheel{number}"), turned);
    let (wheel, steel, axle) = (paint(cell::WHEEL), paint(cell::STEEL), paint(cell::UNDERFRAME));
    p.lathe(
        at,
        v(1.0, 0.0, 0.0),
        &[(-0.7, 0.085, axle), (0.7, 0.085, axle)],
        6,
    );
    for side in [-1.0, 1.0] {
        // the back with the flange, the tread, the rim, the dished middle and the hub
        let profile = [
            (0.655, 0.0, wheel),
            (0.655, radius + 0.03, steel),
            (0.70, radius, steel),
            (0.835, radius - 0.003, steel),
            (0.835, radius * 0.80, wheel),
            (0.80, radius * 0.26, axle),
            (0.90, radius * 0.22, axle),
            (0.90, 0.0, axle),
        ];
        p.lathe(at, v(side, 0.0, 0.0), &profile, 16);
        // four holes which show that it turns
        for (dy, dz) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
            let c = at + v(side * 0.826, dy * radius * 0.53, dz * radius * 0.53);
            let (a, b) = (v(0.0, side * 0.055, 0.0), v(0.0, 0.0, 0.055));
            p.quad([c - a - b, c + a - b, c + a + b, c - a + b], paint(cell::BLACK));
        }
    }
    p
}

/// A bogie and what is particular about it.
#[derive(Clone, Copy, Debug)]
pub struct Bogie {
    /// Its middle, from the middle of the vehicle.
    pub y: f64,
    /// Between its axles.
    pub base: f64,
    pub radius: f64,
    /// Whether it has motors.
    pub powered: bool,
}

/// The submodels of a bogie: number 1 is the front one with the wheels 1 and 2.
pub fn bogie(number: usize, b: &Bogie) -> Vec<Part> {
    let name = format!("bogie{number}");
    let mut p = moving(&name, Pivot::at(v(0.0, b.y, 0.0)));
    let grey = paint(cell::UNDERFRAME);
    let half = b.base * 0.5;
    let top = b.radius + 0.32;
    for side in [-1.0, 1.0] {
        let x = side * 1.0;
        // the frame dips between the axles, where the big spring stands
        p.block(
            v(x - 0.07, b.y - half - 0.55, top - 0.17),
            v(x + 0.07, b.y - half + 0.35, top),
            grey,
        );
        p.block(
            v(x - 0.07, b.y + half - 0.35, top - 0.17),
            v(x + 0.07, b.y + half + 0.55, top),
            grey,
        );
        p.block(
            v(x - 0.075, b.y - half + 0.3, top - 0.32),
            v(x + 0.075, b.y + half - 0.3, top - 0.1),
            grey,
        );
        for y in [-0.18, 0.18] {
            let foot = v(x, b.y + y, top - 0.12);
            p.bar(
                foot,
                foot + v(0.0, 0.0, 0.32),
                (0.10, 0.10),
                8,
                paint(cell::DARK_GREY),
            );
        }
        for axle in [-half, half] {
            // the box of the axle and its two springs
            let y = b.y + axle;
            p.block(
                v(x - 0.12, y - 0.15, b.radius - 0.14),
                v(x + 0.12, y + 0.15, b.radius + 0.14),
                paint(cell::DARK_GREY),
            );
            for dy in [-0.27, 0.27] {
                let foot = v(x, y + dy, b.radius - 0.08);
                p.bar(
                    foot,
                    v(x, y + dy, top - 0.15),
                    (0.07, 0.07),
                    6,
                    paint(cell::STEEL),
                );
            }
            p.block(
                v(x - 0.05, y - 0.36, b.radius - 0.12),
                v(x + 0.05, y + 0.36, b.radius - 0.05),
                grey,
            );
            // brake blocks
            let shoe = y + axle.signum() * -(b.radius + 0.05);
            p.block(
                v(side * 0.7, shoe - 0.04, b.radius - 0.15),
                v(side * 0.8, shoe + 0.04, b.radius + 0.17),
                paint(cell::RUST),
            );
        }
    }
    p.block(
        v(-0.95, b.y - 0.25, top - 0.30),
        v(0.95, b.y + 0.25, top - 0.05),
        grey,
    );
    for end in [-half - 0.5, half + 0.42] {
        p.block(
            v(-0.95, b.y + end, top - 0.14),
            v(0.95, b.y + end + 0.08, top - 0.02),
            grey,
        );
    }
    if b.powered {
        for axle in [-half, half] {
            let y = b.y + axle * 0.45;
            p.block(
                v(-0.55, y - 0.38, b.radius - 0.32),
                v(0.55, y + 0.38, b.radius + 0.36),
                paint(cell::DARK_GREY),
            );
        }
    }
    let first = 2 * number - 1;
    vec![
        p,
        wheelset(first, b.y + half, b.radius).child_of(&name),
        wheelset(first + 1, b.y - half, b.radius).child_of(&name),
    ]
}

/// The wheels of a wagon with two axles, with their springs in `frame`.
pub fn two_axles(frame: &mut Part, base: f64, radius: f64, floor: f64) -> Vec<Part> {
    let grey = paint(cell::UNDERFRAME);
    for y in [base * 0.5, -base * 0.5] {
        for side in [-1.0, 1.0] {
            let x = side * 1.0;
            for guard in [-0.2, 0.14] {
                frame.block(
                    v(x - 0.03, y + guard, 0.35),
                    v(x + 0.03, y + guard + 0.06, floor - 0.15),
                    grey,
                );
            }
            frame.block(
                v(x - 0.11, y - 0.14, radius - 0.13),
                v(x + 0.11, y + 0.14, radius + 0.13),
                paint(cell::DARK_GREY),
            );
            // the leaves of the spring
            for i in 0..3 {
                let z = radius + 0.15 + 0.04 * f64::from(i);
                let half = 0.30 + 0.17 * f64::from(i);
                frame.block(
                    v(x - 0.05, y - half, z),
                    v(x + 0.05, y + half, z + 0.035),
                    paint(cell::STEEL),
                );
            }
            for end in [-0.7, 0.7] {
                frame.bar(
                    v(x, y + end, floor - 0.12),
                    v(x, y + end * 0.94, radius + 0.25),
                    (0.03, 0.03),
                    5,
                    grey,
                );
            }
        }
    }
    vec![wheelset(1, base * 0.5, radius), wheelset(2, -base * 0.5, radius)]
}

/// What the ends of a vehicle have besides buffers.
#[derive(Clone, Copy, Debug)]
pub struct Ends {
    /// Half of the length over the buffers.
    pub half: f64,
    /// Where the beam with the buffers is.
    pub beam: f64,
    /// Whether there are cables for heating and control too.
    pub cables: bool,
    /// The lamps for the end of the train: how high, and how far from the middle.
    pub lamps: (f64, f64),
}

/// Buffers, couplers, hoses, end lamps and end boards of both ends, by the names the game shows and moves them by.
pub fn ends(e: &Ends) -> Vec<Part> {
    let mut fixed = part("zderzaki");
    let grey = paint(cell::UNDERFRAME);
    for side in [-1.0, 1.0] {
        let x = side * 0.875;
        fixed.bar(
            v(x, e.beam, BUFFER),
            v(x, e.half - 0.28, BUFFER),
            (0.13, 0.11),
            10,
            grey,
        );
        fixed.block(
            v(x - 0.17, e.beam, BUFFER - 0.17),
            v(x + 0.17, e.beam + 0.03, BUFFER + 0.17),
            grey,
        );
    }
    // the hook
    fixed.block(
        v(-0.05, e.beam, BUFFER - 0.09),
        v(0.05, e.beam + 0.22, BUFFER + 0.04),
        paint(cell::STEEL),
    );
    fixed.block(
        v(-0.045, e.beam + 0.18, BUFFER),
        v(0.045, e.beam + 0.24, BUFFER + 0.10),
        paint(cell::STEEL),
    );
    both_ends(&mut fixed);
    let mut out = vec![fixed];
    for (number, sign) in [(1, 1.0), (2, -1.0)] {
        for (name, x) in [("left", -0.875), ("right", 0.875)] {
            out.push(buffer(&format!("buffer_{name}0{number}"), x, e.half, sign));
        }
        out.extend(couplers(number, sign, e));
        out.extend(end_lamps(number, sign, e));
    }
    out
}

fn buffer(name: &str, x: f64, half: f64, sign: f64) -> Part {
    // the game pushes it along its own x, which points out of the vehicle
    let pivot = Pivot::facing(v(x, sign * half, BUFFER), v(-sign, 0.0, 0.0), v(0.0, 0.0, 1.0));
    let mut p = moving(name, pivot);
    let at = |out: f64| v(x, sign * (half + out), BUFFER);
    p.bar(at(-0.5), at(-0.04), (0.075, 0.075), 8, paint(cell::STEEL));
    p.bar(at(-0.04), at(0.0), (0.22, 0.24), 14, paint(cell::DARK_GREY));
    p
}

/// A hose from the beam: hanging down, or curved over to the other vehicle.
fn hose(p: &mut Part, x: f64, z: f64, e: &Ends, sign: f64, joined: bool, colour: Paint) {
    let at = |out: f64, z: f64| v(x, sign * (e.beam + out), z);
    let reach = e.half - e.beam;
    let points = if joined {
        [
            at(0.0, z),
            at(0.12, z),
            at(reach * 0.55, z - 0.32),
            at(reach, z - 0.42),
        ]
    } else {
        [at(0.0, z), at(0.10, z), at(0.16, z - 0.22), at(0.13, z - 0.5)]
    };
    for w in points.windows(2) {
        p.bar(w[0], w[1], (0.028, 0.028), 6, paint(cell::RUBBER));
    }
    p.bar(at(0.0, z), at(0.07, z), (0.04, 0.04), 6, colour);
}

fn couplers(number: usize, sign: f64, e: &Ends) -> Vec<Part> {
    let mut out = Vec::new();
    // the screw coupler: over to the other hook, or hanging
    let steel = paint(cell::STEEL);
    let at = |x: f64, out: f64, z: f64| v(x, sign * (e.beam + out), z);
    let reach = e.half - e.beam;
    let mut on = part(&format!("coupler{number}_on"));
    let mut off = part(&format!("coupler{number}_off"));
    for x in [-0.06, 0.06] {
        on.bar(
            at(x, 0.14, BUFFER - 0.02),
            at(x, reach, BUFFER + 0.02),
            (0.018, 0.018),
            5,
            steel,
        );
        off.bar(
            at(x, 0.14, BUFFER - 0.02),
            at(x, 0.17, BUFFER - 0.32),
            (0.018, 0.018),
            5,
            steel,
        );
        off.bar(
            at(x, 0.17, BUFFER - 0.32),
            at(x, 0.14, BUFFER - 0.55),
            (0.018, 0.018),
            5,
            steel,
        );
    }
    on.bar(
        at(-0.1, reach * 0.6, BUFFER),
        at(0.1, reach * 0.6, BUFFER),
        (0.03, 0.03),
        6,
        steel,
    );
    off.bar(
        at(-0.1, 0.17, BUFFER - 0.32),
        at(0.1, 0.17, BUFFER - 0.32),
        (0.03, 0.03),
        6,
        steel,
    );
    off.bar(
        at(-0.07, 0.14, BUFFER - 0.55),
        at(0.07, 0.14, BUFFER - 0.55),
        (0.02, 0.02),
        5,
        steel,
    );
    out.extend([on, off]);
    // the hose of the brakes is red here, that of the air supply yellow
    for (name, x, colour) in [("cpneumatic", 0.36, cell::RED), ("pneumatic", 0.55, cell::YELLOW)] {
        for joined in [true, false] {
            let state = if joined { "on" } else { "off" };
            let mut p = part(&format!("{name}{number}_{state}"));
            for side in [-sign, sign] {
                hose(&mut p, side * x, BUFFER - 0.18, e, sign, joined, paint(colour));
            }
            out.push(p);
        }
    }
    if e.cables {
        let mut p = part(&format!("cctrl{number}_on"));
        hose(
            &mut p,
            sign * 0.7,
            BUFFER - 0.05,
            e,
            sign,
            true,
            paint(cell::DARK_GREY),
        );
        out.push(p);
    }
    out
}

/// The red lamps and the boards at the end of a train, both hidden until the game shows them.
fn end_lamps(number: usize, sign: f64, e: &Ends) -> Vec<Part> {
    let mut out = Vec::new();
    let (z, x) = e.lamps;
    // 2 is the right one and 3 the left one, seen by somebody inside who looks out of this end
    for (side, which) in [(1.0, 2), (-1.0, 3)] {
        let at = v(sign * side * x, sign * (e.beam + 0.02), z);
        let front = at + v(0.0, sign * 0.05, 0.0);
        let on_name = format!("endsignal{number}{which}_on");
        let mut on = part(&on_name).shining();
        on.bar(at, front, (0.085, 0.085), 10, paint(cell::RED_LAMP));
        let mut off = part(&format!("endsignal{number}{which}_off"));
        off.bar(at, front, (0.085, 0.085), 10, paint(cell::LAMP_OFF));
        let light = spot(
            &format!("czerwone{number}{which}"),
            front + v(0.0, sign * 0.02, 0.0),
            v(0.0, sign, 0.0),
            [255, 40, 30],
            8.0,
            120.0,
        )
        .child_of(&on_name);
        out.extend([on, off, light]);
    }
    let mut boards = part(&format!("endtab{number}_on"));
    for side in [-1.0, 1.0] {
        let c = v(side * x, sign * (e.beam + 0.10), z + 0.32);
        let right = v(-sign * 0.13, 0.0, 0.0);
        let up = v(0.0, 0.0, 0.13);
        // red and white quarters
        for (a, b, colour) in [
            (-1.0, 0.0, cell::RED),
            (0.0, 0.0, cell::WHITE),
            (-1.0, -1.0, cell::WHITE),
            (0.0, -1.0, cell::RED),
        ] {
            let corner = c + right * a + up * b;
            boards.sheet(
                [corner, corner + right, corner + right + up, corner + up],
                paint(colour),
            );
        }
    }
    out.push(boards);
    out
}

/// All corners of a model lie within this distance to the sides, ahead and up.
pub fn extent(m: &Model) -> V3 {
    m.parts
        .iter()
        .flat_map(|p| &p.triangles)
        .flat_map(|t| t.corners)
        .fold(V3::default(), |e, c| {
            v(e.x.max(c.at.x.abs()), e.y.max(c.at.y.abs()), e.z.max(c.at.z))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheels_stand_on_the_rails() {
        let b = Bogie {
            y: 5.0,
            base: 2.5,
            radius: 0.46,
            powered: true,
        };
        for p in bogie(2, &b).iter().filter(|p| p.name.starts_with("wheel")) {
            let tread = p
                .triangles
                .iter()
                .flat_map(|t| t.corners)
                .filter(|c| c.at.x.abs() > 0.69)
                .map(|c| c.at.z)
                .fold(f64::MAX, f64::min);
            // twenty sides are not quite a circle
            assert!(tread.abs() < 0.01, "{tread}");
            assert_eq!(p.pivot.unwrap().x, v(-1.0, 0.0, 0.0));
        }
    }

    #[test]
    fn buffers_move_out_of_the_vehicle() {
        for (sign, name) in [(1.0, "buffer_left01"), (-1.0, "buffer_right02")] {
            let p = buffer(name, 0.875, 8.0, sign);
            assert_eq!(p.pivot.unwrap().x, v(0.0, sign, 0.0));
        }
    }

    #[test]
    fn both_ends_are_alike() {
        let mut p = part("a");
        p.block(v(0.1, 1.0, 0.0), v(0.2, 2.0, 1.0), paint(0));
        both_ends(&mut p);
        assert_eq!(p.triangles.len(), 24);
        assert!(
            p.triangles[12..]
                .iter()
                .all(|t| t.corners[0].at.y < 0.0 && t.corners[0].at.x < 0.0)
        );
    }
}
