// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TH14K1, TSt113, KnorrD2, TH1405)
//! The Knorr valves: [`H14K1`] (the model `Knorr` of the train brake), [`St113`], [`KnorrD2`] (the model `D2`) and
//! [`H1405`] (the model `Knorr` of the independent brake).

use super::{DriverHandle, HandleBase, HandleInput, HandleSound};
use crate::flags::UniversalButtons;
use crate::flow::{lround, max, min, pf, pfva, pfva_soft, pfvd, pfvd_soft, pr};
use crate::positions::{HandlePosition, PositionTable};
use serde::{Deserialize, Serialize};

/// What the speeds are divided by to get an opening (`LBDelay`).
const DELAY: f64 = 100.0;
/// The running pressure of the pipe, bar.
const RUNNING: f64 = 5.0;

/// What the control reservoir is drawn to in a position.
#[derive(Clone, Copy)]
enum Control {
    /// Kept as it is.
    Keep,
    /// The pressure of the pipe.
    Pipe,
    /// Half of it.
    HalfPipe,
}

/// How far the main valve of the H14K1 opens and what its control reservoir does, positions -1 to 4 (`BPT_K`).
const KNORR_ROWS: [(f64, Control); 6] = [
    (10.0, Control::Keep),
    (4.0, Control::Pipe),
    (0.0, Control::Pipe),
    (4.0, Control::Keep),
    (4.0, Control::HalfPipe),
    (15.0, Control::HalfPipe),
];

/// The H14K1 (`TH14K1`): it brakes for as long as it is held. Positions: -1 filling stroke, 0 running, 1 cut off,
/// 2 holding, 3 braking, 4 emergency. It makes no sound.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct H14K1 {
    base: HandleBase,
    /// The control reservoir, bar (`CP`).
    control: f64,
    /// How far the cap of the reductor is turned, bar (`RedAdj`).
    adjustment: f64,
}

impl Default for H14K1 {
    fn default() -> Self {
        Self {
            base: HandleBase::new(4),
            control: 0.0,
            adjustment: 0.0,
        }
    }
}

impl H14K1 {
    const POSITIONS: PositionTable = PositionTable([-1.0, 4.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0, 0.0, 0.0, 0.0]);

    /// The step in a detent, from -1; one past the last is the last.
    fn work(&mut self, detent: i32, input: &HandleInput) -> f64 {
        let HandleInput { pipe, supply, dt, .. } = *input;
        let last = self.base.last_position;
        let detent = detent.min(last);
        let (speed, control) = usize::try_from(detent + 1)
            .ok()
            .and_then(|row| KNORR_ROWS.get(row))
            .copied()
            .unwrap_or((0.0, Control::Keep));
        let limit = match control {
            Control::Keep => self.control,
            Control::Pipe => pipe,
            Control::HalfPipe => 0.5 * pipe,
        };
        self.control += 6.0 * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;

        if detent == last {
            pf(0.0, pipe, speed / DELAY) * dt
        } else if detent == -1 {
            pf(supply, pipe, speed / DELAY) * dt
        } else if detent == 0 {
            -pfva(supply, pipe, speed / DELAY, RUNNING + self.adjustment) * dt
        } else if detent > 1 && pipe > self.control {
            pfvd(pipe, 0.0, speed / DELAY, self.control) * dt
        } else {
            0.0
        }
    }
}

impl DriverHandle for H14K1 {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
        self.base.timed = true;
        self.base.timed_ep = true;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        // a little under the filling stroke is the cut off position, as in the original, though it rounds to the stroke
        let detent = if input.position < -1.0 {
            1
        } else {
            lround(input.position)
        };
        self.work(detent, input)
    }

    fn control_pressure(&self) -> f64 {
        self.control
    }

    fn running_pressure(&self) -> f64 {
        RUNNING + self.adjustment
    }

    fn position(&self, position: HandlePosition) -> f64 {
        Self::POSITIONS.get(position)
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.adjustment = adjustment;
    }
}

