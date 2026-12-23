// SPDX-License-Identifier: MPL-2.0
//! Lines in levels of detail: the farther one looks from, the fewer points they have.

use std::collections::{HashMap, HashSet};

use rsz_core::glam::DVec2;

use crate::index::Index;
use crate::plan::{Rect, is_sound};

/// How far a line may be from its true place in each level, metres. The first one has every point.
const TOLERANCES: [f64; 5] = [0.0, 1.5, 8.0, 40.0, 200.0];
/// How much of a pixel a line may be off.
const OFF: f64 = 0.5;

/// A line on the plan.
pub type Points = Box<[DVec2]>;

/// The lines of one level.
#[derive(Clone, Debug, Default)]
struct Level {
    lines: Vec<Points>,
    index: Index,
}

impl Level {
    fn new(lines: Vec<Points>) -> Self {
        let index = Index::new(lines.iter().map(|line| Rect::around(line.iter().copied())));
        Self { lines, index }
    }
}

/// Lines in levels of detail, to be found by their place.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    levels: Vec<Level>,
}

impl Lines {
    /// Of lines as exact as there are.
    pub fn new(exact: Vec<Points>) -> Self {
        let sound: Vec<Points> = exact
            .into_iter()
            .filter(|line| line.len() > 1 && line.iter().all(|point| is_sound(*point)))
            .collect();
        let coarser = TOLERANCES[1..].iter().map(|tolerance| coarse(&sound, *tolerance));
        let coarser: Vec<Level> = coarser.map(Level::new).collect();
        let levels = std::iter::once(Level::new(sound)).chain(coarser).collect();
        Self { levels }
    }

    /// The lines which touch a rectangle, exact enough for a scale in metres to a pixel.
    pub fn within(&self, rect: &Rect, scale: f64) -> impl Iterator<Item = &[DVec2]> {
        let level = self.level_for(scale);
        let found = level.map(|level| level.index.within(rect)).unwrap_or_default();
        let lines = level.map_or(&[][..], |level| &level.lines);
        found
            .into_iter()
            .filter_map(move |line| Some(&**lines.get(line as usize)?))
    }

    fn level_for(&self, scale: f64) -> Option<&Level> {
        let fit = TOLERANCES.partition_point(|tolerance| *tolerance <= scale * OFF);
        self.levels.get(fit.saturating_sub(1))
    }

    /// How many lines and points each level has.
    pub fn counts(&self) -> Vec<(usize, usize)> {
        let count = |level: &Level| (level.lines.len(), level.lines.iter().map(|line| line.len()).sum());
        self.levels.iter().map(count).collect()
    }

    /// The rectangle around all of them.
    pub fn bounds(&self) -> Rect {
        let points = self
            .levels
            .first()
            .into_iter()
            .flat_map(|level| level.lines.iter().flatten().copied());
        Rect::around(points)
    }

    /// Bytes on the heap.
    pub fn size(&self) -> usize {
        let line = |line: &Points| size_of::<Points>() + size_of_val(&**line);
        let level = |level: &Level| level.lines.iter().map(line).sum::<usize>() + level.index.size();
        self.levels.iter().map(level).sum()
    }
}

/// The lines with fewer points, on a grid fine enough not to be seen. Those which come to lie on one another are there once, so
/// that a yard is a few lines from afar.
fn coarse(lines: &[Points], tolerance: f64) -> Vec<Points> {
    let grid = 0.5 * tolerance;
    let mut known: HashSet<[i64; 4]> = HashSet::new();
    let mut result = Vec::new();
    for line in lines {
        let mut run: Vec<DVec2> = Vec::new();
        let mut last: Option<[i64; 2]> = None;
        for point in simplified(line, tolerance) {
            let cell = (point / grid).round();
            let here = [cell.x as i64, cell.y as i64];
            if let Some(from) = last
                && from != here
            {
                let (low, high) = if from < here { (from, here) } else { (here, from) };
                if known.insert([low[0], low[1], high[0], high[1]]) {
                    if run.is_empty() {
                        run.push(DVec2::new(from[0] as f64, from[1] as f64) * grid);
                    }
                    run.push(cell * grid);
                } else if !run.is_empty() {
                    result.push(std::mem::take(&mut run).into());
                }
            }
            last = Some(here);
        }
        if !run.is_empty() {
            result.push(run.into());
        }
    }
    result
}

/// The points of a line needed to stay within the tolerance of it (Douglas and Peucker).
pub(crate) fn simplified(line: &[DVec2], tolerance: f64) -> Vec<DVec2> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut kept = vec![false; line.len()];
    (kept[0], kept[line.len() - 1]) = (true, true);
    let mut left = vec![(0, line.len() - 1)];
    while let Some((from, to)) = left.pop() {
        let mut worst = (tolerance, None);
        for between in from + 1..to {
            let away = distance_to(line[from], line[to], line[between]);
            if away > worst.0 {
                worst = (away, Some(between));
            }
        }
        if let Some(between) = worst.1 {
            kept[between] = true;
            left.extend([(from, between), (between, to)]);
        }
    }
    (line.iter().zip(kept))
        .filter(|(_, kept)| *kept)
        .map(|(point, _)| *point)
        .collect()
}

