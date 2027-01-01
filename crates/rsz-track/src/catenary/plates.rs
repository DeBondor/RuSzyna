// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_numbers.cpp, world/catenary_numbers.h,
// world/catenary_scene.cpp (pole_number_plate, gantry_number_plates, suspension_gantry)
//! The number plates of the supports (BN-69/9317-75, card 23-0092), in NEW since #1050: black digits on yellow, 120 by 200 mm,
//! painted right on the pole, with the kilometre of the line over the number of the support in it.

use rsz_core::glam::DVec3;

use super::digits::{TRIANGLES, WIDTHS};
use super::entry::{Gantry, PlateNumber, Suspension};
use super::scene::Catenary;
use super::solid::{Builder, Gloss, Material};
use super::span::plan;
use super::support::PoleShape;

/// The width and the height of a plate, metres.
const PLATE: [f64; 2] = [0.120, 0.200];
/// The height of a digit, metres; in a row which wouldn't fit they are lower, and in the other row too.
const DIGIT: f64 = 0.070;
/// Between two digits, in heights of a digit.
const GAP: f64 = 0.15;
/// From the sides of the plate to the digits, metres.
const MARGIN: f64 = 0.006;
/// The digits before the plate, metres.
const LIFT: f64 = 0.001;
/// The middle of a plate over the rail head, on a pole and on the leg of a portal, metres.
const ABOVE: [f64; 2] = [1.50, 1.52];
/// The plate before the face of the pole, metres.
const OFF: f64 = 0.003;
/// The size across the track of a pole which has none told, metres, and half the length of such a leg.
const USUAL: [f64; 2] = [0.20, 0.25];

/// Where a plate is: its middle, and right, up and out of it for who looks at it.
#[derive(Clone, Copy, Debug)]
struct Frame {
    centre: DVec3,
    right: DVec3,
    up: DVec3,
    normal: DVec3,
}

fn digits(number: u32) -> impl Iterator<Item = usize> {
    let text = number.to_string().into_bytes();
    text.into_iter().map(|digit| usize::from(digit - b'0'))
}

/// The width of a row, in heights of a digit.
fn row_width(number: u32) -> f64 {
    let sum: f64 = digits(number).map(|digit| f64::from(WIDTHS[digit])).sum();
    sum + GAP * (digits(number).count() - 1) as f64
}

/// The height of the digits of a plate, metres.
fn digit_height(number: PlateNumber) -> f64 {
    let widest = row_width(number.km).max(row_width(number.sequence));
    DIGIT.min((PLATE[0] - 2.0 * MARGIN) / widest.max(1e-6))
}

fn paint(builder: &mut Builder, number: PlateNumber, frame: &Frame, gloss: Gloss) {
    let Frame {
        centre,
        right,
        up,
        normal,
    } = *frame;
    let corner = |x: f64, y: f64| centre + right * (x * 0.5 * PLATE[0]) + up * (y * 0.5 * PLATE[1]);
    let [a, b, c, d] = [
        corner(-1.0, -1.0),
        corner(1.0, -1.0),
        corner(1.0, 1.0),
        corner(-1.0, 1.0),
    ];
    for corners in [[a, b, c], [a, c, d]] {
        builder.triangle(Material::NumberPlate(gloss), corners, normal);
    }
    let height = digit_height(number);
    for (number, middle) in [(number.km, 0.25 * PLATE[1]), (number.sequence, -0.25 * PLATE[1])] {
        let mut x = -0.5 * row_width(number) * height;
        let bottom = middle - 0.5 * height;
        for digit in digits(number) {
            let at = |u: f32, v: f32| {
                let (u, v) = (x + f64::from(u) * height, bottom + f64::from(v) * height);
                centre + right * u + up * v + normal * LIFT
            };
            for [ax, ay, bx, by, cx, cy] in TRIANGLES[digit].iter().copied() {
                let corners = [at(ax, ay), at(bx, by), at(cx, cy)];
                builder.triangle(Material::NumberDigits(gloss), corners, normal);
            }
            x += (f64::from(WIDTHS[digit]) + GAP) * height;
        }
    }
}

/// A plate on a face `out` from an axis towards `toward`, its middle `above` the foot.
fn plate_on(
    builder: &mut Builder,
    number: PlateNumber,
    foot: DVec3,
    toward: DVec3,
    [out, above]: [f64; 2],
    gloss: Gloss,
) {
    let level = toward.with_y(0.0);
    if level.length() < 1e-6 {
        return;
    }
    let normal = level.normalize();
    let frame = Frame {
        centre: foot + DVec3::Y * above + normal * (out + OFF),
        right: (-normal).cross(DVec3::Y),
        up: DVec3::Y,
        normal,
    };
    paint(builder, number, &frame, gloss);
}

/// By the texture of the pole: a new one shines, an old one was painted again, and the rest, concrete too, is matt.
fn gloss(skin: &str) -> Gloss {
    if skin.contains("_new") {
        Gloss::New
    } else if skin.contains("_old") || skin.contains("extreme") {
        Gloss::Repainted
    } else {
        Gloss::Matt
    }
}

impl Catenary {
    /// Whether the pole of a suspension is a leg of a portal.
    fn is_leg(&self, entry: &Suspension, gantry: &Gantry) -> bool {
        let Some(pole) = &entry.pole else { return false };
        let mut legs = gantry.masts.iter().zip(gantry.points);
        legs.any(|(mast, at)| !mast.is_empty() && *mast == pole.kind && plan(at, pole.at) < 0.1)
    }

