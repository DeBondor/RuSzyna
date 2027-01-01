// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_lattice.h, world/powerline_lattice.cpp,
// world/powerline_model.cpp (buildTower)
//! The lattice towers of lines of high voltage: a body of four legs with crossed bars, narrower towards its top, arms for the phases
//! and a peak or two horns for the earth wires, or a portal with a window under its beam. REF has none: this follows entry 206 of the
//! newer original.
//!
//! A suspension tower has its strings hanging with the conductors under them. A tension tower has them along the line, one each way, and
//! the conductors are tied off at its arms: a conductor is drawn on to the arm itself through its strings. The line runs along `x`, the
//! arms stand along `z`.

use rsz_core::glam::{DVec2, DVec3};

use super::catalog::{Tower, TowerPoint, TowerWindow, reach};
use super::pole::Built;
use crate::catenary::look::Detail;
use crate::catenary::solid::{Builder, Material};
use crate::num::{clamp, lerp};

/// The bars by the width of the tower at the foot: the legs, metres, and what is between them.
const LEG_SHARE: f64 = 0.028;
const LEGS: [f64; 2] = [0.10, 0.22];
const BRACE_SHARE: f64 = 0.5;
/// The blocks of concrete round the legs, metres: their side, how far they are over the ground and in it. Deeper under a wide tower, so
/// that none stands in the air on a slope.
const FOOT_SIDE: f64 = 0.7;
const FOOT_OVER: f64 = 0.25;
const FOOT_UNDER: f64 = 0.5;
const FOOT_SLOPE: f64 = 0.2;
/// A string is of long rods of porcelain LP 75/22/1250, metres: the length of one, its core, its sheds and their number.
const ROD: f64 = 1.25;
const ROD_CORE: f64 = 0.0375;
const ROD_SHED: f64 = 0.075;
const ROD_SHEDS: usize = 22;
/// The caps of a rod and the links between them, metres.
const CAP: f64 = 0.09;
const CAP_RADIUS: f64 = 0.055;
const LINK_RADIUS: f64 = 0.018;
const LEAST_LINK: f64 = 0.15;
/// How much of a shed is its upper side; the rest goes back to the core.
const SHED_SLOPE: f64 = 0.7;
const ROD_SIDES: usize = 8;
const LINK_SIDES: usize = 4;
/// A rod seen from afar, metres.
const PLAIN_RADIUS: f64 = 0.06;
const PLAIN_SIDES: usize = 6;
/// The length of a bay of an arm or of a beam, metres.
const ARM_BAY: f64 = 1.6;
/// An arm is made for a phase so far out of the body, metres.
const LEAST_ARM: f64 = 0.1;

fn bays(length: f64, bay: f64) -> usize {
    clamp((length / bay).round(), 1.0, 1000.0) as usize
}

fn mix(ends: [DVec3; 2], share: f64) -> DVec3 {
    ends[0] * (1.0 - share) + ends[1] * share
}

/// A square section of the body: how far its legs are from the axis at a height.
#[derive(Clone, Copy)]
struct Level {
    height: f64,
    half: f64,
}

impl Level {
    fn corners(self) -> [DVec3; 4] {
        let Self { height, half } = self;
        [(-half, -half), (half, -half), (half, half), (-half, half)].map(|(x, z)| DVec3::new(x, height, z))
    }
}

/// The bars of a tower, of the two sizes it is made of.
struct Maker<'b> {
    builder: &'b mut Builder,
    detail: Detail,
    leg: f64,
}

