// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TractionPower.cpp
//! The substations which feed the overhead wire: the load each carries, and its breakers.
//!
//! A step goes by the load of the step before: every vehicle asks for the current through its resistance and gets its share, as
//! if all the others took what they took last time. [`SourceState::step`] ends the step.

use rsz_scenery::{Name, PowerSourceKind};
use serde::{Deserialize, Serialize};

/// A power source, by its place in [`Wires::sources`](crate::Wires::sources). Those of the scenery come first, in the order of
/// their entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SourceId(pub u32);

impl SourceId {
    /// Its place in the list.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What the scenery says of a substation.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// Its name.
    pub name: Option<Name>,
    /// A substation, or the name of a section of the wire, which feeds nothing.
    pub kind: PowerSourceKind,
    /// Volts, as loaded.
    pub nominal_voltage: f64,
    /// Hertz; 0 for direct current.
    pub frequency: f64,
    /// Ohms.
    pub internal_resistance: f64,
    /// Amperes over which the fast breaker opens.
    pub max_current: f64,
    /// Seconds the fast breaker stays open.
    pub fast_breaker_time: f64,
    /// How many times it closes again before the slow one opens.
    pub fast_breaker_repeats: i32,
    /// Seconds the slow breaker stays open.
    pub slow_breaker_time: f64,
    /// Made up for a wire which names a source there isn't.
    pub made_up: bool,
}

impl Source {
    pub(crate) fn read(source: &rsz_scenery::PowerSource) -> Self {
        Self {
            name: source.node.name.clone(),
            kind: source.kind,
            nominal_voltage: source.nominal_voltage,
            frequency: source.frequency,
            internal_resistance: source.internal_resistance,
            max_current: source.max_current,
            fast_breaker_time: source.fast_breaker_time,
            fast_breaker_repeats: source.fast_breaker_repeats,
            slow_breaker_time: source.slow_breaker_time,
            made_up: false,
        }
    }

    /// The source made up for a wire.
    pub(crate) fn make_up(name: Name, nominal_voltage: f64, max_current: f64) -> Self {
        Self {
            name: Some(name),
            kind: PowerSourceKind::Supply,
            nominal_voltage,
            frequency: 0.0,
            internal_resistance: 0.2,
            max_current,
            fast_breaker_time: 1.0,
            fast_breaker_repeats: 3,
            slow_breaker_time: 60.0,
            made_up: true,
        }
    }
}

/// The admittance of an unloaded line, siemens: never none at all.
const LEAKAGE: f64 = 1e-10;

/// What changes in a power source.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceState {
    /// The voltage with no load, volts. Events set it.
    pub nominal_voltage: f64,
    /// The current it gives, amperes.
    pub current: f64,
    /// The admittance of what has asked for current in this step, siemens.
    admittance: f64,
    /// The same of the step before, by which the current is shared out.
    previous: f64,
    /// The voltage under the load, volts.
    pub voltage: f64,
    /// The fast breaker is open.
    pub fast_open: bool,
    /// The slow breaker is open.
    pub slow_open: bool,
    /// Seconds since a breaker opened, or since the load was last there with one open.
    timer: f64,
    /// How many times the fast breaker has opened.
    openings: i32,
}

impl SourceState {
    /// A source nothing has drawn from yet.
    pub fn new(nominal_voltage: f64) -> Self {
        Self {
            nominal_voltage,
            current: 0.0,
            admittance: LEAKAGE,
            previous: LEAKAGE,
            voltage: 0.0,
            fast_open: false,
            slow_open: false,
            timer: 0.0,
            openings: 0,
        }
    }

    /// Whether a breaker is open.
    pub fn is_open(&self) -> bool {
        self.fast_open || self.slow_open
    }

    /// How long the breaker has been open \[s\], from the last time it opened (`FuseTimer`).
    pub fn timer(&self) -> f64 {
        self.timer
    }

    /// How often the fast breaker has opened in a row (`FuseCounter`).
    pub fn openings(&self) -> i32 {
        self.openings
    }

