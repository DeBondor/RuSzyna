// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scene.cpp
//! Finds what is near a point: the world is laid out in squares of 250 m, in the order of the original, on which it
//! depends which of two tracks ending in one point is found first.

use std::collections::HashMap;

use rsz_core::glam::DVec3;

/// The side of a cell, metres.
pub(crate) const CELL: f64 = 250.0;
/// The side of a section, a square of cells, metres.
const SECTION: f64 = 1000.0;
/// Half the number of sections along a side of the world of the original. Only moves the numbers of the sections.
const HALF_WORLD: f64 = 250.0;
/// What is farther out than that isn't a place: a million kilometres.
const FAR: f64 = 1e9;
/// What covers more cells than that is looked at wherever one looks.
const MOST_CELLS: i64 = 4096;

/// A cell: its column and its row.
pub(crate) type Key = (i64, i64);

fn cell(x: f64) -> i64 {
    let section = (x / SECTION + HALF_WORLD).floor();
    let centre = (section - HALF_WORLD) * SECTION + SECTION / 2.0;
    let cell = ((x - (centre - SECTION / 2.0)) / CELL).floor().clamp(0.0, 3.0);
    section as i64 * 4 + cell as i64
}

/// Whether a point is a place in the world.
pub(crate) fn is_place(point: DVec3) -> bool {
    // false for what isn't a number
    point.x.abs() < FAR && point.z.abs() < FAR
}

/// The cell of a point which is a place.
pub(crate) fn key(point: DVec3) -> Key {
    (cell(point.x), cell(point.z))
}

/// The cells of the section a point is in, in the order of the original, and where their middles are.
pub(crate) fn of_section(point: DVec3) -> impl Iterator<Item = (Key, DVec3)> {
    let first = |key: i64| key.div_euclid(4) * 4;
    let middle = |key: i64| (key as f64 / 4.0 - HALF_WORLD) * SECTION + CELL / 2.0;
    let place = is_place(point).then(|| (first(cell(point.x)), first(cell(point.z))));
    place.into_iter().flat_map(move |(column, row)| {
        (row..row + 4).flat_map(move |row| {
            (column..column + 4)
                .map(move |column| ((column, row), DVec3::new(middle(column), 0.0, middle(row))))
        })
    })
}

/// Numbers of things by the cells they are in.
#[derive(Clone, Debug, Default)]
pub(crate) struct Cells {
    cells: HashMap<Key, Vec<u32>>,
    everywhere: Vec<u32>,
}

impl Cells {
    /// Puts a thing into the cell of a point. One put there twice in a row is there once.
    pub fn insert(&mut self, item: u32, point: DVec3) {
        if is_place(point) {
            let cell = self.cells.entry(key(point)).or_default();
            if cell.last() != Some(&item) {
                cell.push(item);
            }
        }
    }

    /// Puts a thing into all the cells its box touches.
    pub fn insert_box(&mut self, item: u32, low: DVec3, high: DVec3) {
        if !is_place(low) || !is_place(high) {
            return;
        }
        let (columns, rows) = (cell(low.x)..=cell(high.x), cell(low.z)..=cell(high.z));
        let count = |range: &std::ops::RangeInclusive<i64>| range.end() - range.start() + 1;
        if count(&columns).saturating_mul(count(&rows)) > MOST_CELLS {
            self.everywhere.push(item);
            return;
        }
        for column in columns {
            for row in rows.clone() {
                self.cells.entry((column, row)).or_default().push(item);
            }
        }
    }

    /// Takes a thing out of the cells its box touches.
    pub fn remove_box(&mut self, item: u32, low: DVec3, high: DVec3) {
        self.everywhere.retain(|other| *other != item);
        self.for_each_cell(low, high, |cell| cell.retain(|other| *other != item));
    }

    fn for_each_cell(&mut self, low: DVec3, high: DVec3, mut act: impl FnMut(&mut Vec<u32>)) {
        if !is_place(low) || !is_place(high) {
            return;
        }
        for column in cell(low.x)..=cell(high.x) {
            for row in cell(low.z)..=cell(high.z) {
                if let Some(cell) = self.cells.get_mut(&(column, row)) {
                    act(cell);
                }
            }
            if self.cells.is_empty() {
                return;
            }
        }
    }

    /// What is in the cell of a point, in the order it was put there.
    pub fn at(&self, point: DVec3) -> &[u32] {
        if !is_place(point) {
            return &[];
        }
        self.of(key(point))
    }