/// The St113 (`TSt113`), an [`H14K1`] with a position for the electropneumatic brake after the running one. Positions:
/// -1 filling stroke, 0 running and the EP brake releasing, 1 the EP brake applying, 2 cut off, 3 holding, 4 braking,
/// 5 emergency.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct St113 {
    valve: H14K1,
    /// The electropneumatic brake asked for: 1 applies, -1 releases (`EPS`).
    ep: f64,
}

impl St113 {
    const POSITIONS: PositionTable = PositionTable([-1.0, 5.0, -1.0, 0.0, 2.0, 3.0, 4.0, 5.0, 0.0, 0.0, 1.0]);
}

impl DriverHandle for St113 {
    fn base(&self) -> &HandleBase {
        &self.valve.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.valve.base
    }

    /// Only makes the handle work by the time: the control reservoir takes the pressure of the pipe in every step.
    fn init(&mut self, _pressure: f64) {
        self.valve.base.timed = true;
        self.valve.base.timed_ep = true;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        self.valve.control = input.pipe;
        let mut detent = lround(input.position);
        self.ep = match detent {
            0 => -1.0,
            1 => 1.0,
            _ => 0.0,
        };
        if detent > 0 {
            detent -= 1;
        }
        if detent < -1 {
            detent = 1;
        }
        self.valve.work(detent, input)
    }

    fn control_pressure(&self) -> f64 {
        self.valve.control
    }

    fn running_pressure(&self) -> f64 {
        self.valve.running_pressure()
    }

    fn ep(&self) -> f64 {
        self.ep
    }

    fn position(&self, position: HandlePosition) -> f64 {
        Self::POSITIONS.get(position)
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.valve.set_reductor(adjustment);
    }
}

/// The D2 of the ST43 (`KnorrD2`). Its regulator sets the equalising reservoir, and a relay valve keeps the pipe at that
/// pressure and makes up its leaks. Positions: -1 filling stroke, 0 running, 1 neutral (the relay valve cut off), 2 to 10
/// the service steps from 4.6 down to 3.4 bar, 11 emergency.
///
/// The filling stroke charges the time reservoir, whose slow discharge takes the overcharge of the pipe away. The lever of
/// the overcharging valve is the overload button.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnorrD2 {
    base: HandleBase,
    /// The equalising reservoir, bar.
    equalising: f64,
    /// The time reservoir, bar: one of it raises the pressure of the pipe by 0.08 bar.
    timed: f64,
    /// The correction of the setting of the regulator, bar.
    adjustment: f64,
}

impl Default for KnorrD2 {
    fn default() -> Self {
        Self {
            base: HandleBase::new(11),
            equalising: 0.0,
            timed: 0.0,
            adjustment: 0.0,
        }
    }
}

impl KnorrD2 {
    // the pressures of the positions are those of the documentation of the ST43. It gives no openings, time reservoir or
    // overcharge, so these are the ones of the H14K1 and the FV4a/M
    const FIRST_STEP_PRESSURE: f64 = 4.6;
    const STEP_PRESSURE: f64 = 0.15;
    const FIRST_STEP: i32 = 2;
    const NEUTRAL: i32 = 1;
    const FILLING: i32 = -1;
    /// Of the filling stroke and the high pressure valve, from the main reservoir.
    const FILLING_SPEED: f64 = 10.0;
    const RELAY_SPEED: f64 = 4.0;
    const EMERGENCY_SPEED: f64 = 15.0;
    /// bar/s
    const TIME_FILLING: f64 = 1.0;
    const TIME_LIMIT: f64 = 5.0;
    /// bar/s, the calibrated opening of the time reservoir
    const TIME_DISCHARGE: f64 = 0.045;
    /// The overcharge of the pipe for a bar in the time reservoir.
    const OVERCHARGE: f64 = 0.08;
    const POSITIONS: PositionTable =
        PositionTable([-1.0, 11.0, -1.0, 0.0, 1.0, 2.0, 10.0, 11.0, 0.0, 0.0, 0.0]);

