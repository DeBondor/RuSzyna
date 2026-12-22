// SPDX-License-Identifier: MPL-2.0
//! A valve on a brake pipe which is held at a pressure, the way a coupled locomotive holds it.

use super::super::{AnyDistributor, DistributorInput};

pub struct Rig {
    pub valve: AnyDistributor,
    /// The pressures of the brake pipe and of the main pipe, bar; 0 for no main pipe.
    pub pipe: f64,
    pub main: f64,
    /// km/h.
    pub speed: f64,
}

impl Rig {
    pub fn new(valve: AnyDistributor) -> Self {
        Self {
            valve,
            pipe: 5.0,
            main: 0.0,
            speed: 0.0,
        }
    }

    /// A step of 0.01 s, as the game does them: the leak first, then the valve.
    pub fn step(&mut self) {
        self.valve.leak(0.01 * 0.01 * 0.25);
        self.valve.step(&DistributorInput {
            pipe: self.pipe,
            dt: 0.01,
            speed: self.speed,
        });
        self.valve.main_pipe_flow(self.main, 0.01);
    }

    pub fn run(&mut self, seconds: f64) -> &mut Self {
        for _ in 0..(seconds * 100.0).round() as usize {
            self.step();
        }
        self
    }

    /// Holds the pipe at a pressure for a time, and gives the pressure in the cylinders after it.
    pub fn hold(&mut self, pipe: f64, seconds: f64) -> f64 {
        self.pipe = pipe;
        self.run(seconds).cylinder()
    }

    /// The seconds until something is so, up to 10 minutes of them.
    pub fn until(&mut self, what: impl Fn(&Self) -> bool) -> f64 {
        for step in 0..60_000 {
            if what(self) {
                return f64::from(step) * 0.01;
            }
            self.step();
        }
        f64::INFINITY
    }

    pub fn cylinder(&self) -> f64 {
        self.valve.base().cylinder_pressure()
    }

    pub fn auxiliary(&self) -> f64 {
        self.valve.base().auxiliary_pressure()
    }
}