    /// What is in a cell, in the order it was put there.
    pub fn of(&self, cell: Key) -> &[u32] {
        self.cells.get(&cell).map_or(&[], Vec::as_slice)
    }

    /// What is in the cells within a distance of a point, each once, in the order of the numbers.
    pub fn near(&self, point: DVec3, reach: f64) -> Vec<u32> {
        let mut found = self.everywhere.clone();
        // a reach over many cells is looked for among those there are
        let reach = if reach.is_finite() { reach.max(0.0) } else { 0.0 };
        let (low, high) = (point - reach, point + reach);
        if is_place(low) && is_place(high) {
            let (columns, rows) = (cell(low.x)..=cell(high.x), cell(low.z)..=cell(high.z));
            let count = (columns.end() - columns.start() + 1).saturating_mul(rows.end() - rows.start() + 1);
            if count > self.cells.len() as i64 {
                for ((column, row), items) in &self.cells {
                    if columns.contains(column) && rows.contains(row) {
                        found.extend(items);
                    }
                }
            } else {
                for column in columns {
                    for row in rows.clone() {
                        found.extend(self.cells.get(&(column, row)).into_iter().flatten());
                    }
                }
            }
        }
        found.sort_unstable();
        found.dedup();
        found
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn cells_as_the_original_lays_them_out() {
        for (x, expected) in [
            (0.0, 1000),
            (249.9, 1000),
            (250.0, 1001),
            (-0.1, 999),
            (-250.1, 998),
            (1000.0, 1004),
        ] {
            assert_eq!(cell(x), expected, "{x}");
        }
        // so near zero that it rounds into the section on the other side
        assert_eq!(cell(-1e-15), 1000);
    }

    #[test]
    fn the_cells_of_a_section() {
        let point = DVec3::new(-10.0, 300.0, 1400.0);
        let cells: Vec<_> = of_section(point).collect();
        assert_eq!(cells.len(), 16);
        assert_eq!(cells[0], ((996, 1004), DVec3::new(-875.0, 0.0, 1125.0)));
        assert_eq!(cells[1].0, (997, 1004));
        assert_eq!(cells[7], (key(point), DVec3::new(-125.0, 0.0, 1375.0)));
        assert_eq!(of_section(DVec3::NAN).count(), 0);
    }

    #[test]
    fn the_first_one_put_there_is_found_first() {
        let mut cells = Cells::default();
        let point = DVec3::new(10.0, 5.0, -10.0);
        for item in [7, 7, 3, 7] {
            cells.insert(item, point);
        }
        cells.insert(9, DVec3::NAN);
        cells.insert(9, DVec3::splat(1e13));
        assert_eq!(cells.at(DVec3::new(100.0, 0.0, -100.0)), [7, 3, 7]);
        assert!(cells.at(DVec3::NAN).is_empty() && cells.at(-point).is_empty());
    }

    #[test]
    fn what_is_too_large_is_found_everywhere() {
        let mut cells = Cells::default();
        cells.insert_box(1, DVec3::splat(-9e8), DVec3::splat(9e8));
        cells.insert_box(2, DVec3::ZERO, DVec3::splat(400.0));
        assert_eq!(cells.near(DVec3::splat(200.0), 1.0), [1, 2]);
        assert_eq!(cells.near(DVec3::splat(20_000.0), 1.0), [1]);
        assert_eq!(cells.near(DVec3::splat(20_000.0), 1e8), [1, 2]);
        cells.remove_box(1, DVec3::ZERO, DVec3::ZERO);
        cells.remove_box(2, DVec3::ZERO, DVec3::splat(400.0));
        assert!(cells.near(DVec3::splat(200.0), 1.0).is_empty());
    }

    proptest! {
        #[test]
        fn a_box_is_found_from_anywhere_near(
            x in -5000.0..5000.0, z in -5000.0..5000.0, w in 0.0..900.0, h in 0.0..900.0,
            u in 0.0..1.0, v in 0.0..1.0, reach in 0.0..300.0, angle in 0.0..std::f64::consts::TAU,
        ) {
            let mut cells = Cells::default();
            let low = DVec3::new(x, 0.0, z);
            cells.insert_box(4, low, low + DVec3::new(w, 0.0, h));
            let inside = low + DVec3::new(u * w, 0.0, v * h);
            let away = DVec3::new(f64::cos(angle), 0.0, f64::sin(angle)) * reach * 0.999;
            prop_assert_eq!(cells.near(inside + away, reach), vec![4]);
        }
    }
}
