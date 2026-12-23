// SPDX-License-Identifier: MPL-2.0
//! Finding things by their place: boxes in a tree, packed once.

use crate::plan::{Rect, is_sound};

/// How many boxes a node of the tree has at most.
const FAN: usize = 16;

/// The boxes of a list of things, by their numbers in the list. It never changes once it is made.
#[derive(Clone, Debug, Default)]
pub(crate) struct Index {
    /// The numbers of the things, in the order of the lowest level.
    items: Vec<u32>,
    /// The boxes of the things, then of each `FAN` of them, and so on up to one.
    levels: Vec<Vec<Rect>>,
}

impl Index {
    /// Things whose box is empty or out of the world are never found.
    pub fn new(boxes: impl IntoIterator<Item = Rect>) -> Self {
        let mut known: Vec<(u32, Rect)> = (0..)
            .zip(boxes)
            .filter(|(_, rect)| !rect.is_empty() && is_sound(rect.min) && is_sound(rect.max))
            .collect();
        if known.is_empty() {
            return Self::default();
        }
        // slices of the plan from west to east, each from south to north
        let leaves = known.len().div_ceil(FAN);
        let slice = ((leaves as f64).sqrt().ceil() as usize).max(1) * FAN;
        known.sort_by(|a, b| a.1.middle().x.total_cmp(&b.1.middle().x).then(a.0.cmp(&b.0)));
        for part in known.chunks_mut(slice) {
            part.sort_by(|a, b| a.1.middle().y.total_cmp(&b.1.middle().y).then(a.0.cmp(&b.0)));
        }
        let mut levels = vec![known.iter().map(|(_, rect)| *rect).collect::<Vec<_>>()];
        while let Some(last) = levels.last()
            && last.len() > 1
        {
            let next = (last.chunks(FAN))
                .map(|part| part.iter().fold(Rect::EMPTY, |all, rect| all.union(*rect)))
                .collect();
            levels.push(next);
        }
        Self {
            items: known.into_iter().map(|(item, _)| item).collect(),
            levels,
        }
    }

    /// Calls for each thing whose box touches the rectangle, in no order that means anything.
    pub fn visit(&self, rect: &Rect, mut found: impl FnMut(u32)) {
        let Some(top) = self.levels.len().checked_sub(1) else {
            return;
        };
        let mut left = vec![(top, 0)];
        while let Some((level, place)) = left.pop() {
            if !self.levels[level][place].meets(rect) {
                continue;
            }
            if level == 0 {
                found(self.items[place]);
            } else {
                let below = self.levels[level - 1].len();
                left.extend((place * FAN..((place + 1) * FAN).min(below)).map(|child| (level - 1, child)));
            }
        }
    }

    /// The things whose box touches the rectangle, in the order of the list.
    pub fn within(&self, rect: &Rect) -> Vec<u32> {
        let mut all = Vec::new();
        self.visit(rect, |item| all.push(item));
        all.sort_unstable();
        all
    }

    /// Bytes on the heap.
    pub fn size(&self) -> usize {
        let boxes: usize = self.levels.iter().map(Vec::capacity).sum();
        self.items.capacity() * 4 + boxes * size_of::<Rect>()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_core::glam::DVec2;

    use super::*;

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]
        #[test]
        fn it_finds_what_looking_at_all_of_them_finds(
            boxes in prop::collection::vec((-1000.0..1000.0, -1000.0..1000.0, 0.0..300.0, 0.0..50.0), 0..400),
            at in (-1000.0..1000.0, -1000.0..1000.0, 0.0..400.0),
        ) {
            let boxes: Vec<Rect> = boxes
                .into_iter()
                .map(|(x, y, w, h)| Rect { min: DVec2::new(x, y), max: DVec2::new(x + w, y + h) })
                .collect();
            let asked = Rect::about(DVec2::new(at.0, at.1), at.2);
            let expected: Vec<u32> =
                (0..).zip(&boxes).filter(|(_, rect)| rect.meets(&asked)).map(|(item, _)| item).collect();
            prop_assert_eq!(Index::new(boxes).within(&asked), expected);
        }
    }

    #[test]
    fn broken_places_are_left_out() {
        let good = Rect::about(DVec2::ZERO, 1.0);
        let index = Index::new([
            Rect::about(DVec2::NAN, 1.0),
            Rect::about(DVec2::splat(1e300), 1.0),
            Rect::EMPTY,
            good,
        ]);
        assert_eq!(index.within(&Rect::about(DVec2::ZERO, 1e9)), [3]);
        assert!(Index::new([]).within(&good).is_empty());
    }
}