impl Maker<'_> {
    fn leg(&mut self, from: DVec3, to: DVec3) {
        self.builder.bar(Material::Galvanised, from, to, self.leg);
    }

    fn brace(&mut self, from: DVec3, to: DVec3) {
        self.builder
            .bar(Material::Galvanised, from, to, BRACE_SHARE * self.leg);
    }

    /// The bars between two chords side by side: across, and slanting from one to the other.
    fn lace(&mut self, a: [DVec3; 2], b: [DVec3; 2], bays: usize) {
        for bay in 0..bays {
            let from = bay as f64 / bays as f64;
            let to = (bay + 1) as f64 / bays as f64;
            self.brace(mix(a, from), mix(b, to));
            // at the end the chords meet, or something else closes them
            if bay + 1 < bays {
                self.brace(mix(a, to), mix(b, to));
            }
        }
    }

    /// A stretch of a square body: its legs, crossed bars on its four sides, a frame at its top.
    fn body(&mut self, low: Level, high: Level) {
        let length = high.height - low.height;
        if length < 0.01 {
            return;
        }
        let bays = bays(length, (low.half + high.half).max(1.0));
        let (low, high) = (low.corners(), high.corners());
        for side in 0..4 {
            let next = (side + 1) % 4;
            self.leg(low[side], high[side]);
            self.brace(high[side], high[next]);
            let (this, other) = ([low[side], high[side]], [low[next], high[next]]);
            for bay in 0..bays {
                let from = bay as f64 / bays as f64;
                let to = (bay + 1) as f64 / bays as f64;
                self.brace(mix(this, from), mix(other, to));
                self.brace(mix(other, from), mix(this, to));
            }
        }
    }

    fn feet(&mut self, half: f64) {
        let under = FOOT_UNDER.max(FOOT_SLOPE * (2.0 * half + FOOT_SIDE));
        let size = [
            DVec3::X * (0.5 * FOOT_SIDE),
            DVec3::Y * (0.5 * (FOOT_OVER + under)),
            DVec3::Z * (0.5 * FOOT_SIDE),
        ];
        for corner in (Level { height: 0.0, half }).corners() {
            let middle = corner + DVec3::Y * (0.5 * (FOOT_OVER - under));
            self.builder.block(Material::Concrete, middle, size);
        }
    }

    /// The arm of a mast to its tip, from the body as it is at the arm and its depth over that.
    fn arm(&mut self, low: Level, high: Level, tip: DVec3) {
        let side = if tip.z < 0.0 { -1.0 } else { 1.0 };
        let bays = bays(tip.z.abs() - low.half, ARM_BAY).max(2);
        let root = |face: f64, level: Level| DVec3::new(face * level.half, level.height, side * level.half);
        for face in [-1.0, 1.0] {
            let (bottom, top) = ([root(face, low), tip], [root(face, high), tip]);
            self.leg(bottom[0], tip);
            self.leg(top[0], tip);
            self.lace(top, bottom, bays);
        }
        self.lace([root(-1.0, low), tip], [root(1.0, low), tip], bays);
    }

    fn mast(&mut self, tower: &Tower) {
        // the body in stretches, from arm to arm
        let mut heights = vec![0.0, tower.arms_top()];
        for phase in &tower.phases {
            let height = tower.hang + phase.up;
            heights.extend([height, height + tower.arm_depth]);
        }
        heights.sort_by(f64::total_cmp);
        for two in heights.windows(2) {
            self.body(mast_level(tower, two[0]), mast_level(tower, two[1]));
        }
        for phase in &tower.phases {
            let height = tower.hang + phase.up;
            let low = mast_level(tower, height);
            if on_arm(phase, low) {
                let high = mast_level(tower, height + tower.arm_depth);
                self.arm(low, high, DVec3::new(0.0, height, phase.across));
            }
        }
        // the earth wires: on a peak over the body, or on two horns
        for wire in &tower.earth {
            let tip = DVec3::new(0.0, tower.hang + wire.up, wire.across);
            for corner in mast_level(tower, tower.arms_top()).corners() {
                self.leg(corner, tip);
            }
        }
    }

    /// A tower with a window under its beam: the body up to the waist, two legs apart from there to the beam, the beam with the phases
    /// in a level row, and a peak at each end for the earth wires.
    fn portal(&mut self, tower: &Tower, window: &TowerWindow) {
        let waist = Level {
            height: window.waist,
            half: 0.5 * tower.waist,
        };
        let ground = Level {
            height: 0.0,
            half: 0.5 * tower.base,
        };
        self.body(ground, waist);
        let beam_half = 0.5 * tower.top;
        let reach = reach(&tower.phases);
        let top_reach = reach - tower.arm_depth;
        let beam_top = tower.hang + tower.arm_depth;
        // a point of one of the two faces, which come nearer to each other over the waist
        let at = |face: f64, height: f64, across: f64| {
            let share = (height - window.waist) / (tower.hang - window.waist);
            DVec3::new(face * lerp(waist.half, beam_half, share), height, across)
        };
        for face in [-1.0, 1.0] {
            let crotch = at(face, window.crotch, 0.0);
            for side in [-1.0, 1.0] {
                let foot = at(face, window.waist, side * waist.half);
                let elbow = at(face, window.elbow, side * 0.5 * window.elbow_width);
                let outer = at(face, tower.hang, side * 0.5 * window.head_outer);
                let inner = at(face, tower.hang, side * 0.5 * window.head_inner);
                self.leg(foot, elbow);
                self.leg(elbow, outer);
                self.leg(crotch, elbow);
                self.leg(elbow, inner);
                self.brace(foot, crotch);
                self.lace([foot, elbow], [crotch, elbow], 3);
                self.lace([elbow, outer], [elbow, inner], 3);
            }
            let chord = |height: f64, reach: f64| {
                [-reach, reach].map(|across| DVec3::new(face * beam_half, height, across))
            };
            let (bottom, top) = (chord(tower.hang, reach), chord(beam_top, top_reach));
            self.leg(bottom[0], bottom[1]);
            self.leg(top[0], top[1]);
            self.leg(bottom[0], top[0]);
            self.leg(bottom[1], top[1]);
            self.lace(bottom, top, bays(2.0 * reach, ARM_BAY));
        }
        // between the two faces: up the legs and the crotch, and along the beam
        for side in [-1.0, 1.0] {
            let elbow = [window.elbow, 0.5 * window.elbow_width];
            for [from, to] in [
                [[window.waist, waist.half], elbow],
                [[window.crotch, 0.0], elbow],
                [elbow, [tower.hang, 0.5 * window.head_outer]],
            ] {
                let edge = |face: f64| [from, to].map(|[height, across]| at(face, height, side * across));
                self.lace(edge(-1.0), edge(1.0), 3);
            }
            let end = |face: f64| DVec3::new(face * beam_half, tower.hang, side * reach);
            self.brace(end(-1.0), end(1.0));
        }
        for (height, half) in [(tower.hang, reach), (beam_top, top_reach)] {
            let chord = |face: f64| [-half, half].map(|across| DVec3::new(face * beam_half, height, across));
            self.lace(chord(-1.0), chord(1.0), bays(2.0 * half, 2.0 * ARM_BAY));
        }
        for wire in &tower.earth {
            let tip = DVec3::new(0.0, tower.hang + wire.up, wire.across);
            let side = if wire.across < 0.0 { -1.0 } else { 1.0 };
            for face in [-1.0, 1.0] {
                for across in [top_reach, top_reach - tower.arm_depth] {
                    self.leg(DVec3::new(face * beam_half, beam_top, side * across), tip);
                }
            }
        }
    }

    fn steel(&mut self, ends: [DVec3; 2], radius: f64, sides: usize) {
        self.builder
            .frustum(Material::Galvanised, ends, [radius; 2], sides, [true; 2]);
    }

    /// A rod of insulators with its caps, from its end at the tower on. Its sheds are seen near by only.
    fn rod(&mut self, from: DVec3, way: DVec3, length: f64) {
        let cap = CAP * length / ROD;
        let porcelain = length - 2.0 * cap;
        if self.detail != Detail::Near {
            let ends = [from + way * cap, from + way * (length - cap)];
            let radii = [PLAIN_RADIUS; 2];
            self.builder
                .frustum(Material::Porcelain, ends, radii, PLAIN_SIDES, [false; 2]);
            return;
        }
        for at in [0.0, length - cap] {
            self.steel([from + way * at, from + way * (at + cap)], CAP_RADIUS, ROD_SIDES);
        }
        let pitch = porcelain / ROD_SHEDS as f64;
        for shed in 0..ROD_SHEDS {
            let start = from + way * (cap + pitch * shed as f64);
            let (rim, end) = (start + way * (SHED_SLOPE * pitch), start + way * pitch);
            for (ends, radii) in [
                ([start, rim], [ROD_CORE, ROD_SHED]),
                ([rim, end], [ROD_SHED, ROD_CORE]),
            ] {
                self.builder
                    .frustum(Material::Porcelain, ends, radii, ROD_SIDES, [false; 2]);
            }
        }
    }

    /// A string: as many rods as go into it, one after another, with links of one length between them and at its ends.
    fn string(&mut self, from: DVec3, way: DVec3, length: f64) {
        if self.detail != Detail::Far {
            self.steel([from, from + way * length], LINK_RADIUS, LINK_SIDES);
        }
        let rods = clamp((length / (ROD + LEAST_LINK)).floor(), 1.0, 400.0);
        // a string shorter than a rod with its links has a rod as much shorter
        let rod = ROD.min(length * ROD / (ROD + 2.0 * LEAST_LINK));
        let link = (length - rods * rod) / (rods + 1.0);
        for index in 0..rods as usize {
            self.rod(from + way * (link + index as f64 * (rod + link)), way, rod);
        }
    }

    fn strings(&mut self, tower: &Tower) {
        for phase in &tower.phases {
            let point = DVec3::new(0.0, tower.hang + phase.up, phase.across);
            if !tower.tension {
                self.string(point, -DVec3::Y, tower.insulator);
                continue;
            }
            // a phase tied off at the body itself has its strings out of the faces of the body
            let body = mast_level(tower, point.y);
            let out = if tower.window.is_none() && !on_arm(phase, body) {
                body.half
            } else {
                0.0
            };
            for way in [-DVec3::X, DVec3::X] {
                self.string(point + way * out, way, tower.insulator);
            }
        }
    }
}

