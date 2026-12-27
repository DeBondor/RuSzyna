// SPDX-License-Identifier: MPL-2.0
//! Which parts of a skin move as one piece from a pose to another, and how.
//!
//! Whoever made a person bent its skin with bones. Corners which follow a single bone keep their distances exactly, so the bones
//! can be found again: a few corners beside each other tell a movement, and whatever makes the same movement belongs to them.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use glam::{DMat3, DQuat, DVec3};

/// A corner of a skin in both poses, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    /// Where it is while the person stands.
    pub standing: DVec3,
    /// And while they sit.
    pub sitting: DVec3,
}

/// A turn and then a shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    /// The turn.
    pub turn: DQuat,
    /// The shift, metres.
    pub shift: DVec3,
}

impl Rigid {
    /// Where a point goes.
    pub fn apply(&self, point: DVec3) -> DVec3 {
        self.turn * point + self.shift
    }

    /// This one after another.
    pub fn after(&self, first: &Self) -> Self {
        Self {
            turn: (self.turn * first.turn).normalize(),
            shift: self.apply(first.shift),
        }
    }

    /// The way back.
    pub fn inverse(&self) -> Self {
        let turn = self.turn.inverse();
        Self {
            turn,
            shift: turn * -self.shift,
        }
    }

    /// The one which fits some corners best, and how far they are off it, the root of the mean square in metres.
    pub fn fit(corners: impl Iterator<Item = Corner> + Clone) -> Option<(Self, f64)> {
        let count = corners.clone().count();
        if count < 3 {
            return None;
        }
        let share = 1.0 / count as f64;
        let mean =
            |of: fn(&Corner) -> DVec3| corners.clone().map(|corner| of(&corner)).sum::<DVec3>() * share;
        let (from, to) = (mean(|corner| corner.standing), mean(|corner| corner.sitting));
        let mut sum = DMat3::ZERO;
        for corner in corners.clone() {
            let (one, other) = (corner.standing - from, corner.sitting - to);
            sum += DMat3::from_cols(one * other.x, one * other.y, one * other.z);
        }
        // Horn's way: the turn is the strongest eigenvector of a matrix made of the products
        let at = |row: usize, column: usize| sum.col(column)[row];
        let [xx, yy, zz] = [0, 1, 2].map(|index| at(index, index));
        let (yz, zx, xy) = (at(1, 2) - at(2, 1), at(2, 0) - at(0, 2), at(0, 1) - at(1, 0));
        let (sxy, sxz, syz) = (at(0, 1) + at(1, 0), at(0, 2) + at(2, 0), at(1, 2) + at(2, 1));
        let [w, x, y, z] = strongest([
            [xx + yy + zz, yz, zx, xy],
            [yz, xx - yy - zz, sxy, sxz],
            [zx, sxy, yy - xx - zz, syz],
            [xy, sxz, syz, zz - xx - yy],
        ]);
        let turn = DQuat::from_xyzw(x, y, z, w);
        let turn = if turn.is_finite() && turn.length_squared() > 1e-12 {
            turn.normalize()
        } else {
            return None;
        };
        let rigid = Self {
            turn,
            shift: to - turn * from,
        };
        let off = corners.map(|corner| rigid.off(&corner).powi(2)).sum::<f64>() * share;
        Some((rigid, off.sqrt()))
    }

    /// How far a corner is off this movement, metres.
    pub fn off(&self, corner: &Corner) -> f64 {
        self.apply(corner.standing).distance(corner.sitting)
    }
}

