// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TFVel6, TFVE408)
//! The Oerlikon handles of the electropneumatic brake: [`FVel6`] and [`FVE408`]. They work on the pipe directly, without a
//! control reservoir, so their pressures are those of the pipe.

use super::{DriverHandle, HandleBase, HandleInput, HandleSound};
use crate::flow::{in_detent, min, pf};
use crate::positions::{HandlePosition, PositionTable};
use serde::{Deserialize, Serialize};

/// What the speeds are divided by to get an opening (`LBDelay`).
const DELAY: f64 = 100.0;
/// The pressure of the pipe in the running position, bar.
const RUNNING: f64 = 5.0;

/// What the two have.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Oerlikon {
    base: HandleBase,
    /// The electropneumatic brake asked for (`EPS`).
    ep: f64,
    /// The pressure of the pipe before the last step, bar, which the handle shows (`CP`).
    shown: f64,
}

impl Oerlikon {
    /// The step. The pipe is filled up to the position `released` and let out over it; the flow is heard as releasing up
    /// to there, as braking up to `braking` and as the emergency brake up to `emergency`. All of these are the step's own flow,
    /// not one per second as with the other valves.
    fn work(&mut self, input: &HandleInput, speed: f64, released: f64, braking: f64, emergency: f64) -> f64 {
        let HandleInput {
            position,
            pipe,
            supply,
            dt,
            ..
        } = *input;
        self.shown = pipe;
        let target = min(if position < released { RUNNING } else { 0.0 }, supply);
        let flow = pf(target, pipe, speed / DELAY) * dt;

        self.base.sounds = [0.0; 5];
        if position < released {
            self.base.set_sound(HandleSound::Releasing, -flow);
        } else if position < braking {
            self.base.set_sound(HandleSound::Braking, flow);
        } else if position < emergency {
            self.base.set_sound(HandleSound::Emergency, flow);
        }
        flow
    }
}

/// The FVel6 (`TFVel6`). Positions: -1 the EP brake releasing, 0 running and the EP brake holding, 1 to 4 the EP brake
/// applying, up to 3.5 with the pipe filled; over 4.3 the pipe is let out, the faster the further up to 4.8, 5 is the
/// emergency brake, and over 5.5 the handle is cut off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FVel6(Oerlikon);

impl FVel6 {
    const POSITIONS: PositionTable =
        PositionTable([-1.0, 6.0, -1.0, 0.0, 6.0, 4.0, 4.7, 5.0, -1.0, 0.0, 1.0]);
}

impl DriverHandle for FVel6 {
    fn base(&self) -> &HandleBase {
        &self.0.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.0.base
    }

    fn init(&mut self, _pressure: f64) {
        self.0.base.timed = true;
        self.0.base.timed_ep = true;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        let position = input.position;
        let speed = if position >= 3.5 && (position < 4.3 || position > 5.5) {
            0.0
        } else if position > 4.3 && position < 4.8 {
            4.0 * (position - 4.3)
        } else if position < 4.0 {
            2.0
        } else {
            4.0 // at 4.3 itself too, a hair under which the valve is shut
        };
        let flow = self.0.work(input, speed, 3.5, 4.8, 5.5);
        self.0.ep = if position < -0.5 {
            -1.0
        } else if position > 0.5 && position < 4.7 {
            1.0
        } else {
            0.0
        };
        flow
    }

    fn control_pressure(&self) -> f64 {
        self.0.shown
    }

    fn running_pressure(&self) -> f64 {
        RUNNING
    }

    fn ep(&self) -> f64 {
        self.0.ep
    }

    fn position(&self, position: HandlePosition) -> f64 {
        Self::POSITIONS.get(position)
    }

    fn sound(&self, sound: HandleSound) -> f64 {
        self.0.base.sounds[sound as usize]
    }
}

/// The FVE408 (`TFVE408`). Positions: 0 running, 1 to 5 the steps of the EP brake, up to 6.5 with the pipe filled; 7 cut
/// off, 8 the pipe let out, 9 the emergency brake, 10 cut off.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FVE408(Oerlikon);

impl FVE408 {
    const POSITIONS: PositionTable = PositionTable([0.0, 10.0, 0.0, 0.0, 10.0, 7.0, 8.0, 9.0, 0.0, 1.0, 5.0]);
    /// The pressures in the cylinders the steps of the EP brake ask for, bar, from position 1.
    const EP_STEPS: [f64; 5] = [1.15, 1.40, 2.64, 3.84, 3.99];
}

impl DriverHandle for FVE408 {
    fn base(&self) -> &HandleBase {
        &self.0.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.0.base
    }

    fn init(&mut self, _pressure: f64) {
        self.0.base.timed = true;
        self.0.base.timed_ep = false;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        let position = input.position;
        let speed = if position >= 6.5 && (position < 7.5 || position > 9.5) {
            0.0
        } else if (position > 7.5 && position < 8.5) || position < 6.5 {
            2.0
        } else {
            4.0 // at 7.5 itself too
        };
        let flow = self.0.work(input, speed, 6.5, 8.5, 9.5);
        self.0.ep = (1..)
            .zip(Self::EP_STEPS)
            .find(|&(detent, _)| in_detent(position, f64::from(detent)))
            .map_or(0.0, |(_, pressure)| pressure);
        flow
    }

    fn control_pressure(&self) -> f64 {
        self.0.shown
    }

    fn running_pressure(&self) -> f64 {
        RUNNING
    }

    /// The pressure in the cylinders, bar, not a share as with the other handles.
    fn ep(&self) -> f64 {
        self.0.ep
    }

    fn position(&self, position: HandlePosition) -> f64 {
        Self::POSITIONS.get(position)
    }

    fn sound(&self, sound: HandleSound) -> f64 {
        self.0.base.sounds[sound as usize]
    }
}