    /// Whether a suspension is on a portal: a drop under its beam, or right on a leg.
    fn is_on(&self, entry: &Suspension, gantry: &Gantry) -> bool {
        let Some(pole) = &entry.pole else { return false };
        if self.supports.pole(&pole.kind).shape != PoleShape::Drop {
            return self.is_leg(entry, gantry);
        }
        let [from, to] = self.supports.beam_ends(gantry);
        let run = (to - from).with_y(0.0);
        if run.length_squared() < 1e-6 {
            return false;
        }
        let along = ((pole.at - from).dot(run) / run.length_squared()).clamp(0.0, 1.0);
        let near = from.lerp(to, along);
        plan(near, pole.at) <= 0.3 && (near.y - pole.at.y).abs() <= 1.0
    }

    /// The first suspension of a chain which is on a portal. Its fittings say how old the stays of the portal are, and without one
    /// the portal has no number plates.
    pub(super) fn carried(&self, gantry: usize) -> Option<&Suspension> {
        let (file, gantry) = &self.gantries[gantry];
        let mut held = self.suspensions.iter();
        held.find(|held| held.file == *file && held.chain.is_some() && self.is_on(&held.entry, gantry))
            .map(|held| &held.entry)
    }

    /// The plate of the pole of a suspension, on its face towards the track. The first suspension on a pole has it.
    pub(super) fn pole_plate(&self, index: usize, builder: &mut Builder) {
        let held = &self.suspensions[index];
        let entry = &held.entry;
        let ((Some(number), true), Some((pole, at))) = (
            (entry.number, self.number_plates),
            entry.pole.as_ref().zip(entry.at),
        ) else {
            return;
        };
        let size = self.supports.pole(&pole.kind);
        let is_same = |other: &Suspension| {
            let same = other.pole.as_ref().filter(|other| other.kind == pole.kind);
            same.is_some_and(|other| plan(other.at, pole.at) < 0.05)
        };
        let before = self.suspensions[..index]
            .iter()
            .any(|other| other.file == held.file && is_same(&other.entry));
        let mut portals = self.gantries.iter();
        if size.shape == PoleShape::Drop || before || portals.any(|(_, gantry)| self.is_leg(entry, gantry)) {
            return;
        }
        // as the original has it: lower by the lift of the pole, and the taper counted from there
        let foot = pole.at - DVec3::Y * entry.pole_lift;
        let toward = at - entry.spread.unwrap_or(pole.at);
        let depth = match size.depth_at(ABOVE[0] - entry.pole_lift) {
            depth if depth > 0.0 => depth,
            _ => USUAL[0],
        };
        let place = [0.5 * depth, ABOVE[0]];
        plate_on(builder, number, foot, toward, place, gloss(&entry.pole_skin));
    }

    /// The plates of a portal, on the faces of its legs towards each other.
    pub(super) fn portal_plates(&self, index: usize, builder: &mut Builder) {
        let gantry = &self.gantries[index].1;
        let Some(number) = gantry.number.filter(|_| self.number_plates) else {
            return;
        };
        if gantry.masts[1].is_empty() || self.carried(index).is_none() {
            return;
        }
        for (leg, mast) in gantry.masts.iter().enumerate() {
            let length = self.supports.leg(mast).length;
            let face = if length > 0.0 { 0.5 * length } else { USUAL[1] };
            let foot = gantry.points[leg];
            let toward = gantry.points[1 - leg] - foot;
            plate_on(
                builder,
                number,
                foot,
                toward,
                [face, ABOVE[1]],
                gloss(&gantry.skin),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn number(km: u32, sequence: u32) -> PlateNumber {
        PlateNumber {
            km,
            sequence,
            manual: false,
        }
    }

    #[test]
    fn every_digit_has_a_shape() {
        for (triangles, width) in TRIANGLES.iter().zip(WIDTHS) {
            let area = |[ax, ay, bx, by, cx, cy]: &[f32; 6]| {
                0.5 * f64::from((bx - ax) * (cy - ay) - (by - ay) * (cx - ax))
            };
            assert!(triangles.iter().map(area).sum::<f64>() > 0.1 && width < 1.0);
        }
    }

    /// The plate towards `+z`, its middle 1.5 m up.
    #[test]
    fn a_plate_and_its_digits() {
        let mut builder = Builder::new(DVec3::ZERO);
        let frame = Frame {
            centre: DVec3::Y * 1.5,
            right: DVec3::X,
            up: DVec3::Y,
            normal: DVec3::Z,
        };
        paint(&mut builder, number(328, 6), &frame, Gloss::New);
        let [plate, digits] = &builder.finish()[..] else {
            panic!("a plate and digits")
        };
        assert_eq!(plate.indices.len(), 6);
        for vertex in &plate.vertices {
            assert!((vertex.position.x.abs() - 0.06).abs() < 1e-6);
            assert!(((vertex.position.y - 1.5).abs() - 0.1).abs() < 1e-6);
            assert_eq!(vertex.normal.z, 1.0);
        }
        for vertex in &digits.vertices {
            assert!(vertex.position.x.abs() <= 0.06 - 0.006 + 1e-6);
            assert!((vertex.position.y - 1.5).abs() < 0.1);
            assert!((vertex.position.z - 0.001).abs() < 1e-9);
        }
    }

    #[test]
    fn a_long_kilometre_has_smaller_digits() {
        assert_eq!(digit_height(number(6, 2)), DIGIT);
        assert!(digit_height(number(328, 6)) < DIGIT);
        assert!(digit_height(number(1234, 6)) < digit_height(number(328, 6)));
    }
}