/// The eigenvector of the largest eigenvalue of a symmetric matrix, by Jacobi's turns.
fn strongest(mut of: [[f64; 4]; 4]) -> [f64; 4] {
    let mut vectors = [[0.0; 4]; 4];
    for (index, row) in vectors.iter_mut().enumerate() {
        row[index] = 1.0;
    }
    for _ in 0..12 {
        for one in 0..3 {
            for two in one + 1..4 {
                if of[one][two].abs() < 1e-18 {
                    continue;
                }
                let theta = (of[two][two] - of[one][one]) / (2.0 * of[one][two]);
                let tangent = theta.signum() / (theta.abs() + theta.hypot(1.0));
                let tangent = if theta == 0.0 { 1.0 } else { tangent };
                let cosine = 1.0 / tangent.hypot(1.0);
                let sine = tangent * cosine;
                for row in &mut of {
                    let (a, b) = (row[one], row[two]);
                    (row[one], row[two]) = (cosine * a - sine * b, sine * a + cosine * b);
                }
                for column in 0..4 {
                    let (a, b) = (of[one][column], of[two][column]);
                    of[one][column] = cosine * a - sine * b;
                    of[two][column] = sine * a + cosine * b;
                }
                for row in &mut vectors {
                    let (a, b) = (row[one], row[two]);
                    (row[one], row[two]) = (cosine * a - sine * b, sine * a + cosine * b);
                }
            }
        }
    }
    let best = (0..4).max_by(|&a, &b| of[a][a].total_cmp(&of[b][b])).unwrap_or(0);
    vectors.map(|row| row[best])
}

/// A skin in two poses, with corners which lie in one place made one.
#[derive(Clone, Debug, Default)]
pub struct Skin {
    /// The corners.
    pub corners: Vec<Corner>,
    /// The corner each index of the triangles stands for.
    pub of_index: Vec<usize>,
    /// The corners beside each one.
    near: Vec<Vec<usize>>,
}

/// What moves as one piece.
#[derive(Clone, Debug)]
pub struct Part {
    /// Its corners.
    pub corners: Vec<usize>,
    /// How it goes from standing to sitting.
    pub moves: Rigid,
}

/// Corners nearer than this in both poses are one, metres.
const SAME: f64 = 2e-4;
/// As few corners tell a movement, and as many are looked at first.
const FEWEST: usize = 8;
const PATCH: usize = 14;

impl Skin {
    /// Joins the corners of a mesh in two poses, whose triangles come in the same order. Each list has the place of every index.
    pub fn new(standing: &[DVec3], sitting: &[DVec3]) -> Self {
        let mut skin = Self::default();
        let mut seen: HashMap<[i64; 6], usize> = HashMap::new();
        for (&standing, &sitting) in standing.iter().zip(sitting) {
            let place = |of: DVec3| (of / SAME).round().to_array().map(|value| value as i64);
            let ([a, b, c], [d, e, f]) = (place(standing), place(sitting));
            let corners = &mut skin.corners;
            let number = *seen.entry([a, b, c, d, e, f]).or_insert_with(|| {
                corners.push(Corner { standing, sitting });
                corners.len() - 1
            });
            skin.of_index.push(number);
        }
        skin.near = vec![Vec::new(); skin.corners.len()];
        for three in skin.of_index.as_chunks::<3>().0 {
            for (one, two) in [(0, 1), (1, 2), (2, 0)] {
                let (one, two) = (three[one], three[two]);
                if one != two && !skin.near[one].contains(&two) {
                    skin.near[one].push(two);
                    skin.near[two].push(one);
                }
            }
        }
        skin
    }

    /// The corners an edge of a triangle leads to from one.
    pub fn beside(&self, corner: usize) -> &[usize] {
        self.near.get(corner).map_or(&[], Vec::as_slice)
    }

    /// The movement which fits some corners best.
    pub fn fit(&self, corners: &[usize]) -> Option<(Rigid, f64)> {
        Rigid::fit(corners.iter().map(|&corner| self.corners[corner]))
    }

    /// Some corners around one.
    fn patch(&self, around: usize) -> Vec<usize> {
        let mut patch = vec![around];
        let mut next = 0;
        while patch.len() < PATCH && next < patch.len() {
            for &other in &self.near[patch[next]] {
                if !patch.contains(&other) {
                    patch.push(other);
                }
            }
            next += 1;
        }
        patch
    }

