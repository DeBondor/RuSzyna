// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp, physics/brakes.h
//! Reservoirs and brake cylinders.
//!
//! What flows in a step waits beside the air until [`Reservoir::act`], so all the flows of a step go by the pressures it
//! began with.

use crate::flow::max;
use serde::{Deserialize, Serialize};

/// A reservoir of air: also a pipe, or a chamber of a valve.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reservoir {
    capacity: f64,
    volume: f64,
    pending: f64,
}

impl Default for Reservoir {
    /// One litre without pressure.
    fn default() -> Self {
        Self {
            capacity: 1.0,
            volume: 0.0,
            pending: 0.0,
        }
    }
}

impl Reservoir {
    /// An empty reservoir of `capacity` litres.
    pub fn new(capacity: f64) -> Self {
        Self {
            capacity,
            ..Self::default()
        }
    }

    /// Changes the capacity and leaves the air, so the pressure changes (`CreateCap`).
    pub fn set_capacity(&mut self, capacity: f64) {
        self.capacity = capacity;
    }

    /// Fills the reservoir to a pressure and forgets what was to flow (`CreatePress`).
    pub fn fill(&mut self, pressure: f64) {
        self.volume = self.capacity * pressure;
        self.pending = 0.0;
    }

    /// Sets the air and what is still to flow, of a restored state (`SetVol`).
    pub fn set_volume(&mut self, volume: f64, pending: f64) {
        self.volume = volume;
        self.pending = pending;
    }

    /// The capacity in litres.
    pub fn capacity(&self) -> f64 {
        self.capacity
    }

    /// The air inside: the capacity times the pressure.
    pub fn volume(&self) -> f64 {
        self.volume
    }

    /// What has flown in since the last [`Reservoir::act`].
    pub fn pending(&self) -> f64 {
        self.pending
    }

    /// The pressure, bar (`P`). Without a capacity it is not a number, as in the original.
    pub fn pressure(&self) -> f64 {
        self.volume / self.capacity
    }

    /// The pressure in the tenfold unit of the original (`pa`).
    pub fn pressure_tenth(&self) -> f64 {
        0.1 * self.volume / self.capacity
    }

    /// The pressure there will be with what is still to flow (`P_pending`).
    pub fn pending_pressure(&self) -> f64 {
        max(0.0, self.volume + self.pending) / self.capacity
    }

    /// Lets air in, or out with a minus, at the next [`Reservoir::act`] (`Flow`).
    pub fn flow(&mut self, volume: f64) {
        self.pending += volume;
    }

    /// Takes over what has flown in, never below empty (`Act`).
    pub fn act(&mut self) {
        self.volume = max(0.0, self.volume + self.pending);
        self.pending = 0.0;
    }

    /// Moves what has flown in elsewhere: gives it and forgets it.
    pub(crate) fn take_pending(&mut self) -> f64 {
        std::mem::take(&mut self.pending)
    }
}

/// The brake cylinders of a vehicle as one: a reservoir whose pressure stays low until the piston is out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BrakeCylinder {
    /// The air in the cylinders. Its own `pressure()` is not the one in a cylinder.
    pub air: Reservoir,
}

impl BrakeCylinder {
    /// Empty cylinders of `capacity` litres.
    pub fn new(capacity: f64) -> Self {
        Self {
            air: Reservoir::new(capacity),
        }
    }

    /// The pressure, bar (`P`): over the dead volume, the way of the piston, and the piston fully out. Cylinders without
    /// a capacity, of an incomplete definition, have none.
    pub fn pressure(&self) -> f64 {
        const DEAD: f64 = 0.005; // VS
        const DEAD_PRESSURE: f64 = 0.05; // pS
        const OUT: f64 = 1.10; // VD
        const STROKE: f64 = 1.0; // cD
        const OUT_PRESSURE: f64 = OUT - STROKE; // pD
        let ratio = if self.air.capacity > 0.0 {
            self.air.volume / self.air.capacity
        } else {
            0.0
        };
        if ratio < DEAD {
            ratio * DEAD_PRESSURE / DEAD
        } else if ratio > OUT {
            ratio - STROKE
        } else {
            DEAD_PRESSURE + (ratio - DEAD) / (OUT - DEAD) * (OUT_PRESSURE - DEAD_PRESSURE)
        }
    }

