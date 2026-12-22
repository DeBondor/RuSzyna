// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TFD1)
//! The FD1 of the independent brake: [`Fd1`].

use super::{DriverHandle, HandleBase, HandleInput};
use crate::flow::{min, pf};
use serde::{Deserialize, Serialize};

/// The FD1 (`TFD1`): it brings the cylinders to a pressure by its angle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fd1 {
    base: HandleBase,
    /// The highest pressure in the cylinders, bar (`MaxBP`).
    max_pressure: f64,
    /// The pressure it gives them now, bar (`BP`).
    pressure: f64,
    /// How many times as fast as usual it works (`Speed`); 0 before [`DriverHandle::init`].
    speed: f64,
}

impl Fd1 {
    /// How many times as fast it works in an electric multiple unit.
    pub const MULTIPLE_UNIT_SPEED: f64 = 3.5;

    /// Sets how many times as fast as usual it works (`SetSpeed`); [`DriverHandle::init`] makes that 1.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }
}

impl DriverHandle for Fd1 {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    /// Sets the highest pressure it is to give.
    fn init(&mut self, pressure: f64) {
        self.max_pressure = pressure;
        self.speed = 1.0;
    }

    /// Gives what flows into the cylinders in the step, or out of them with a minus.
    fn step(&mut self, input: &HandleInput) -> f64 {
        let target = min(input.position * self.max_pressure, input.supply);
        let opening = 0.0006 * if target > self.pressure { 3.0 } else { 2.0 };
        let change = 10.0
            * min((target - self.pressure).abs(), 0.1)
            * pf(target, self.pressure, opening)
            * input.dt
            * self.speed;
        self.pressure -= change;
        -change
    }

    fn control_pressure(&self) -> f64 {
        self.pressure
    }
}