    /// How far each corner is from some of them along the edges of the skin, metres; endless where no edge leads.
    pub fn along(&self, from: &[usize]) -> Vec<f64> {
        const PARTS: f64 = 1e6;
        let mut far = vec![u64::MAX; self.corners.len()];
        let mut waiting = BinaryHeap::new();
        for &corner in from {
            far[corner] = 0;
            waiting.push(Reverse((0, corner)));
        }
        while let Some(Reverse((now, corner))) = waiting.pop() {
            if now > far[corner] {
                continue;
            }
            for &next in &self.near[corner] {
                let edge = self.corners[corner]
                    .standing
                    .distance(self.corners[next].standing);
                let way = now.saturating_add((edge * PARTS) as u64);
                if way < far[next] {
                    far[next] = way;
                    waiting.push(Reverse((way, next)));
                }
            }
        }
        let metres = |far: u64| {
            if far == u64::MAX {
                f64::INFINITY
            } else {
                far as f64 / PARTS
            }
        };
        far.into_iter().map(metres).collect()
    }

    /// The parts which move as one piece, the largest first; a corner is in one of them at most. `off` is how far a corner may
    /// be off the movement, metres.
    pub fn parts(&self, off: f64) -> Vec<Part> {
        let of = |moves: &Rigid, off: f64, free: &[bool]| -> Vec<usize> {
            let corners = self.corners.iter().enumerate();
            corners
                .filter(|(index, corner)| free[*index] && moves.off(corner) < off)
                .map(|(index, _)| index)
                .collect()
        };
        let mut free = vec![true; self.corners.len()];
        // the movements some neighbours tell, each made better by all which make it as well
        let mut told: Vec<Rigid> = Vec::new();
        let mut waiting = BinaryHeap::new();
        for around in 0..self.corners.len() {
            let patch = self.patch(around);
            if patch.len() < FEWEST {
                continue;
            }
            let Some((moves, wrong)) = self.fit(&patch) else {
                continue;
            };
            if wrong > off {
                continue;
            }
            let Some((moves, _)) = self.fit(&of(&moves, off * 3.0, &free)) else {
                continue;
            };
            let all = of(&moves, off * 1.5, &free);
            if let Some((moves, _)) = self.fit(&all).filter(|_| all.len() >= FEWEST) {
                waiting.push((all.len(), Reverse(told.len())));
                told.push(moves);
            }
        }
        let mut parts = Vec::new();
        while let Some((expected, Reverse(number))) = waiting.pop() {
            let moves = &told[number];
            let corners = of(moves, off * 1.5, &free);
            if corners.len() < FEWEST {
                continue;
            }
            // others may have taken some of its corners meanwhile: then it waits for its turn again
            if corners.len() < expected {
                waiting.push((corners.len(), Reverse(number)));
                continue;
            }
            let moves = self.fit(&corners).map_or(*moves, |(moves, _)| moves);
            for &corner in &corners {
                free[corner] = false;
            }
            parts.push(Part { corners, moves });
        }
        parts
    }
}

/// The line about which one movement turns against another, in the place where both parts were before: a joint is on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hinge {
    /// A point on it.
    pub through: DVec3,
    /// Its direction, of unit length.
    pub axis: DVec3,
    /// How far the second part turns about it, 0 to half a turn, radians.
    pub angle: f64,
    /// How far it slides along it, metres: nothing where a joint is.
    pub slides: f64,
}

impl Hinge {
    /// Between two parts, by how they move. Nothing when they turn alike.
    pub fn between(one: &Rigid, other: &Rigid) -> Option<Self> {
        let own = one.inverse().after(other);
        let turn = if own.turn.w < 0.0 { -own.turn } else { own.turn };
        let (axis, angle) = turn.to_axis_angle();
        if !(angle > 0.008 && axis.is_finite()) {
            return None;
        }
        let slides = own.shift.dot(axis);
        let across = own.shift - axis * slides;
        Some(Self {
            through: 0.5 * (across + axis.cross(across) / (0.5 * angle).tan()),
            axis,
            angle,
            slides,
        })
    }

