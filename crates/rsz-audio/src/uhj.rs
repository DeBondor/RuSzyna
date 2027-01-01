// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audiorenderer.cpp (output_modes, `uhj`)
//! UHJ: the sound of all sides folded into two channels, for a decoder which unfolds it again; on plain speakers it is a wide stereo.
//! The original asks its library for it.

use crate::dsp::{BLOCK, settle};

/// The matrix of the two channel UHJ of Michael Gerzon, for W, X (ahead) and Y (left) with W at -3 dB: the sum, and the difference,
/// of which the first two go 90 degrees ahead.
const SUM: [f32; 2] = [0.939_692_6, 0.185_574];
const DIFFERENCE: [f32; 3] = [-0.342_020_1, 0.509_860_4, 0.655_451_6];
/// Brings a sound from ahead to the power it has in plain stereo.
const LEVEL: f32 = 1.587;
/// The same for a sound without a side, which only W carries.
const ALL_AROUND: f32 = 1.26;

/// Two chains of all-passes, a quarter of a turn apart from 20 Hz to nearly the end of the band, the first one a sample late.
const CHAINS: [[f32; 4]; 2] = [
    [0.479_400_87, 0.876_218_5, 0.976_597_6, 0.997_499_3],
    [0.161_758_5, 0.733_028_95, 0.945_349_7, 0.990_599_16],
];

/// The volumes on W, X and Y of a sound from `way`: to the right, up and ahead, its length telling how much of a side it has.
pub(crate) fn volumes(way: [f32; 3]) -> [f32; 3] {
    let placed = way.iter().map(|part| part * part).sum::<f32>().sqrt().min(1.0);
    let whole = placed + (1.0 - placed) * ALL_AROUND;
    [
        std::f32::consts::FRAC_1_SQRT_2 * whole * LEVEL,
        way[2] * LEVEL,
        -way[0] * LEVEL,
    ]
}

/// A chain of four all-passes of the second order, with what each remembers.
#[derive(Clone, Debug)]
struct Chain {
    shares: [f32; 4],
    before: [[f32; 4]; 4],
}

impl Chain {
    fn new(roots: [f32; 4]) -> Self {
        Self {
            shares: roots.map(|root| root * root),
            before: [[0.0; 4]; 4],
        }
    }

    fn process(&mut self, sample: f32) -> f32 {
        let mut value = sample;
        for (share, [x1, x2, y1, y2]) in self.shares.iter().zip(&mut self.before) {
            let out = share * (value + *y2) - *x2;
            (*x2, *x1) = (*x1, value);
            (*y2, *y1) = (*y1, out);
            value = out;
        }
        value
    }
}

/// Folds W, X and Y into two channels.
#[derive(Clone, Debug)]
pub(crate) struct Encoder {
    /// Of the sum, of the part of the difference in phase with it, and of the part ahead.
    chains: [Chain; 3],
    /// The first two are a sample late.
    late: [f32; 2],
}

impl Default for Encoder {
    fn default() -> Self {
        let [first, second] = CHAINS;
        Self {
            chains: [Chain::new(first), Chain::new(first), Chain::new(second)],
            late: [0.0; 2],
        }
    }
}

impl Encoder {
    /// Takes the planes W, X and Y and leaves the left and the right in the first two.
    pub fn process(&mut self, [w, x, y]: [&[f32; BLOCK]; 3], out: &mut [[f32; BLOCK]]) {
        let [left, right, ..] = out else { return };
        for index in 0..BLOCK {
            let (w, x, y) = (w[index], x[index], y[index]);
            let sum = SUM[0] * w + SUM[1] * x;
            let ahead = DIFFERENCE[0] * w + DIFFERENCE[1] * x;
            let [of_sum, of_side, of_ahead] = &mut self.chains;
            let now = [of_sum.process(sum), of_side.process(DIFFERENCE[2] * y)];
            let [sum, side] = std::mem::replace(&mut self.late, now);
            let difference = side + of_ahead.process(ahead);
            left[index] = (sum + difference) * 0.5;
            right[index] = (sum - difference) * 0.5;
        }
        for chain in &mut self.chains {
            chain.before.as_flattened_mut().iter_mut().for_each(settle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    /// The amplitudes of the left and the right, and how far the left is ahead of the right in degrees, for a tone from there.
    fn heard(way: [f32; 3], frequency: f32) -> [f32; 3] {
        let gains = volumes(way);
        let mut encoder = Encoder::default();
        let mut parts = [[0.0_f64; 2]; 2];
        let blocks = 48_000 / BLOCK;
        for block in 0..blocks * 2 {
            let angle = |index: usize| TAU * (frequency * (block * BLOCK + index) as f32 / 48_000.0).fract();
            let planes = gains.map(|gain| std::array::from_fn(|index| gain * angle(index).sin()));
            let mut out = [[0.0; BLOCK]; 2];
            encoder.process(planes.each_ref(), &mut out);
            if block >= blocks {
                for (part, out) in parts.iter_mut().zip(&out) {
                    for (index, sample) in out.iter().enumerate() {
                        let (sin, cos) = f64::from(angle(index)).sin_cos();
                        part[0] += f64::from(*sample) * sin;
                        part[1] += f64::from(*sample) * cos;
                    }
                }
            }
        }
        let size = |part: [f64; 2]| (part[0].hypot(part[1]) / (blocks * BLOCK) as f64 * 2.0) as f32;
        let turn = |part: [f64; 2]| part[1].atan2(part[0]).to_degrees();
        let ahead = (turn(parts[0]) - turn(parts[1]) + 540.0).rem_euclid(360.0) - 180.0;
        [size(parts[0]), size(parts[1]), ahead as f32]
    }

    #[test]
    fn the_sides_are_folded_as_the_matrix_says() {
        for frequency in [100.0, 1000.0, 8000.0] {
            let [left, right, ahead] = heard([0.0, 0.0, 1.0], frequency);
            assert!(
                (left - right).abs() < 0.02 && (left.hypot(right) - 1.0).abs() < 0.03,
                "{left} {right}"
            );
            // half the difference over half the sum, on both sides: 2 atan(0.268 / 0.850)
            assert!((ahead - 35.0).abs() < 2.0, "{frequency}: {ahead}");
            // from behind the two are far apart in phase, which is what a decoder tells it by
            let [left, right, behind] = heard([0.0, 0.0, -1.0], frequency);
            assert!(
                (left - right).abs() < 0.02 && behind.abs() > 100.0,
                "{frequency}: {behind}"
            );
            let [left, right, _] = heard([-1.0, 0.0, 0.0], frequency);
            assert!(left > 3.0 * right, "{left} {right}");
            let [of_right, of_left] = [
                heard([1.0, 0.0, 0.0], frequency),
                heard([-1.0, 0.0, 0.0], frequency),
            ];
            assert!(
                (of_right[1] - of_left[0]).abs() < 0.02,
                "{of_right:?} {of_left:?}"
            );
            let [left, right, _] = heard([0.0; 3], frequency);
            assert!((left.hypot(right) - 1.0).abs() < 0.03, "{left} {right}");
        }
    }
}