/// Lines which end where others begin, put together, so that dashes run on over them.
pub(crate) fn joined<P: Copy>(lines: Vec<Vec<P>>, cell: impl Fn(P) -> [i64; 2]) -> Vec<Vec<P>> {
    let mut ends: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (at, line) in lines.iter().enumerate() {
        for end in [line.first(), line.last()].into_iter().flatten() {
            ends.entry(cell(*end)).or_default().push(at);
        }
    }
    let mut left: Vec<Option<Vec<P>>> = lines.into_iter().map(Some).collect();
    let mut found = Vec::new();
    for at in 0..left.len() {
        let Some(mut line) = left[at].take() else { continue };
        for _ in 0..2 {
            while let Some(end) = line.last().map(|end| cell(*end))
                && let Some(mut next) = ends
                    .get(&end)
                    .into_iter()
                    .flatten()
                    .find_map(|other| left[*other].take())
            {
                if next.first().is_none_or(|first| cell(*first) != end) {
                    next.reverse();
                }
                line.extend(next.into_iter().skip(1));
            }
            // and the same at its start
            line.reverse();
        }
        found.push(line);
    }
    found
}

/// The point of a stretch nearest to a point.
pub(crate) fn nearest_on(from: DVec2, to: DVec2, point: DVec2) -> DVec2 {
    let way = to - from;
    let length = way.length_squared();
    if length == 0.0 {
        return from;
    }
    from + way * ((point - from).dot(way) / length).clamp(0.0, 1.0)
}

/// How far a point is from a stretch.
pub(crate) fn distance_to(from: DVec2, to: DVec2, point: DVec2) -> f64 {
    nearest_on(from, to, point).distance(point)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(points: usize) -> Vec<DVec2> {
        let at = |i: usize| DVec2::new(i as f64 * 5.0, 300.0 * (i as f64 * 0.01).sin());
        (0..points).map(at).collect()
    }

    #[test]
    fn a_simpler_line_stays_near_the_true_one() {
        let line = wave(2000);
        for tolerance in [1.5, 8.0, 40.0] {
            let simple = simplified(&line, tolerance);
            assert!(simple.len() < line.len() / 10);
            assert_eq!((simple[0], simple[simple.len() - 1]), (line[0], line[1999]));
            for point in &line {
                let away = (simple.windows(2))
                    .map(|pair| distance_to(pair[0], pair[1], *point))
                    .fold(f64::MAX, f64::min);
                assert!(away <= tolerance + 1e-9);
            }
        }
    }

    #[test]
    fn a_level_fits_the_scale_and_far_away_tracks_side_by_side_are_one() {
        let track = |x: f64| vec![DVec2::new(x, 0.0), DVec2::new(x, 9000.0)].into_boxed_slice();
        let lines = Lines::new(
            (0..12)
                .map(|i| track(f64::from(i) * 4.5))
                .chain([wave(500).into()])
                .collect(),
        );
        let all = lines.bounds();
        let points = |scale| lines.within(&all, scale).map(<[_]>::len).sum::<usize>();
        assert_eq!(points(1.0), 524);
        assert!(points(20.0) < 60);
        assert_eq!(
            lines
                .within(&all, 500.0)
                .filter(|line| line[1].y > 8000.0)
                .count(),
            1
        );
        assert_eq!(
            lines
                .within(&Rect::about(DVec2::new(9.0, 4000.0), 1.0), 0.5)
                .count(),
            1
        );
        assert_eq!(lines.counts()[0], (13, 524));
        assert!(lines.size() > 524 * 16);
    }

    #[test]
    fn lines_are_joined_whichever_way_they_go() {
        let lines = vec![
            vec![2, 3],
            vec![9, 8],
            vec![4, 3],
            vec![1, 2],
            vec![7, 8],
            vec![5, 6, 5],
        ];
        let joined = joined(lines, |point: i64| [point, 0]);
        assert_eq!(joined, [vec![1, 2, 3, 4], vec![9, 8, 7], vec![5, 6, 5]]);
    }

    #[test]
    fn lines_with_broken_numbers_are_left_out() {
        let lines = Lines::new(vec![
            [DVec2::ZERO, DVec2::NAN].into(),
            [DVec2::ZERO].into(),
            [DVec2::ZERO, DVec2::splat(f64::INFINITY)].into(),
        ]);
        assert_eq!(lines.counts(), [(0, 0); 5]);
        assert!(
            Lines::default()
                .within(&Rect::about(DVec2::ZERO, 1.0), 1.0)
                .next()
                .is_none()
        );
    }
}
