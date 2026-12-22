// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TFV4a, TFV4aM)
//! The FV4a: [`Fv4aM`], which the model `FV4a` of a definition is, and the older [`Fv4a`], which the game never makes.
//!
//! Positions: -2 cut off, -1 filling stroke, 0 running, 1 to 5 the steps of the service brake, 6 emergency.

use super::{DriverHandle, HandleBase, HandleInput, HandleSound};
use crate::flow::{clamp, in_detent, lround, min, pf, pfva_soft, pfvd_soft, pr};
use crate::positions::{FV4A_TARGETS, HandlePosition, PipeTarget, PositionTable, target_at};
use serde::{Deserialize, Serialize};

/// The lowest position, that of the first row of the table.
const FIRST: i32 = -2;
/// What the speeds of the table are divided by to get an opening (`LBDelay`).
const DELAY: f64 = 100.0;
const POSITIONS: PositionTable = PositionTable([-2.0, 6.0, -1.0, 0.0, -2.0, 1.0, 4.0, 6.0, 0.0, 0.0, 0.0]);

fn row(position: i32) -> PipeTarget {
    target_at(&FV4A_TARGETS, FIRST, position)
}

/// The FV4a as it was written first (`TFV4a`). It shows no pressure, tells no positions and makes no sound: the C++
/// class overrides none of the methods for them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fv4a {
    base: HandleBase,
    /// The control reservoir, bar (`CP`).
    control: f64,
    /// The time reservoir (`TP`), in seconds of the filling stroke.
    timed: f64,
    /// The reservoir of the reductor, bar (`RP`).
    reductor: f64,
}

impl DriverHandle for Fv4a {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
        self.reductor = pressure;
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
        let detent = lround(position).clamp(FIRST, last);
        let PipeTarget { speed, pressure } = row(detent);
        let mut limit = min(pressure, supply);
        if position == f64::from(last) {
            limit = 2.9;
        }

        self.control += 20.0 * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;
        self.reductor += 20.0 * min((pipe - self.reductor).abs(), 0.05) * pr(self.reductor, pipe) * dt / 2.5;

        limit = self.control;
        let target = min(supply, limit);

        let mut flow = pf(target, pipe, speed / DELAY) * dt;
        if self.control > self.reductor + 0.05 {
            flow = pf(min(self.control + 0.1, supply), pipe, 1.1 * speed / DELAY) * dt;
        }
        if self.control < self.reductor - 0.05 {
            flow = pf(self.control - 0.1, pipe, 1.1 * speed / DELAY) * dt;
        }

        if detent == -1 {
            // the original draws the control reservoir on to the limit here, which has just become its own pressure
            if self.control < self.reductor + 0.03 && self.timed < 5.0 {
                self.timed += dt;
            }
            if self.reductor + 0.03 < 5.4 || self.control + 0.03 < 5.4 {
                // the wave
                flow = pf(min(supply, 17.1), pipe, speed / DELAY) * dt;
            } else {
                self.reductor = 5.45;
                flow = if self.control < pipe - 0.01 {
                    pf(target, pipe, speed / 34.0 * 9.0 / DELAY) * dt
                } else {
                    pf(target, pipe, speed / DELAY) * dt
                };
            }
        }

        if detent == 0 {
            if self.timed > 0.1 {
                self.control = 5.0 + (self.timed - 0.1) * 0.08;
                self.timed -= dt / 12.0 / 2.0;
            }
            flow = if self.control > self.reductor + 0.1 && self.control <= 5.0 {
                pf(min(self.control + 0.25, supply), pipe, 2.0 * speed / DELAY) * dt
            } else if self.control > 5.0 {
                pf(min(self.control, supply), pipe, 2.0 * speed / DELAY) * dt
            } else {
                pf(target, pipe, speed / DELAY) * dt
            };
        }

        if detent == last {
            flow = pf(0.0, pipe, speed / DELAY) * dt;
        }
        flow
    }
}

/// The FV4a/M (`TFV4aM`). Its reductor has a chamber of air which raises the pressure at the start of a release, the
/// release wave, and the filling stroke charges a time reservoir, which overcharges the pipe and lets that go slowly.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fv4aM {
    base: HandleBase,
    /// The control reservoir, bar (`CP`).
    control: f64,
    /// The time reservoir (`TP`): a unit of it raises the pressure by 0.08 bar.
    timed: f64,
    /// The reservoir of the reductor, bar (`RP`).
    reductor: f64,
    /// The chamber of air in the reductor (`XP`).
    chamber: f64,
    /// How far the cap of the reductor is turned, bar (`RedAdj`).
    adjustment: f64,
    /// The release wave goes on (`Fala`).
    wave: bool,
}

