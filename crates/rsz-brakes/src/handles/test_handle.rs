// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (Ttest)
//! The handle for trying things out: [`TestHandle`], the model `test`.

use super::{DriverHandle, HandleBase, HandleInput};
use crate::flow::{lround, min, pf, pr};
use crate::positions::{FV4A_TARGETS, PipeTarget, target_at};
use serde::{Deserialize, Serialize};

/// The handle for trying things out (`Ttest`), with the positions of the FV4a and nothing but a control reservoir. It
/// tells neither its positions nor its pressures.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TestHandle {
    base: HandleBase,
    /// The control reservoir, bar (`CP`).
    control: f64,
}

impl DriverHandle for TestHandle {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        const DELAY: f64 = 100.0; // LBDelay
        let HandleInput {
            position,
            pipe,
            supply,
            dt,
            ..
        } = *input;
        let last = self.base.last_position;
        let detent = lround(position).clamp(-2, last);
        let PipeTarget { speed, mut pressure } = target_at(&FV4A_TARGETS, -2, detent);
        // only exactly in these
        if position == f64::from(last) {
            pressure = 0.0;
        }
        if position == -1.0 {
            pressure = 7.0;
        }
        self.control += 20.0 * min((pressure - self.control).abs(), 0.05) * pr(self.control, pressure) * dt;

        let target = if detent == last {
            0.0
        } else {
            min(supply, self.control)
        };
        pf(target, pipe, speed / DELAY) * dt
    }
}
