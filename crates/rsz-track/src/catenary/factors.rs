// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_power.cpp
//! The factors of the conductances of a part of a circuit, within a narrow envelope.

/// The factorised conductances of an island.
#[derive(Clone, Debug)]
pub(super) struct Factors {
    /// The place in the factors of each node of the island.
    pub(super) position: Vec<usize>,
    /// The node of the circuit of each place.
    pub(super) node: Vec<usize>,
    /// The first column of each row, and where the row begins.
    pub(super) first: Vec<usize>,
    pub(super) start: Vec<usize>,
    /// The branches, the later place first, and their conductances.
    pub(super) links: Vec<(usize, usize, f64)>,
    pub(super) value: Vec<f64>,
    /// How the feeds stood when it was worked out: open, conducting.
    pub(super) pattern: Vec<(bool, bool)>,
}

impl Factors {
    pub(super) fn at(&self, row: usize, column: usize) -> usize {
        self.start[row] + (column - self.first[row])
    }

    /// `LDLt` in place: `L` under the diagonal, `D` on it.
    pub(super) fn decompose(&mut self) {
        for i in 0..self.first.len() {
            let from = self.first[i];
            for j in from..i {
                let mut sum = self.value[self.at(i, j)];
                for k in from.max(self.first[j])..j {
                    sum -=
                        self.value[self.at(i, k)] * self.value[self.at(j, k)] * self.value[self.at(k, k)];
                }
                let at = self.at(i, j);
                self.value[at] = sum / self.value[self.at(j, j)];
            }
            let at = self.at(i, i);
            let mut diagonal = self.value[at];
            for k in from..i {
                let value = self.value[self.at(i, k)];
                diagonal -= value * value * self.value[self.at(k, k)];
            }
            self.value[at] = diagonal;
        }
    }

    pub(super) fn substitute(&self, x: &mut [f64]) {
        let count = self.first.len();
        for i in 0..count {
            for k in self.first[i]..i {
                x[i] -= self.value[self.at(i, k)] * x[k];
            }
        }
        for (i, x) in x.iter_mut().enumerate() {
            *x /= self.value[self.at(i, i)];
        }
        for i in (0..count).rev() {
            for k in self.first[i]..i {
                x[k] -= self.value[self.at(i, k)] * x[i];
            }
        }
    }
}

/// The reverse Cuthill-McKee order: breadth first from a node with the fewest neighbours, those with fewer first, and backwards.
pub(super) fn narrow_order(beside: &[Vec<(usize, f64)>]) -> Vec<usize> {
    let count = beside.len();
    let mut order = Vec::with_capacity(count);
    let mut placed = vec![false; count];
    while order.len() < count {
        let free = (0..count).filter(|node| !placed[*node]);
        let Some(start) = free.min_by_key(|node| beside[*node].len()) else {
            break;
        };
        placed[start] = true;
        let mut head = order.len();
        order.push(start);
        while head < order.len() {
            let mut next = Vec::new();
            for (node, _) in &beside[order[head]] {
                if !std::mem::replace(&mut placed[*node], true) {
                    next.push(*node);
                }
            }
            next.sort_by_key(|node| beside[*node].len());
            order.extend(next);
            head += 1;
        }
    }
    order.reverse();
    order
}
