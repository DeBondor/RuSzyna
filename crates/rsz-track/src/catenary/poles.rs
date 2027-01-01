// SPDX-License-Identifier: MPL-2.0
//! The shapes of poles, their foundations and stays, and of portals, made in code by their sizes.

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::math;

use super::entry::{Gantry, Guy};
use super::look::Detail;
use super::solid::{Builder, Material, Shape};
use super::support::{LegSize, PoleShape, PoleSize, Supports};

/// The height of a panel of the lattice of a pole and of a beam, metres.
const PANEL: f64 = 0.6;
/// The height of the box of the beam of a portal over its bottom, and its width, metres.
const BEAM: [f64; 2] = [0.55, 0.5];
/// The top of a foundation over the rail head, metres: the ground beside a track is lower.
const FOUNDATION: [f64; 2] = [-1.4, -0.35];
/// How far over its foundation a stay is held on the pole, metres.
const GUY_RISE: f64 = 7.1;

impl PoleSize {
    /// The shape of a pole with its foundation: its foot at the rail head at the origin, `x` along the track, `z` across it.
    /// Upright poles go down into the ground, drops hang from the origin.
    pub fn shape(&self, detail: Detail) -> Vec<Shape> {
        self.shape_on(detail, 0.0)
    }

    /// The same with its foundation so much higher, metres.
    pub(super) fn shape_on(&self, detail: Detail, foundation_lift: f64) -> Vec<Shape> {
        let mut builder = Builder::new(DVec3::ZERO);
        let base = FOUNDATION[1] + foundation_lift.min(0.0) - 0.05;
        let half = |height: f64| {
            let width = if self.width > 0.0 {
                self.width
            } else {
                self.depth_at(height)
            };
            [DVec3::X * (0.5 * width), DVec3::Z * (0.5 * self.depth_at(height))]
        };
        match self.shape {
            PoleShape::Round => {
                let radii = [base, self.top].map(|height| 0.5 * self.depth_at(height));
                let sides = detail.sides(14, 8, 5);
                let ends = [base, self.top].map(|height| DVec3::Y * height);
                builder.frustum(Material::Concrete, ends, radii, sides, [false, true]);
            }
            PoleShape::Concrete => self.branches(&mut builder, base, detail, half),
            PoleShape::Beam => self.beam(&mut builder, base, detail, half),
            PoleShape::Lattice => {
                if detail == Detail::Far {
                    let ends = [base, self.top].map(|height| DVec3::Y * height);
                    builder.post(Material::PaintedSteel, ends, [half(base), half(self.top)]);
                } else {
                    let [low, high] = [(base, half(base)), (self.top, half(self.top))];
                    lattice(&mut builder, low, high, detail);
                }
            }
            PoleShape::Drop => {
                let half = [DVec3::X * (0.5 * self.width), DVec3::Z * (0.5 * self.depth[0])];
                lattice(&mut builder, (-self.length, half), (0.0, half), detail);
                return builder.finish();
            }
        }
        let side = 0.35 + 0.5 * self.depth_at(base);
        let foot = FOUNDATION.map(|height| DVec3::Y * (height + foundation_lift));
        let half = [DVec3::X * side, DVec3::Z * side];
        builder.post(Material::Concrete, foot, [half; 2]);
        builder.finish()
    }

    /// Two branches of concrete joined by rungs, open between them.
    fn branches(&self, builder: &mut Builder, base: f64, detail: Detail, half: impl Fn(f64) -> [DVec3; 2]) {
        let ends = [base, self.top];
        let foot = ends.map(|height| DVec3::Y * height);
        if detail == Detail::Far {
            builder.post(Material::Concrete, foot, ends.map(&half));
            return;
        }
        const BRANCH: f64 = 0.3;
        for sign in [-1.0, 1.0] {
            let out = |end: usize| half(ends[end])[1] * (sign * (1.0 - BRANCH));
            let part = ends.map(|height| {
                let [x, z] = half(height);
                [x, z * BRANCH]
            });
            builder.post(Material::Concrete, [foot[0] + out(0), foot[1] + out(1)], part);
        }
        let rungs = ((self.top - 1.2) / 1.0) as u32;
        for rung in 0..=rungs {
            let height = 1.0 + (self.top - 1.15) * f64::from(rung) / f64::from(rungs.max(1));
            let [x, z] = half(height);
            let block = [x * 0.7, DVec3::Y * 0.12, z * (1.0 - BRANCH)];
            builder.block(Material::Concrete, DVec3::Y * height, block);
        }
        // the head is whole
        let [x, z] = half(self.top);
        builder.block(
            Material::Concrete,
            DVec3::Y * (self.top - 0.12),
            [x, DVec3::Y * 0.12, z],
        );
    }