impl Fv4aM {
    /// The time reservoir and the chamber of the reductor let out, with their sounds.
    fn discharge_chambers(&mut self, dt: f64) {
        if self.timed > 0.0 {
            const FLOW: f64 = 0.045; // 2.5 in 55 seconds
            self.timed -= FLOW * dt;
            self.base.set_sound(HandleSound::Timed, FLOW);
        } else {
            self.timed = 0.0;
        }
        if self.chamber > 0.0 {
            const FLOW: f64 = 2.5;
            self.base.set_sound(HandleSound::Wave, FLOW * self.chamber);
            self.chamber -= dt * FLOW * 2.0;
        } else {
            self.chamber = 0.0;
        }
    }

    /// The wave: on while what feeds the pipe is well over the reservoir of the reductor, whose chamber it fills.
    fn update_wave(&mut self, feed: f64, dt: f64) {
        if feed > self.reductor + 0.25 {
            self.wave = true;
        }
        if self.wave {
            if feed > self.reductor + 0.3 {
                self.chamber -= 20.0 * pr(feed, self.chamber) * dt;
            } else {
                self.wave = false;
            }
        }
    }

    /// The reservoir of the reductor follows the pressure the pipe is driven to: down and in the running position faster
    /// than up in the others.
    fn update_reductor(&mut self, position: f64, target: f64, dt: f64) {
        if in_detent(position, 0.0) || self.reductor > target {
            self.reductor += pf(self.reductor, target, 0.0007) * dt;
        } else {
            self.reductor += pf(self.reductor, target, 0.000_093 / 2.0 * 2.0) * dt;
        }
        // under the lowest pressure of the handle it is filled from the control reservoir too, to be as long as the pipe
        if self.reductor < target && self.reductor < row(self.base.last_position).pressure {
            self.reductor += pf(self.reductor, self.control, 0.005) * dt;
        }
    }
}

/// The pressure of the table for a position between two detents (`LPP_RP`).
fn pressure_between(position: f64) -> f64 {
    let below = (2.0 + position.floor()) as i32;
    let (low, high) = (row(below + FIRST).pressure, row(below + FIRST + 1).pressure);
    low + (high - low) * (position + 2.0 - f64::from(below))
}

impl DriverHandle for Fv4aM {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
        self.reductor = pressure;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        /// How much of the pressure in the chamber of the reductor the pipe gets.
        const MEMBRANE: f64 = 0.3;
        let HandleInput { pipe, supply, dt, .. } = *input;
        self.base.sounds = [0.0; 5];
        let position = clamp(input.position, -1.999, 5.999);

        self.discharge_chambers(dt);

        let feed = if in_detent(position, -1.0) {
            min(supply, 5.4 + self.adjustment)
        } else {
            min(self.control, supply)
        };
        self.update_wave(feed, dt);

        let limit = min(
            pressure_between(position) + self.timed * 0.08 + self.adjustment,
            supply,
        );
        let rate = if limit > self.control { 5.0 * 60.0 } else { 13.0 };
        self.control += rate * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;

        let target = min(supply, feed + self.chamber * MEMBRANE);
        let speed = row(lround(position)).speed;
        let mut flow = if target > pipe {
            -pfva_soft(supply, pipe, speed / DELAY, target, 0.4)
        } else {
            pfvd_soft(pipe, 0.0, speed / DELAY, target, 0.4)
        };

        if in_detent(position, -1.0) {
            if self.timed < 5.0 {
                self.timed += dt;
            }
            if self.timed < 1.0 {
                self.timed -= 0.5 * dt;
            }
        }
        if in_detent(position, 0.0) && self.timed > 2.0 {
            flow *= 1.5;
        }

        self.update_reductor(position, target, dt);

        if in_detent(position, f64::from(self.base.last_position)) || in_detent(position, -2.0) {
            // the cut off position too, where the opening is 0
            flow = pf(0.0, pipe, speed / DELAY);
            self.base.sound_emergency(flow);
        } else {
            self.base.sound_main_valve(flow);
        }
        flow * dt
    }

    /// The time reservoir: empty but after an overcharge.
    fn control_pressure(&self) -> f64 {
        self.timed
    }

    fn running_pressure(&self) -> f64 {
        5.0 + self.timed * 0.08 + self.adjustment
    }

    fn position(&self, position: HandlePosition) -> f64 {
        POSITIONS.get(position)
    }

    fn sound(&self, sound: HandleSound) -> f64 {
        self.base.sounds[sound as usize]
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.adjustment = adjustment;
    }
}
