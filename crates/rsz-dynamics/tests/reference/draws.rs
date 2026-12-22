// SPDX-License-Identifier: MPL-2.0
//! The random inputs of `generate.cpp`, drawn in the same order.

use rsz_core::{ByEnd, Rng};
use rsz_dynamics::collision::{BufferCategory, VehicleKind};
use rsz_dynamics::coupler::{EndParameters, LinkStrength, SpringCurve};
use rsz_dynamics::derailment::{EndForce, TrackDamage, TrackState, VehicleState};

/// The draws of a section.
pub struct Draw(Rng);

impl Draw {
    pub fn new(section: &str) -> Self {
        Self(Rng::named(1, section))
    }

    pub fn unit(&mut self) -> f64 {
        self.0.unit()
    }

    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        self.0.range(low, high)
    }

    pub fn flag(&mut self) -> bool {
        self.unit() < 0.5
    }

    pub fn below(&mut self, count: u32) -> u32 {
        (self.unit() * f64::from(count)) as u32
    }

    /// 0 with the chance, a number of the range otherwise, drawn only then.
    pub fn zero_or(&mut self, chance: f64, low: f64, high: f64) -> f64 {
        if self.unit() < chance {
            0.0
        } else {
            self.range(low, high)
        }
    }

    pub fn maybe(&mut self, low: f64, high: f64) -> Option<f64> {
        let value = self.range(low, high);
        self.flag().then_some(value)
    }

    pub fn single(&mut self, low: f64, high: f64) -> f32 {
        self.range(low, high) as f32
    }

    pub fn spring(&mut self) -> SpringCurve {
        SpringCurve {
            stiffness: self.range(1e6, 2e7),
            travel: self.range(0.03, 0.15),
            progression: self.range(0.0, 0.9),
        }
    }

    pub fn end(&mut self) -> EndParameters {
        let buffers = self.spring();
        let draw_gear = self.spring();
        let slack = self.range(-0.01, 0.06);
        let buffers_unloading = self.range(0.2, 0.9);
        let draw_gear_unloading = self.range(0.2, 0.9);
        let damping = self.range(0.0, 1e5);
        let link_stiffness = self.range(1e8, 4e8);
        let crush_force = self.range(1e6, 3e6);
        let solid_restitution = self.range(0.1, 0.5);
        let yield_force = self.range(5e5, 8e5);
        EndParameters {
            buffers,
            draw_gear,
            slack,
            buffers_unloading,
            draw_gear_unloading,
            damping,
            link_stiffness,
            crush_force,
            solid_restitution,
            link: LinkStrength {
                yield_force,
                ultimate: yield_force * 1.25,
                hardening: self.range(5e6, 2e7),
                breakable: self.unit() < 0.9,
            },
        }
    }

    pub fn kind(&mut self) -> VehicleKind {
        use VehicleKind::{Coach, CrashZone, Locomotive, Wagon};
        [Wagon, Coach, Locomotive, CrashZone][self.below(4) as usize]
    }

    pub fn category(&mut self) -> BufferCategory {
        use BufferCategory::{A, B, C, L, Passenger};
        [A, B, C, L, Passenger][self.below(5) as usize]
    }

    pub fn vehicle(&mut self) -> VehicleState {
        let mass = self.range(1e4, 1.2e5);
        let axles = 2 * (1 + self.below(3));
        let length = self.range(9.0, 25.0);
        let axle_base = self.range(1.8, 6.0);
        let centre_of_gravity = self.range(0.8, 2.2);
        let mut end = || EndForce {
            compression: self.zero_or(0.3, -4e5, 1.2e6),
            other_length: self.range(9.0, 25.0),
        };
        let front = end();
        let rear = end();
        VehicleState {
            mass,
            axles,
            length,
            axle_base,
            centre_of_gravity,
            ends: ByEnd::new(front, rear),
        }
    }

    pub fn track(&mut self) -> TrackState {
        TrackState {
            radius: if self.unit() < 0.2 {
                0.0
            } else {
                let side = if self.flag() { 1.0 } else { -1.0 };
                side * self.range(140.0, 1500.0)
            },
            cant: self.range(-0.1, 0.1),
            gauge: if self.unit() < 0.9 { 1.435 } else { 1.520 },
            uneven_curvature: self.zero_or(0.5, -0.002, 0.002),
            uneven_cross: self.zero_or(0.5, -60.0, 60.0),
            buckle_curvature: self.zero_or(0.8, -0.01, 0.01),
            damage: TrackDamage(if self.unit() < 0.5 {
                0
            } else {
                self.below(32) as i32
            }),
        }
    }
}