    /// The pressure the regulator sets in the equalising reservoir in a position.
    fn regulator(&self, detent: i32, supply: f64) -> f64 {
        let target = if detent < Self::FIRST_STEP {
            RUNNING + self.adjustment + self.timed * Self::OVERCHARGE
        } else if detent < self.base.last_position {
            Self::FIRST_STEP_PRESSURE - Self::STEP_PRESSURE * f64::from(detent - Self::FIRST_STEP)
                + self.adjustment
        } else {
            0.0
        };
        min(target, supply)
    }
}

impl DriverHandle for KnorrD2 {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.equalising = pressure;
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
        self.base.sounds = [0.0; 5];
        let last = self.base.last_position;
        let detent = lround(position).max(Self::FILLING).min(last);
        // the lever works only up to the running position, so it neither releases a step of braking nor spoils the leak
        // test in neutral
        let high_pressure = detent == Self::FILLING
            || (detent <= 0 && self.base.buttons.contains(UniversalButtons::OVERLOAD));

        if high_pressure {
            self.timed = min(self.timed + Self::TIME_FILLING * dt, Self::TIME_LIMIT);
        }
        if self.timed > 0.0 {
            self.timed = max(self.timed - Self::TIME_DISCHARGE * dt, 0.0);
            self.base.set_sound(HandleSound::Timed, Self::TIME_DISCHARGE);
        }

        if detent != Self::NEUTRAL {
            let target = self.regulator(detent, supply);
            let rate = if target > self.equalising { 300.0 } else { 13.0 };
            self.equalising +=
                rate * min((target - self.equalising).abs(), 0.05) * pr(self.equalising, target) * dt;
        }

        if detent == last {
            let flow = pf(0.0, pipe, Self::EMERGENCY_SPEED / DELAY);
            self.base.set_sound(HandleSound::Emergency, flow);
            return flow * dt;
        }

        let flow = if high_pressure {
            pf(supply, pipe, Self::FILLING_SPEED / DELAY)
        } else if detent == Self::NEUTRAL {
            0.0
        } else if self.equalising > pipe {
            -pfva_soft(supply, pipe, Self::RELAY_SPEED / DELAY, self.equalising, 0.4)
        } else {
            pfvd_soft(pipe, 0.0, Self::RELAY_SPEED / DELAY, self.equalising, 0.4)
        };
        self.base.sound_main_valve(flow);
        flow * dt
    }

    fn control_pressure(&self) -> f64 {
        self.equalising
    }

    fn running_pressure(&self) -> f64 {
        RUNNING + self.adjustment + self.timed * Self::OVERCHARGE
    }

    fn position(&self, position: HandlePosition) -> f64 {
        Self::POSITIONS.get(position)
    }

    fn sound(&self, sound: HandleSound) -> f64 {
        self.base.sounds[sound as usize]
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.adjustment = adjustment;
    }
}

/// The H1405 of the independent brake (`TH1405`). Over half of its way it fills the cylinders, under it it empties them,
/// the faster the further it is from the middle, where it holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct H1405 {
    base: HandleBase,
    /// The highest pressure in the cylinders, bar (`MaxBP`).
    max_pressure: f64,
    /// The pressure it gives them now, bar (`BP`).
    pressure: f64,
}

impl DriverHandle for H1405 {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    /// Sets the highest pressure it is to give.
    fn init(&mut self, pressure: f64) {
        self.max_pressure = pressure;
        self.base.timed = true;
    }

    /// Gives what flows into the cylinders in the step, or out of them with a minus.
    fn step(&mut self, input: &HandleInput) -> f64 {
        let HandleInput {
            position, supply, dt, ..
        } = *input;
        // it takes over what another brake has put into the cylinders
        let cylinder = min(input.pipe, self.max_pressure);
        let (target, opening) = if position > 0.5 {
            self.pressure = max(self.pressure, cylinder);
            (min(self.max_pressure, supply), 2.0 * (position - 0.5) * 0.0011)
        } else {
            self.pressure = min(self.pressure, cylinder);
            (0.0, 0.2 * (0.5 - position) * 0.0033)
        };
        let change = pf(target, self.pressure, opening) * dt;
        self.pressure -= change;
        -change
    }

    fn control_pressure(&self) -> f64 {
        self.pressure
    }
}
