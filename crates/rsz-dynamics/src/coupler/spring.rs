// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/couplerphysics.cpp
//! The spring devices of a vehicle end, two of them pressed against each other, and their friction.

use crate::num::{clamp, max, min};
use serde::{Deserialize, Serialize};

/// The deflection of a curve at a force is found within this many iterations.
const INVERSE_ITERATIONS: usize = 50;
/// The force two devices share is found within this many halvings.
const SERIES_ITERATIONS: usize = 60;
/// Of the search for the range the force lies in.
const FORCE_RANGE_ITERATIONS: usize = 40;

/// Force-deflection characteristic of the spring device of one vehicle end, its buffers or its draw gear:
/// `F(d) = F_end * ((1 - p) * u + p * u^3)`, `u = d / travel`, `F_end = stiffness * travel`.
///
/// `p`, the progression, of 0 gives a linear spring; towards 1 it's soft at first and stiffens towards the end of the
/// travel, as ring springs and elastomer pads do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpringCurve {
    /// Secant stiffness, up to the end of the travel, N/m.
    pub stiffness: f64,
    /// m; 0 or less for a device that doesn't give at all.
    pub travel: f64,
    /// 0 to 0.9.
    pub progression: f64,
}

impl Default for SpringCurve {
    fn default() -> Self {
        Self::new(1.0, 0.1, 0.0)
    }
}

impl SpringCurve {
    /// A device which doesn't give at all.
    pub const RIGID: Self = Self::new(1.0, 0.0, 0.0);

    /// The curve of the stiffness \[N/m\], the travel \[m\] and the progression.
    pub const fn new(stiffness: f64, travel: f64, progression: f64) -> Self {
        Self {
            stiffness,
            travel,
            progression,
        }
    }

    /// The force at the end of the travel, N.
    pub fn end_force(&self) -> f64 {
        self.stiffness * self.travel
    }

    /// The force at the deflection \[m\], held within the travel, N.
    pub fn force(&self, deflection: f64) -> f64 {
        if self.travel <= 0.0 || deflection <= 0.0 {
            return 0.0;
        }
        let u = min(deflection / self.travel, 1.0);
        self.end_force() * ((1.0 - self.progression) * u + self.progression * u * u * u)
    }

    /// The deflection at the force \[N\], m: the end of the travel at the end force and past it.
    pub fn deflection(&self, force: f64) -> f64 {
        if self.travel <= 0.0 || force <= 0.0 {
            return 0.0;
        }
        let f = force / self.end_force();
        if f >= 1.0 {
            return self.travel;
        }
        if self.progression <= 0.0 {
            return f * self.travel;
        }
        // the curve is rising and convex, so Newton's method from the end of the travel closes in from above
        let mut u = 1.0_f64;
        let mut step = 1.0_f64;
        for _ in 0..INVERSE_ITERATIONS {
            // a NaN ends it too
            let going = step.abs() > 1e-15;
            if !going {
                break;
            }
            let value = self.progression * u * u * u + (1.0 - self.progression) * u - f;
            let slope = 3.0 * self.progression * u * u + (1.0 - self.progression);
            step = value / slope;
            u -= step;
        }
        clamp(u, 0.0, 1.0) * self.travel
    }

    /// The energy the device takes in along the curve up to the deflection \[m\], J.
    pub fn energy(&self, deflection: f64) -> f64 {
        if self.travel <= 0.0 || deflection <= 0.0 {
            return 0.0;
        }
        let u = min(deflection / self.travel, 1.0);
        self.end_force()
            * self.travel
            * ((1.0 - self.progression) * u * u / 2.0 + self.progression * u * u * u * u / 4.0)
    }

    pub(super) fn shorter_than(&self, other: &Self) -> bool {
        (self.travel, self.stiffness, self.progression) <= (other.travel, other.stiffness, other.progression)
    }
}

/// Two devices pressed against each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SeriesSplit {
    /// N.
    pub force: f64,
    /// Deflection of the first device, m.
    pub first: f64,
    /// Of the second one, m.
    pub second: f64,
}