    /// The point of it which is the nearest to another.
    pub fn nearest(&self, to: DVec3) -> DVec3 {
        self.through + self.axis * (to - self.through).dot(self.axis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> Rigid {
        Rigid {
            turn: DQuat::from_euler(glam::EulerRot::XYZ, 1.3, -0.4, 0.2),
            shift: DVec3::new(0.3, -0.2, 1.1),
        }
    }

    fn points() -> impl Iterator<Item = DVec3> + Clone {
        (0..40).map(|index| {
            let index = f64::from(index);
            DVec3::new((index * 0.7).sin(), (index * 1.3).cos(), index * 0.03)
        })
    }

    #[test]
    fn a_movement_is_found_from_its_corners() {
        let wanted = some();
        let corners = points().map(|standing| Corner {
            standing,
            sitting: wanted.apply(standing),
        });
        let (found, off) = Rigid::fit(corners).unwrap();
        assert!(off < 1e-9, "{off}");
        assert!(found.turn.angle_between(wanted.turn) < 1e-6);
        assert!(found.shift.distance(wanted.shift) < 1e-9);
        assert!(found.inverse().after(&found).shift.length() < 1e-12);
        // half a turn is the hardest one
        let half = Rigid {
            turn: DQuat::from_rotation_y(std::f64::consts::PI),
            shift: DVec3::ZERO,
        };
        let corners = points().map(|standing| Corner {
            standing,
            sitting: half.apply(standing),
        });
        assert!(Rigid::fit(corners).unwrap().1 < 1e-9);
    }

    #[test]
    fn a_hinge_is_where_it_was() {
        let joint = DVec3::new(0.1, 0.9, 0.02);
        let axis = DVec3::new(1.0, 0.1, 0.0).normalize();
        let turn = DQuat::from_axis_angle(axis, 1.2);
        let first = some();
        let about = Rigid {
            turn,
            shift: joint - turn * joint,
        };
        let hinge = Hinge::between(&first, &first.after(&about)).unwrap();
        assert!((hinge.angle - 1.2).abs() < 1e-9 && hinge.slides.abs() < 1e-9);
        assert!(hinge.axis.distance(axis) < 1e-9);
        assert!(hinge.nearest(joint).distance(joint) < 1e-9);
        assert_eq!(Hinge::between(&first, &first), None);
    }

    /// A tube bent in the middle: two parts, and between them corners which belong to both.
    #[test]
    fn parts_of_a_bent_tube_are_told_apart() {
        let (sides, rows) = (12, 21);
        let bend = Rigid {
            turn: DQuat::from_rotation_x(1.0),
            shift: DVec3::ZERO,
        };
        let place = |row: usize, side: usize| {
            let angle = side as f64 / sides as f64 * std::f64::consts::TAU;
            let standing = DVec3::new(0.1 * angle.cos(), 0.05 * (row as f64 - 10.0), 0.1 * angle.sin());
            let share = ((row as f64 - 8.0) / 4.0).clamp(0.0, 1.0);
            (standing, standing.lerp(bend.apply(standing), share))
        };
        let (mut standing, mut sitting) = (Vec::new(), Vec::new());
        for row in 0..rows - 1 {
            for side in 0..sides {
                let next = (side + 1) % sides;
                for (row, side) in [
                    (row, side),
                    (row, next),
                    (row + 1, side),
                    (row + 1, side),
                    (row, next),
                    (row + 1, next),
                ] {
                    let (one, other) = place(row, side);
                    standing.push(one);
                    sitting.push(other);
                }
            }
        }
        let skin = Skin::new(&standing, &sitting);
        assert_eq!(skin.corners.len(), sides * rows);
        let parts = skin.parts(4e-4);
        assert!(parts.len() >= 2);
        for part in &parts[..2] {
            // nine rows wholly follow one bone, and a few corners more which are at the axis and hardly move
            let count = part.corners.len();
            assert!((9 * sides..9 * sides + 5).contains(&count), "{count}");
        }
        let hinge = Hinge::between(&parts[0].moves, &parts[1].moves).unwrap();
        assert!(hinge.nearest(DVec3::ZERO).length() < 1e-6 && (hinge.angle - 1.0).abs() < 1e-6);
    }
}
