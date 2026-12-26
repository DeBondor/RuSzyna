// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scene.cpp (basic_region::RaTriangleDivider)
//! Cuts large triangles along the lines of the squares of the plane.
//!
//! A shape is drawn, loaded and stood on by the square it belongs to. A field of three kilometres in one triangle would be gone as soon
//! as that square is too far away, though the player stands in the middle of it.

use rsz_core::glam::{DVec3, Vec3};

use crate::geometry::{CELL, Cell, cell_of};

/// So far may a triangle reach out of its square, metres.
pub const OVERHANG: f64 = 200.0;
/// The most squares a triangle is cut into: a side of 200 km. A larger one comes from a broken number.
const MOST_SQUARES: f64 = 40_000.0;
/// The most pieces of all triangles of a scenery together. After that they stay whole.
const MOST_PIECES: usize = 4_000_000;

/// A corner in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub position: DVec3,
    pub normal: Vec3,
    pub uv: [f32; 2],
}

/// How many pieces may still be made.
#[derive(Clone, Debug)]
pub(crate) struct Divider {
    left: usize,
}

impl Default for Divider {
    fn default() -> Self {
        Self { left: MOST_PIECES }
    }
}

/// Along which axis a triangle is cut.
#[derive(Clone, Copy)]
enum Axis {
    X,
    Z,
}

impl Axis {
    fn of(self, place: DVec3) -> f64 {
        match self {
            Self::X => place.x,
            Self::Z => place.z,
        }
    }
}

fn middle(triangle: &[Placed; 3]) -> DVec3 {
    (triangle[0].position + triangle[1].position + triangle[2].position) / 3.0
}

/// The point of an edge on a line of the squares.
fn cut(from: &Placed, to: &Placed, axis: Axis, line: f64) -> Placed {
    let (start, end) = (axis.of(from.position), axis.of(to.position));
    let share = ((line - start) / (end - start)).clamp(0.0, 1.0);
    let mut position = from.position.lerp(to.position, share);
    match axis {
        // exactly, so that no piece crosses this line again
        Axis::X => position.x = line,
        Axis::Z => position.z = line,
    }
    let along = |a: f32, b: f32| (f64::from(a) + (f64::from(b) - f64::from(a)) * share) as f32;
    Placed {
        position,
        normal: from.normal.lerp(to.normal, share as f32),
        uv: [along(from.uv[0], to.uv[0]), along(from.uv[1], to.uv[1])],
    }
}

/// The two pieces of a triangle which reaches too far out of the square of its middle. Nothing for one which may stay as it is.
fn halves(triangle: &[Placed; 3], cell: Cell) -> Option<[[Placed; 3]; 2]> {
    let low = [f64::from(cell.0) * CELL, f64::from(cell.1) * CELL];
    let fits = |axis: Axis, low: f64| {
        let inside = low - OVERHANG..=low + CELL + OVERHANG;
        (triangle.iter()).all(|corner| inside.contains(&axis.of(corner.position)))
    };
    if fits(Axis::X, low[0]) && fits(Axis::Z, low[1]) {
        return None;
    }
    // the edge which goes farthest over a line: of its ends one is before it and one behind
    let mut best: Option<(f64, usize, Axis, f64)> = None;
    for (axis, low) in [(Axis::X, low[0]), (Axis::Z, low[1])] {
        for line in [low, low + CELL] {
            for edge in 0..3 {
                let ends = [edge, (edge + 1) % 3].map(|corner| axis.of(triangle[corner].position) - line);
                let product = ends[0] * ends[1];
                if product < best.map_or(0.0, |best| best.0) {
                    best = Some((product, edge, axis, line));
                }
            }
        }
    }
    let (_, edge, axis, line) = best?;
    let [a, b, c] = [edge, (edge + 1) % 3, (edge + 2) % 3].map(|corner| triangle[corner]);
    // from the lower end to the higher, so that both triangles at this edge are cut in the same point
    let between = if axis.of(a.position) < axis.of(b.position) {
        cut(&a, &b, axis, line)
    } else {
        cut(&b, &a, axis, line)
    };
    Some([[a, between, c], [between, b, c]])
}