/// The devices of both ends pressed against each other: they carry the same force, their deflections add up to the one
/// given \[m\]. Past the end of the travel of one, the other one takes the rest. The result doesn't depend on the order
/// of the two.
pub fn series(first: &SpringCurve, second: &SpringCurve, deflection: f64) -> SeriesSplit {
    if deflection <= 0.0 {
        return SeriesSplit::default();
    }
    if second.travel <= 0.0 {
        return SeriesSplit {
            force: first.force(deflection),
            first: min(deflection, first.travel),
            second: 0.0,
        };
    }
    if first.travel <= 0.0 {
        return SeriesSplit {
            force: second.force(deflection),
            first: 0.0,
            second: min(deflection, second.travel),
        };
    }
    if first == second {
        let half = min(deflection / 2.0, first.travel);
        return SeriesSplit {
            force: first.force(half),
            first: half,
            second: half,
        };
    }
    let top = max(first.end_force(), second.end_force());
    if deflection >= first.travel + second.travel {
        return SeriesSplit {
            force: top,
            first: first.travel,
            second: second.travel,
        };
    }
    let known = force_range(first, second, deflection, top);
    let force = bisect(first, second, deflection, top, known);
    SeriesSplit {
        force,
        first: first.deflection(force),
        second: second.deflection(force),
    }
}

/// The force at which the deflections of both add up to the given one, by halving the range from 0 to the top. The sum
/// doesn't depend on the order of the devices, so neither does the result.
///
/// Below the first of the known forces the sum is known to be short of the deflection, from the second one on it's known not
/// to be: there it isn't calculated. Infinite ones know nothing, and the result is the same to the bit.
pub(super) fn bisect(
    first: &SpringCurve,
    second: &SpringCurve,
    deflection: f64,
    top: f64,
    known: (f64, f64),
) -> f64 {
    let mut low = 0.0;
    let mut high = top;
    for _ in 0..SERIES_ITERATIONS {
        let middle = 0.5 * (low + high);
        // nothing between the two any more: the rest of the halvings would find the same
        let last = middle == low || middle == high;
        let short = middle < known.0
            || (middle < known.1 && first.deflection(middle) + second.deflection(middle) < deflection);
        if short {
            low = middle;
        } else {
            high = middle;
        }
        if last {
            break;
        }
    }
    0.5 * (low + high)
}

/// The forces the one [`bisect`] looks for lies between, close to each other: found from the deflections, whose forces take no
/// search. The curves have to rise (a progression up to 1); infinite when the forces found don't stand clear of the rounding.
pub(super) fn force_range(
    first: &SpringCurve,
    second: &SpringCurve,
    deflection: f64,
    top: f64,
) -> (f64, f64) {
    const UNKNOWN: (f64, f64) = (f64::NEG_INFINITY, f64::INFINITY);
    let rises = |curve: &SpringCurve| curve.progression <= 1.0 && curve.end_force() > 0.0;
    if !(rises(first) && rises(second)) {
        return UNKNOWN;
    }
    let slope = |curve: &SpringCurve, deflection: f64| {
        let u = deflection / curve.travel;
        curve.stiffness * ((1.0 - curve.progression) + 3.0 * curve.progression * u * u)
    };
    // the deflection of the first one at which both give the same force: Newton's method, kept in the shrinking range
    let mut least = max(deflection - second.travel, 0.0);
    let mut most = min(deflection, first.travel);
    let mut split = 0.5 * (least + most);
    for _ in 0..FORCE_RANGE_ITERATIONS {
        let excess = first.force(split) - second.force(deflection - split);
        if excess > 0.0 {
            most = split;
        } else {
            least = split;
        }
        let next = split - excess / (slope(first, split) + slope(second, deflection - split));
        let next = if next >= least && next <= most {
            next
        } else {
            0.5 * (least + most)
        };
        let step = (next - split).abs();
        split = next;
        // the next step would be the square of it
        if step <= 1e-9 * (first.travel + second.travel) {
            break;
        }
    }
    // one of them at the end of its travel, the other one takes the rest
    let force = max(first.force(split), second.force(deflection - split));
    let (below, above) = (force - 1e-12 * top, force + 1e-12 * top);
    let sum = |force| first.deflection(force) + second.deflection(force);
    let rounding = 1e-14 * (first.travel + second.travel);
    if sum(below) < deflection - rounding && sum(above) > deflection + rounding {
        (below, above)
    } else {
        UNKNOWN
    }
}

/// Friction (Coulomb) hysteresis of a spring device.
///
/// The force follows the loading curve while the deflection grows, drops to the unloading curve when it shrinks, and in
/// between moves along a stiff transition line, as the friction of ring springs or of the wedges of a draw gear holds
/// the device until the force changes enough.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hysteresis {
    /// Carried at the last update, N.
    pub force: f64,
    /// At the last update, m.
    pub deflection: f64,
}

impl Hysteresis {
    /// The force at the new deflection, given the force of the loading and of the unloading curve there, and the
    /// stiffness of the transition between them \[N/m\].
    pub fn update(&mut self, deflection: f64, loading: f64, unloading: f64, transition: f64) -> f64 {
        self.force = clamp(
            self.force + transition * (deflection - self.deflection),
            min(unloading, loading),
            loading,
        );
        self.deflection = deflection;
        self.force
    }

    /// The device released.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