    /// The pressure in the tenfold unit of the original (`pa`).
    pub fn pressure_tenth(&self) -> f64 {
        self.pressure() * 0.1
    }

    /// Fills the cylinders with their capacity times `pressure` of air. As in the original that is not the air for this
    /// pressure: filled to 3 bar they show 2.
    pub fn fill(&mut self, pressure: f64) {
        self.air.fill(pressure);
    }

    /// See [`Reservoir::flow`].
    pub fn flow(&mut self, volume: f64) {
        self.air.flow(volume);
    }

    /// See [`Reservoir::act`].
    pub fn act(&mut self) {
        self.air.act();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn flows_wait_for_the_step() {
        let mut tank = Reservoir::new(100.0);
        tank.fill(5.0);
        tank.flow(-30.0);
        tank.flow(-20.0);
        assert_eq!(
            (tank.pressure(), tank.pending(), tank.pending_pressure()),
            (5.0, -50.0, 4.5)
        );
        tank.act();
        assert_eq!(
            (tank.pressure(), tank.pending(), tank.pressure_tenth()),
            (4.5, 0.0, 0.45)
        );
        tank.flow(-1000.0);
        assert_eq!(tank.pending_pressure(), 0.0);
        tank.act();
        assert_eq!(tank.volume(), 0.0);
    }

    #[test]
    fn a_new_capacity_keeps_the_air() {
        let mut tank = Reservoir::default();
        tank.fill(5.0);
        tank.set_capacity(2.0);
        assert_eq!((tank.volume(), tank.pressure()), (5.0, 2.5));
        tank.set_volume(8.0, 1.0);
        assert_eq!((tank.pressure(), tank.pending()), (4.0, 1.0));
    }

    #[test]
    #[allow(clippy::excessive_precision)]
    fn the_cylinder_curve_of_the_original() {
        // printed by the C++: the air in 4.54 l, the pressure and its tenth
        let cases = [
            (0.0, 0.0, 0.0),
            (0.01, 0.022026431718061679, 0.002202643171806168),
            (0.0227, 0.050000000000000003, 0.005000000000000001),
            (0.5, 0.054800555186772085, 0.005480055518677209),
            (2.0, 0.069887152253937629, 0.0069887152253937631),
            (4.994, 0.10000000000000007, 0.010000000000000009),
            (5.0, 0.1013215859030836, 0.01013215859030836),
            (15.0, 2.303964757709251, 0.23039647577092512),
        ];
        let mut cylinder = BrakeCylinder::new(4.54);
        for (volume, pressure, tenth) in cases {
            cylinder.air.set_volume(volume, 0.0);
            assert_eq!(
                (cylinder.pressure(), cylinder.pressure_tenth()),
                (pressure, tenth),
                "{volume} l"
            );
        }
    }

    #[test]
    fn cylinders_of_an_incomplete_definition() {
        let mut cylinder = BrakeCylinder::new(0.0);
        cylinder.flow(1.0);
        cylinder.act();
        assert_eq!(cylinder.pressure(), 0.0);
    }

    proptest! {
        #[test]
        fn more_air_is_more_pressure(capacity in 0.1..60.0_f64, a in 0.0..400.0_f64, b in 0.0..400.0_f64) {
            let at = |volume| {
                let mut cylinder = BrakeCylinder::new(capacity);
                cylinder.air.set_volume(volume, 0.0);
                cylinder.pressure()
            };
            prop_assert!(at(a.min(b)) <= at(a.max(b)) + 1e-12);
        }
    }
}