    /// A steel beam: two flanges and the web between them.
    fn beam(&self, builder: &mut Builder, base: f64, detail: Detail, half: impl Fn(f64) -> [DVec3; 2]) {
        let ends = [base, self.top];
        let foot = ends.map(|height| DVec3::Y * height);
        if detail == Detail::Far {
            builder.post(Material::PaintedSteel, foot, ends.map(&half));
            return;
        }
        const FLANGE: f64 = 0.0075;
        for sign in [-1.0, 1.0] {
            let out = |end: usize| half(ends[end])[1] - DVec3::Z * FLANGE;
            let part = ends.map(|height| [half(height)[0], DVec3::Z * FLANGE]);
            let foot = [foot[0] + out(0) * sign, foot[1] + out(1) * sign];
            builder.post(Material::PaintedSteel, foot, part);
        }
        let web = ends.map(|height| [DVec3::X * 0.005, half(height)[1] - DVec3::Z * 2.0 * FLANGE]);
        builder.post(Material::PaintedSteel, foot, web);
    }
}

/// A post of four corner bars with a zigzag on each side, tapering from one height to another. With less detail only two sides
/// of it, across the track.
fn lattice(builder: &mut Builder, low: (f64, [DVec3; 2]), high: (f64, [DVec3; 2]), detail: Detail) {
    let at = |t: f64| {
        let blend = |a: DVec3, b: DVec3| a + (b - a) * t;
        let half = [blend(low.1[0], high.1[0]), blend(low.1[1], high.1[1])];
        (DVec3::Y * (low.0 + (high.0 - low.0) * t), half)
    };
    let corner = |t: f64, x: f64, z: f64| {
        let (middle, half) = at(t);
        middle + half[0] * x + half[1] * z
    };
    let bar = if detail == Detail::Near { 0.05 } else { 0.06 };
    let inset = 0.9;
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let ends = [
            corner(0.0, x * inset, z * inset),
            corner(1.0, x * inset, z * inset),
        ];
        builder.bar(Material::PaintedSteel, ends[0], ends[1], bar);
    }
    let panels = (((high.0 - low.0) / PANEL).round() as u32).clamp(1, 40);
    let sides: &[(f64, f64)] = if detail == Detail::Near {
        &[(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)]
    } else {
        &[(1.0, 0.0), (-1.0, 0.0)]
    };
    for (x, z) in sides {
        for panel in 0..panels {
            let [from, to] = [panel, panel + 1].map(|panel| f64::from(panel) / f64::from(panels));
            let sign = if panel % 2 == 0 { inset } else { -inset };
            let place = |t: f64, sign: f64| {
                if *x != 0.0 {
                    corner(t, x * inset, sign)
                } else {
                    corner(t, sign, z * inset)
                }
            };
            if detail == Detail::Near {
                builder.bar(Material::PaintedSteel, place(from, sign), place(to, -sign), 0.03);
            } else {
                builder.tube(
                    Material::PaintedSteel,
                    place(from, sign),
                    place(to, -sign),
                    0.02,
                    3,
                );
            }
        }
    }
}

/// The turn of a pole whose `z` goes across the track, the way a bracket reaches.
pub(super) fn facing(way: DVec3) -> DQuat {
    DQuat::from_rotation_y(math::atan2(way.x, way.z))
}

/// The stays of a pole at a place: bars with a turnbuckle from the pole to a foundation in the ground. They are as old as the
/// fittings whose texture is given.
pub(super) fn guys(builder: &mut Builder, foot: DVec3, guys: &[Guy], fittings: &str, detail: Detail) {
    let steel = match Material::steel_rope(fittings) {
        Material::SteelRope => Material::Galvanised,
        aged => aged,
    };
    for guy in guys {
        let (sin, cos) = (
            math::sin(guy.heading.to_radians()),
            math::cos(guy.heading.to_radians()),
        );
        let way = DVec3::new(cos, 0.0, sin);
        let head = foot + way * (guy.distance + 0.15) + DVec3::Y * guy.height;
        let eye = foot + way * 0.15 + DVec3::Y * (guy.height + GUY_RISE);
        let radius = if guy.heavy { 0.0165 } else { 0.012 };
        builder.tube(steel, eye, head, radius, detail.sides(6, 4, 3));
        if detail != Detail::Far {
            let [a, b] = [0.47, 0.53].map(|t| eye.lerp(head, t));
            builder.tube(steel, a, b, 2.2 * radius, detail.sides(6, 4, 3));
            if guy.insulated {
                let [a, b] = [0.2, 0.23].map(|t| eye.lerp(head, t));
                builder.insulator(Material::Silicone, a, b, 0.05, 2, detail.sides(8, 6, 4));
            }
        }
        let side = [DVec3::X * 0.3, DVec3::Z * 0.3];
        let ground = [head - DVec3::Y * 1.2, head + DVec3::Y * 0.05];
        builder.post(Material::Concrete, ground, [side; 2]);
    }
}