impl Divider {
    /// Gives a triangle to the square of its middle, in pieces if it reaches out of it by more than [`OVERHANG`]. Returns false for one
    /// which is too large to be cut and was given whole, and for one with a coordinate which is no number a square could be told for.
    pub fn divide(&mut self, triangle: [Placed; 3], mut give: impl FnMut(Cell, [Placed; 3])) -> bool {
        let places = triangle.map(|corner| corner.position);
        let (least, most) = (
            places[0].min(places[1]).min(places[2]),
            places[0].max(places[1]).max(places[2]),
        );
        let squares = ((most.x - least.x) / CELL + 1.0) * ((most.z - least.z) / CELL + 1.0);
        if squares > MOST_SQUARES || !squares.is_finite() {
            if let Some(cell) = cell_of(middle(&triangle)) {
                give(cell, triangle);
            }
            return false;
        }
        let mut waiting = vec![triangle];
        let mut all_cut = true;
        while let Some(triangle) = waiting.pop() {
            let Some(cell) = cell_of(middle(&triangle)) else {
                all_cut = false;
                continue;
            };
            match halves(&triangle, cell) {
                Some(pieces) if self.left > 0 => {
                    self.left -= 1;
                    waiting.extend(pieces);
                }
                Some(_) => {
                    all_cut = false;
                    give(cell, triangle);
                }
                None => give(cell, triangle),
            }
        }
        all_cut
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(x: f64, z: f64) -> Placed {
        Placed {
            position: DVec3::new(x, 0.0, z),
            normal: Vec3::Y,
            // six metres to a tile, as a field has it
            uv: [(x / 6.0) as f32, (z / 6.0) as f32],
        }
    }

    fn pieces(triangle: [Placed; 3]) -> Vec<(Cell, [Placed; 3])> {
        let mut pieces = Vec::new();
        assert!(Divider::default().divide(triangle, |cell, piece| pieces.push((cell, piece))));
        pieces
    }

    /// Twice the area seen from above, with the sign of the way round.
    fn area(triangle: &[Placed; 3]) -> f64 {
        let [a, b, c] = triangle.map(|corner| corner.position);
        (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z)
    }

    #[test]
    fn a_small_triangle_stays_whole_in_the_square_of_its_middle() {
        // its first corner is over the line
        let triangle = [corner(-20.0, 500.0), corner(100.0, 500.0), corner(100.0, 600.0)];
        assert_eq!(pieces(triangle), [((0, 0), triangle)]);
        // so does one which hangs over by less than 200 m
        let triangle = [corner(100.0, 100.0), corner(1190.0, 100.0), corner(100.0, 900.0)];
        assert_eq!(pieces(triangle), [((0, 0), triangle)]);
    }

    #[test]
    fn a_field_of_kilometres_is_in_every_square_it_covers() {
        // that of the Wrzosy scenery, near which the ground was gone
        let field = [
            corner(-17703.3, -70316.4),
            corner(-18755.8, -68922.8),
            corner(-17084.1, -67291.8),
        ];
        let pieces = pieces(field);
        assert!(pieces.len() > 3, "{}", pieces.len());
        for (cell, piece) in &pieces {
            assert_eq!(cell_of(middle(piece)), Some(*cell));
            for corner in piece {
                let out = |value: f64, cell: i32| {
                    let low = f64::from(cell) * CELL;
                    (low - value).max(value - low - CELL)
                };
                assert!(out(corner.position.x, cell.0) <= OVERHANG);
                assert!(out(corner.position.z, cell.1) <= OVERHANG);
                // the picture on it isn't moved
                let wanted = [corner.position.x / 6.0, corner.position.z / 6.0];
                for (uv, wanted) in corner.uv.iter().zip(wanted) {
                    assert!((f64::from(*uv) - wanted).abs() < 0.01, "{uv} {wanted}");
                }
            }
            assert!(area(piece) * area(&field) >= 0.0, "it faces the other way");
        }
        let sum: f64 = pieces.iter().map(|(_, piece)| area(piece)).sum();
        assert!((sum / area(&field) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn neighbours_are_cut_in_the_same_points() {
        let (a, b) = (corner(130.0, 170.0), corner(4710.0, 3930.0));
        let on_edge = |other: Placed, turned: bool| {
            let triangle = if turned { [b, a, other] } else { [a, b, other] };
            let mut points: Vec<[i64; 2]> = pieces(triangle)
                .iter()
                .flat_map(|(_, piece)| piece)
                .map(|corner| corner.position)
                .filter(|place| {
                    let along = (b.position - a.position).normalize();
                    let away = *place - a.position;
                    (away - along * away.dot(along)).length() < 1e-6
                })
                // to the thousandth of a millimetre
                .map(|place| [place.x, place.z].map(|value| (value * 1e6).round() as i64))
                .collect();
            points.sort_unstable();
            points.dedup();
            points
        };
        let (left, right) = (
            on_edge(corner(200.0, 3800.0), false),
            on_edge(corner(4600.0, 100.0), true),
        );
        assert!(left.iter().filter(|point| right.contains(point)).count() > 3);
    }

    #[test]
    fn what_is_too_large_stays_whole() {
        let mut count = 0;
        let huge = [corner(-9.0e6, -9.0e6), corner(9.0e6, -9.0e6), corner(0.0, 9.0e6)];
        assert!(!Divider::default().divide(huge, |_, _| count += 1));
        assert_eq!(count, 1);
        let mut poor = Divider { left: 2 };
        let field = [corner(0.0, 0.0), corner(9000.0, 0.0), corner(0.0, 9000.0)];
        let mut pieces = Vec::new();
        assert!(!poor.divide(field, |_, piece| pieces.push(piece)));
        assert_eq!(pieces.len(), 3);
    }
}
