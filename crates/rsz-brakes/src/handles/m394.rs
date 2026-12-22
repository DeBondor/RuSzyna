// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TM394)
//! The Matrosov 394: [`M394`].

use super::{DriverHandle, HandleBase, HandleInput};
use crate::flow::{lround, max, min, pf, pr};
use crate::positions::{HandlePosition, M394_TARGETS, PipeTarget, PositionTable, target_at};
use serde::{Deserialize, Serialize};

/// The lowest position, that of the first row of the table.
const FIRST: i32 = -1;
/// What the speeds of the table are divided by to get an opening (`LBDelay`).
const DELAY: f64 = 65.0;
const POSITIONS: PositionTable = PositionTable([-1.0, 5.0, -1.0, 0.0, 1.0, 2.0, 4.0, 5.0, 0.0, 0.0, 0.0]);

/// The Matrosov 394 (`TM394`). Positions: -1 filling stroke, 0 running, 1 cut off, 2 holding, 3 slow braking, 4 braking,
/// 5 emergency. The filling stroke charges the control reservoir itself, and in the running position that goes down by
/// 0.002 bar/s: the slow assimilation of the overcharge. It makes no sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M394 {
    base: HandleBase,
    /// The control reservoir, bar (`CP`).
    control: f64,
    /// How far the cap of the reductor is turned, bar (`RedAdj`).
    adjustment: f64,
}

impl Default for M394 {
    fn default() -> Self {
        Self {
            base: HandleBase::new(5),
            control: 0.0,
            adjustment: 0.0,
        }
    }
}

impl DriverHandle for M394 {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
        self.base.timed = true;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        let HandleInput {
            position,
            pipe,
            supply,
            dt,
            ..
        } = *input;
        let last = self.base.last_position;
        let mut detent = lround(position).min(last);
        if detent < FIRST {
            detent = 1;
        }
        let PipeTarget { speed, pressure } = target_at(&M394_TARGETS, FIRST, detent);
        let mut limit = min(pressure, supply);
        if detent == 1 || detent == last {
            limit = pipe;
        }
        if detent == 0 {
            limit += self.adjustment;
        }
        if detent != 2 {
            if self.control < limit {
                self.control += 4.0 * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;
            } else if detent == 0 {
                // the assimilation of an overcharge; it goes on under the running pressure, a hair, and is drawn back up
                self.control -= 0.2 * dt / 100.0;
            } else {
                let rate = 4 * (1 + i32::from(detent != 3) + i32::from(detent > 4));
                self.control +=
                    f64::from(rate) * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;
            }
        }

        if detent == FIRST {
            pf(supply, pipe, speed / DELAY) * dt
        } else if detent == last {
            pf(0.0, pipe, speed / DELAY) * dt
        } else {
            pf(min(supply, self.control), pipe, speed / DELAY) * dt
        }
    }

    fn control_pressure(&self) -> f64 {
        self.control
    }

    fn running_pressure(&self) -> f64 {
        max(5.0, self.control) + self.adjustment
    }

    fn position(&self, position: HandlePosition) -> f64 {
        POSITIONS.get(position)
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.adjustment = adjustment;
    }
}