/// A portal: its legs, its beam and the stays of its legs, which are as old as the fittings whose texture is given.
pub(super) fn gantry(
    builder: &mut Builder,
    supports: &Supports,
    gantry: &Gantry,
    fittings: &str,
    detail: Detail,
) {
    let ends = supports.beam_ends(gantry);
    let run = (gantry.points[1] - gantry.points[0]).with_y(0.0);
    let along = run.try_normalize().unwrap_or(DVec3::X);
    let across = DVec3::Y.cross(along) * f64::from(gantry.side.signum());
    let legs = gantry.masts.iter().zip(gantry.points).zip(&gantry.guys);
    for ((kind, foot), stays) in legs.filter(|((kind, _), _)| !kind.is_empty()) {
        leg(builder, &supports.leg(kind), foot, [along, across], detail);
        guys(builder, foot, stays, fittings, detail);
    }
    // `beam none` is a leg which stands alone, in NEW since #1050
    if gantry.beam != "none" {
        girder(builder, ends, across, detail);
    }
}

fn leg(builder: &mut Builder, size: &LegSize, foot: DVec3, axes: [DVec3; 2], detail: Detail) {
    let half = [axes[0] * (0.5 * size.length), axes[1] * (0.5 * size.width)];
    let base = foot + DVec3::Y * (FOUNDATION[1] - 0.05);
    let top = foot + DVec3::Y * size.height;
    if detail == Detail::Far {
        builder.post(Material::PaintedSteel, [base, top], [half; 2]);
    } else {
        box_girder(builder, [base, top], half, detail);
    }
    let foundation = FOUNDATION.map(|height| foot + DVec3::Y * height);
    builder.post(
        Material::Concrete,
        foundation,
        [[axes[0] * 0.6, axes[1] * 0.5]; 2],
    );
}

/// The beam, with its bottom between two places.
fn girder(builder: &mut Builder, ends: [DVec3; 2], across: DVec3, detail: Detail) {
    let raise = DVec3::Y * (0.5 * BEAM[0]);
    let half = [raise, across * (0.5 * BEAM[1])];
    let ends = ends.map(|end| end + raise);
    if detail == Detail::Far {
        builder.post(Material::PaintedSteel, ends, [half; 2]);
    } else {
        box_girder(builder, ends, half, detail);
    }
}

/// Four bars with a zigzag on the sides, between two places.
fn box_girder(builder: &mut Builder, ends: [DVec3; 2], half: [DVec3; 2], detail: Detail) {
    let corner = |t: f64, a: f64, b: f64| ends[0].lerp(ends[1], t) + half[0] * a + half[1] * b;
    let round = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    for (a, b) in round {
        builder.bar(Material::PaintedSteel, corner(0.0, a, b), corner(1.0, a, b), 0.07);
    }
    let length = ends[0].distance(ends[1]);
    let panels = ((length / PANEL).round() as u32).clamp(1, 120);
    for (side, (a, b)) in round.into_iter().enumerate() {
        // with less detail the two sides along the track are left open
        if detail != Detail::Near && side % 2 == 0 {
            continue;
        }
        let (c, d) = round[(side + 1) % 4];
        for panel in 0..panels {
            let [from, to] = [panel, panel + 1].map(|panel| f64::from(panel) / f64::from(panels));
            let (first, second) = if panel % 2 == 0 {
                ((a, b), (c, d))
            } else {
                ((c, d), (a, b))
            };
            let ends = [corner(from, first.0, first.1), corner(to, second.0, second.1)];
            if detail == Detail::Near {
                builder.bar(Material::PaintedSteel, ends[0], ends[1], 0.035);
            } else {
                builder.tube(Material::PaintedSteel, ends[0], ends[1], 0.02, 3);
            }
        }
    }
}