/// The body of a mast at a height.
fn mast_level(tower: &Tower, height: f64) -> Level {
    let side = if height <= tower.hang {
        lerp(tower.base, tower.waist, height / tower.hang)
    } else {
        let share = (height - tower.hang) / (tower.arms_top() - tower.hang);
        lerp(tower.waist, tower.top, share)
    };
    Level {
        height,
        half: 0.5 * side,
    }
}

/// A phase hangs from an arm of a mast; otherwise it is at the body itself.
fn on_arm(phase: &TowerPoint, body: Level) -> bool {
    phase.across.abs() > body.half + LEAST_ARM
}

/// Where the conductors of a phase are round its middle, across the line and up: one, two side by side, or three in a triangle which
/// stands on its point.
fn bundle(tower: &Tower) -> Vec<DVec2> {
    let half = 0.5 * tower.spacing;
    let beside = [DVec2::new(-half, 0.0), DVec2::new(half, 0.0)];
    match tower.bundle {
        2 => beside.to_vec(),
        3 => [&beside[..], &[DVec2::new(0.0, -half * 3.0_f64.sqrt())]].concat(),
        _ => vec![DVec2::ZERO],
    }
}

/// Where the conductors are fixed: those of each phase, then the earth wires.
fn fixings(tower: &Tower) -> Vec<DVec3> {
    let bundle = bundle(tower);
    let drop = if tower.tension { 0.0 } else { tower.insulator };
    let phases = tower.phases.iter().flat_map(|phase| {
        let height = tower.hang + phase.up - drop;
        (bundle.iter()).map(move |wire| DVec3::new(0.0, height + wire.y, phase.across + wire.x))
    });
    let earth = tower.earth.iter();
    phases
        .chain(earth.map(|wire| DVec3::new(0.0, tower.hang + wire.up, wire.across)))
        .collect()
}

/// Makes a tower, against its foot and not turned.
pub(super) fn build(tower: &Tower, detail: Detail) -> Built {
    let mut builder = Builder::new(DVec3::ZERO);
    let mut maker = Maker {
        builder: &mut builder,
        detail,
        leg: clamp(LEG_SHARE * tower.base, LEGS[0], LEGS[1]),
    };
    maker.feet(0.5 * tower.base);
    match &tower.window {
        None => maker.mast(tower),
        Some(window) => maker.portal(tower, window),
    }
    maker.strings(tower);
    Built {
        shapes: builder.finish(),
        height: tower.height(),
        fixings: fixings(tower),
        ..Built::default()
    }
}
