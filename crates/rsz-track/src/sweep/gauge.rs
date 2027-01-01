// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): editor/editorGauge.cpp (sections)
//! How the structure gauge below the platforms widens along a line, by the standard PKP PLK ST-T2.

/// The points of the paths lie at the foot of the rail, the gauge is measured from its head, metres.
pub(super) const RAIL_HEIGHT: f64 = 0.18;
/// The widening runs up ahead of the change: on the inner side from 20 m before it, on the outer side from 26 m to 6 m before it.
const INNER_LEAD: f64 = 20.0;
const OUTER_LEAD: f64 = 26.0;
const OUTER_FULL: f64 = 6.0;

/// The widening at a place, metres. 0 is the right side, 1 the left one, as in the original.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gauge {
    /// By the radius.
    pub widening: [f64; 2],
    /// The cant: above 0 on the inner side of the curve, below on the outer one.
    pub cant: [f64; 2],
}

/// The sharpest curve the gauge still widens for, metres. The table of the standard ends at 150 m and its formula has no end: 13 m for a
/// curve of 3.8 m. MaSzyna stops here since #1194.
const SHARPEST: f64 = 50.0;

/// On the inner and on the outer side of a curve.
fn widening(radius: f64) -> [f64; 2] {
    if radius >= 250.0 {
        [3.75 / radius; 2]
    } else {
        let radius = radius.max(SHARPEST);
        [(50.0 / radius - 0.185).max(0.0), (60.0 / radius - 0.225).max(0.0)]
    }
}

/// Values at the points of a line, straight between them and going on past the ends.
struct Field<'a> {
    chainage: &'a [f64],
    values: Vec<f64>,
    sums: Vec<f64>,
}

impl<'a> Field<'a> {
    fn new(chainage: &'a [f64], values: Vec<f64>) -> Self {
        let mut sums = Vec::with_capacity(values.len());
        let mut sum = 0.0;
        for index in 0..values.len() {
            if index > 0 {
                sum += 0.5 * (values[index - 1] + values[index]) * (chainage[index] - chainage[index - 1]);
            }
            sums.push(sum);
        }
        Self {
            chainage,
            values,
            sums,
        }
    }

    fn sum(&self, at: f64) -> f64 {
        let last = self.chainage.len() - 1;
        if at <= self.chainage[0] {
            return self.values[0] * (at - self.chainage[0]);
        }
        if at >= self.chainage[last] {
            return self.sums[last] + self.values[last] * (at - self.chainage[last]);
        }
        let next = self
            .chainage
            .partition_point(|chainage| *chainage <= at)
            .clamp(1, last);
        let before = next - 1;
        let span = self.chainage[next] - self.chainage[before];
        let offset = at - self.chainage[before];
        let start = self.values[before];
        let value = if span > 0.0 {
            start + (self.values[next] - start) * offset / span
        } else {
            start
        };
        self.sums[before] + 0.5 * (start + value) * offset
    }

    /// The larger of the means over the stretch from `near` to `far` ahead of the point, and over the one behind it.
    fn ahead(&self, at: f64, near: f64, far: f64) -> f64 {
        let mean = |from: f64, to: f64| (self.sum(to) - self.sum(from)) / (to - from);
        mean(at + near, at + far).max(mean(at - far, at - near))
    }
}

/// The gauge at the points of a line, by how far along it they are (rising), its curvature there (1/m, above 0 to the left) and its
/// cant (metres). All three are as long.
pub(super) fn along(chainage: &[f64], curvature: &[f64], cant: &[f64]) -> Vec<Gauge> {
    let mut result = vec![Gauge::default(); chainage.len()];
    if chainage.is_empty() {
        return result;
    }
    for side in 0..2 {
        let field = |inner: bool, value: &dyn Fn(usize, f64) -> f64| {
            let values = (curvature.iter().enumerate())
                .map(|(index, curvature)| {
                    let own = (*curvature > 0.0) == (side == 1);
                    if curvature.abs() < 1e-6 || own != inner {
                        0.0
                    } else {
                        value(index, 1.0 / curvature.abs())
                    }
                })
                .collect();
            Field::new(chainage, values)
        };
        let widened = [
            field(true, &|_, radius| widening(radius)[0]),
            field(false, &|_, radius| widening(radius)[1]),
        ];
        let canted = [true, false].map(|inner| field(inner, &|index, _| cant[index]));
        for (gauge, at) in result.iter_mut().zip(chainage) {
            let inner = |field: &Field<'_>| field.ahead(*at, 0.0, INNER_LEAD);
            let outer = |field: &Field<'_>| field.ahead(*at, OUTER_FULL, OUTER_LEAD);
            gauge.widening[side] = inner(&widened[0]) + outer(&widened[1]);
            gauge.cant[side] = inner(&canted[0]) - outer(&canted[1]);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_widens_ahead_of_a_curve() {
        // 100 m straight, then to the left with 300 m
        let chainage: Vec<f64> = (0..400).map(|at| f64::from(at) * 0.5).collect();
        let curvature: Vec<f64> = chainage
            .iter()
            .map(|at| if *at >= 100.0 { 1.0 / 300.0 } else { 0.0 })
            .collect();
        let gauge = along(&chainage, &curvature, &vec![0.0; 400]);
        let full = 3.75 / 300.0;
        assert_eq!(gauge[100].widening, [0.0; 2]);
        // 13 m before it 7 of the 20 m ahead of the left side, the inner one, are in the curve, and 13 of the 20 m of the right one
        assert!(
            (gauge[174].widening[1] - full * 0.35).abs() < 2e-4,
            "{:?}",
            gauge[174]
        );
        assert!((gauge[174].widening[0] - full * 0.65).abs() < 2e-4);
        for side in gauge[260].widening {
            assert!((side - full).abs() < 1e-9);
        }
        assert!(along(&[], &[], &[]).is_empty());
    }

    #[test]
    fn curves_under_50_m_are_widened_as_one_of_50_m() {
        // the numbers of tests/unit/test_gauge_sections_characterisation.cpp and test_gauge_outline.cpp
        for radius in [50.0, 30.0, 20.0, 3.8] {
            assert_eq!(
                widening(radius),
                [50.0 / 50.0 - 0.185, 60.0 / 50.0 - 0.225],
                "{radius}"
            );
        }
        for radius in [80.0, 100.0, 150.0, 180.0, 220.0, 249.0] {
            assert_eq!(widening(radius), [50.0 / radius - 0.185, 60.0 / radius - 0.225]);
        }
        for radius in [250.0, 300.0, 1000.0] {
            assert_eq!(widening(radius), [3.75 / radius; 2]);
        }
    }
}
