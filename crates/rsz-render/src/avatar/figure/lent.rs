// SPDX-License-Identifier: MPL-2.0
//! The bones of one person in the skin of another one.
//!
//! Many people of the installation were made with one skeleton and one pair of hands. Where the clothes hide how the bones move, as a
//! suit does, those found in somebody else will do.

use glam::{DMat3, DQuat, DVec3};

use super::joints::Bones;
use super::parts::{Corner, Rigid, Skin};
use super::weights;
use crate::avatar::skeleton::{ARMS, Bone};

impl Bones {
    /// The same skeleton in the skin of somebody else, who was made with it and stands and sits alike. Their models may be turned by
    /// quarters, both alike, and be a little beside the place. Nothing if the skin doesn't move as the bones do.
    pub fn lent(&self, skin: &Skin) -> Option<Self> {
        let turned = |quarter: u32| {
            let turn = Rigid {
                turn: DQuat::from_rotation_y(f64::from(quarter) * std::f64::consts::FRAC_PI_2),
                shift: DVec3::ZERO,
            };
            let (upright, seated) = (self.upright.after(&turn), self.seated.after(&turn));
            let mut skin = skin.clone();
            for corner in &mut skin.corners {
                *corner = Corner {
                    standing: upright.apply(corner.standing),
                    sitting: seated.apply(corner.sitting),
                };
            }
            let mut other = Self {
                skin,
                upright,
                seated,
                ..self.clone()
            };
            other.settle();
            other.hands = other.hands_of(self);
            other.cores = weights::cores(&other);
            let known: usize = other.cores.iter().map(Vec::len).sum();
            (known, other)
        };
        let (known, other) = (0..4).map(turned).max_by_key(|(known, _)| *known)?;
        (known * 3 > other.skin.corners.len()).then_some(other)
    }

    /// The hands of a skin which was lent the bones of somebody else: their hands are of one mesh. They may lie another way in the lap,
    /// which is found by them as well.
    fn hands_of(&mut self, lender: &Self) -> Vec<Option<Bone>> {
        const SAME: f64 = 0.004;
        /// So far the bent fingers may be from where the hand takes them; a jacket which touches the hand stays farther behind.
        const BENT: f64 = 0.03;
        let mut hands = vec![None; self.skin.corners.len()];
        for [_, _, hand] in ARMS {
            let own: Vec<DVec3> = lender
                .skin
                .corners
                .iter()
                .zip(&lender.hands)
                .filter(|(_, own)| **own == Some(hand))
                .map(|(corner, _)| corner.standing)
                .collect();
            let is_hand = |corner: &Corner| own.iter().any(|own| own.distance(corner.standing) < SAME);
            let corners = self.skin.corners.iter().enumerate();
            let mut corners: Vec<usize> = corners
                .filter(|(_, corner)| is_hand(corner))
                .map(|(number, _)| number)
                .collect();
            if let Some((moves, _)) = self.skin.fit(&corners) {
                corners.retain(|&corner| moves.off(&self.skin.corners[corner]) < BENT);
                self.moves[hand as usize] = moves;
            }
            for corner in corners {
                hands[corner] = Some(hand);
            }
        }
        hands
    }

    /// Moves a skin which was lent the bones to where they are: both poses by what is wrong with the corners each bone is the likeliest for.
    fn settle(&mut self) {
        let head = self.moves[Bone::Head as usize];
        let (sum, count) = self
            .skin
            .corners
            .iter()
            .filter(|corner| corner.standing.y > 0.90 * self.height)
            .fold((DVec3::ZERO, 0), |(sum, count), corner| {
                (sum + head.apply(corner.standing) - corner.sitting, count + 1)
            });
        self.shift(DVec3::ZERO, sum / f64::from(count.max(1)));
        for _ in 0..8 {
            let likeliest = weights::likeliest(self);
            let mut off: Vec<f64> = likeliest.iter().map(|(_, off)| *off).collect();
            off.sort_by(f64::total_cmp);
            let Some(&most) = off.get(off.len() / 3) else {
                return;
            };
            // the shifts of the standing and of the sitting pose which make the squares of what is left the least
            let mut sums = [[0.0; 7]; 6];
            for (corner, (bone, _)) in self
                .skin
                .corners
                .iter()
                .zip(&likeliest)
                .filter(|(_, (_, off))| *off <= most)
            {
                let moves = &self.moves[*bone];
                let turn = DMat3::from_quat(moves.turn);
                let wrong = moves.apply(corner.standing) - corner.sitting;
                for axis in 0..3 {
                    let own = |column: usize| if column == axis { -1.0 } else { 0.0 };
                    let row = turn.row(axis);
                    let row = [row.x, row.y, row.z, own(0), own(1), own(2), -wrong[axis]];
                    for (line, sums) in sums.iter_mut().enumerate() {
                        for (sum, value) in sums.iter_mut().zip(row) {
                            *sum += row[line] * value;
                        }
                    }
                }
            }
            let [a, b, c, d, e, f] = solved(sums);
            self.shift(DVec3::new(a, b, c), DVec3::new(d, e, f));
        }
    }

    fn shift(&mut self, standing: DVec3, sitting: DVec3) {
        if !(standing.length() < 0.5 && sitting.length() < 0.5) {
            return;
        }
        for corner in &mut self.skin.corners {
            corner.standing += standing;
            corner.sitting += sitting;
        }
        self.upright.shift += standing;
        self.seated.shift += sitting;
    }
}

/// Solves six equations, each with its right side at the end, by elimination. What can't be told is nothing.
fn solved(mut rows: [[f64; 7]; 6]) -> [f64; 6] {
    for (index, row) in rows.iter_mut().enumerate() {
        // shifts of both poses together can't always be told apart: the least ones will do
        row[index] += 1e-6;
    }
    for pivot in 0..6 {
        let best = (pivot..6)
            .max_by(|&one, &other| rows[one][pivot].abs().total_cmp(&rows[other][pivot].abs()))
            .unwrap_or(pivot);
        rows.swap(pivot, best);
        let own = rows[pivot];
        if own[pivot].abs() < 1e-12 {
            return [0.0; 6];
        }
        for (index, row) in rows.iter_mut().enumerate() {
            if index != pivot {
                let share = row[pivot] / own[pivot];
                for (value, own) in row.iter_mut().zip(own) {
                    *value -= own * share;
                }
            }
        }
    }
    std::array::from_fn(|index| rows[index][6] / rows[index][index])
}