    /// Ends a step of the physics. Gives how long a breaker which has just opened stays open, seconds.
    pub fn step(&mut self, source: &Source, dt: f64) -> Option<f64> {
        let mut opened = None;
        if self.is_open() {
            self.current = 0.0;
        }
        if self.current > source.max_current {
            self.fast_open = true;
            self.openings = self.openings.saturating_add(1);
            if self.openings > source.fast_breaker_repeats {
                self.slow_open = true;
                opened = Some(source.slow_breaker_time);
            } else {
                opened = Some(source.fast_breaker_time);
            }
            self.timer = 0.0;
        }
        if self.is_open() {
            self.admittance = 0.0;
            self.timer += dt;
            if !self.slow_open {
                if self.timer > source.fast_breaker_time {
                    self.fast_open = false;
                }
            } else if self.timer > source.slow_breaker_time {
                // the fast one closes in the next step
                self.slow_open = false;
                self.openings = 0;
            }
        }
        self.previous = if self.admittance == 0.0 {
            LEAKAGE
        } else {
            self.admittance
        };
        self.admittance = LEAKAGE;
        opened
    }

    /// The current through a resistance in this step, amperes. A negative resistance gives current back.
    pub fn draw(&mut self, source: &Source, resistance: f64) -> f64 {
        if self.is_open() {
            // the time counts only when the load is gone
            if resistance < 100.0 {
                self.timer = 0.0;
            }
            return 0.0;
        }
        if resistance != 0.0 && !resistance.is_nan() {
            self.admittance += 1.0 / resistance;
        }
        // the original keeps it in single precision
        let nominal = if self.previous < 0.0 {
            f64::from((self.nominal_voltage * 1.083) as f32)
        } else {
            f64::from(self.nominal_voltage as f32)
        };
        self.current = if self.previous != 0.0 {
            nominal / (source.internal_resistance + 1.0 / self.previous)
        } else {
            0.0
        };
        self.voltage = nominal - source.internal_resistance * self.current;
        self.current / (resistance * self.previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(max_current: f64) -> Source {
        Source::make_up("podstacja".into(), 3000.0, max_current)
    }

    #[test]
    fn the_voltage_falls_under_the_load_of_the_step_before() {
        let source = source(2000.0);
        let mut state = SourceState::new(3000.0);
        // no load yet: all of the voltage
        let first = state.draw(&source, 10.0) * 10.0;
        assert!((first - 3000.0).abs() < 1e-6, "{first}");
        state.step(&source, 0.02);
        // 3000 V over 0.2 and 10 ohms
        let loaded = state.draw(&source, 10.0);
        assert!((loaded - 3000.0 / 10.2).abs() < 1e-5, "{loaded}");
        assert!((state.voltage - 3000.0 / 10.2 * 10.0).abs() < 1e-4);
        // two of them: each gets its half
        state.draw(&source, 10.0);
        state.step(&source, 0.02);
        let half = state.draw(&source, 10.0);
        assert!((half - 3000.0 / 5.2 / 2.0).abs() < 1e-5, "{half}");
    }

    #[test]
    fn a_braking_vehicle_raises_the_voltage() {
        let source = source(2000.0);
        let mut state = SourceState::new(3000.0);
        state.draw(&source, -20.0);
        state.step(&source, 0.02);
        state.draw(&source, -20.0);
        assert!(state.current < 0.0 && state.voltage > 3249.0, "{state:?}");
    }

    #[test]
    fn the_breakers_open_under_too_high_a_load() {
        let source = source(500.0);
        let mut state = SourceState::new(3000.0);
        let mut opened = Vec::new();
        let mut time: f64 = 0.0;
        for _ in 0..4000 {
            // a vehicle which takes too much whenever there is voltage, and nothing while there isn't
            let resistance = if state.is_open() { 10_000.0 } else { 2.0 };
            state.draw(&source, resistance);
            opened.extend(state.step(&source, 0.02).map(|seconds| (time.round(), seconds)));
            time += 0.02;
        }
        // three times the fast one, a second each, then the slow one
        assert_eq!(opened[..4], [(0.0, 1.0), (1.0, 1.0), (2.0, 1.0), (3.0, 60.0)]);
        // and a chance again after a minute
        assert_eq!(opened[4], (63.0, 1.0));
    }

    #[test]
    fn a_breaker_stays_open_while_the_load_stays() {
        let source = source(500.0);
        let mut state = SourceState::new(3000.0);
        for _ in 0..500 {
            state.draw(&source, 2.0);
            state.step(&source, 0.02);
        }
        assert!(state.fast_open && !state.slow_open);
        assert_eq!(state.draw(&source, 2.0), 0.0);
        // it opened once, and its time begins anew with every step under load
        assert_eq!((state.timer(), state.openings()), (0.0, 1));
        state.step(&source, 0.02);
        assert_eq!((state.timer(), state.openings()), (0.02, 1));
    }
}
