// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TEStEP2, TEStEP1)
//! The Oerlikon valves with the electropneumatic brake, of the multiple units: [`Ep2`], worked by applying and releasing
//! it, and [`Ep1`], told how strongly to brake.

use super::lst::Lst;
use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::{BrakeDelays, BrakeStatus, DistributorSounds};
use crate::flow::{clamp, max, min, pf};
use crate::load::LoadWeighing;
use serde::{Deserialize, Serialize};

/// An ESt4 with the electropneumatic brake (`TEStEP2`). The cylinders follow the higher of the impulse chamber, which the
/// brake pipe works, and the pressure of the electropneumatic brake.
///
/// It takes its reservoirs and the air from the main pipe from the [`Lst`] and nothing of how that one brakes: the
/// independent brake, the rapid step and the electrodynamic brake have no effect.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ep2 {
    lst: Lst,
    load: LoadWeighing,
    /// The electropneumatic brake asked for (`EPS`).
    ep: f64,
}

impl Ep2 {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            lst: Lst::new(config),
            load: LoadWeighing::default(),
            ep: 0.0,
        }
    }

    /// The highest pressure for the load, bar.
    fn highest(&self) -> f64 {
        self.base().max_pressure * self.load.coefficient
    }

    /// The state of the valve (`UpdateStatusEP2`): it works against a control reservoir taken for 0.12 bar lower.
    fn update_status(&mut self, impulse: f64, chamber: f64, control: f64) {
        let ratio = self.lst.est.ratio;
        let base = &mut self.lst.est.base;
        if base.status.contains(BrakeStatus::HOLD) && impulse > 0.25 {
            if chamber + 0.003 + impulse / ratio < control - 0.12 {
                base.status.insert(BrakeStatus::APPLY); // a further step
            } else if chamber - 0.003 + impulse / ratio > control - 0.12 {
                base.status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD); // the release
            } else if chamber + impulse / ratio > control - 0.12 {
                base.status.remove(BrakeStatus::APPLY); // the filling stopped
            }
        } else if chamber + 0.10 < control - 0.12 && impulse < 0.25 {
            base.status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD); // the braking begins
        } else if chamber + impulse / ratio < control - 0.12 && impulse > 0.25 {
            base.status.insert(BrakeStatus::HOLD); // the release stopped
        }
        if !base.status.contains(BrakeStatus::HOLD) {
            base.sounds.insert(DistributorSounds::CYLINDER_EMPTYING);
        }
    }

    /// Moves the pressure of the electropneumatic brake towards the auxiliary reservoir's or to nothing (`EPCalc`). The air
    /// for it comes from nowhere, here and in [`Ep1`], as in the original.
    fn update_ep(&mut self, dt: f64) {
        let supply = self.base().auxiliary_pressure() * f64::from(self.ep > 0.0);
        let opening = 0.00053 + 0.00060 * f64::from(self.ep < 0.0);
        let pressure = self.lst.local_pressure;
        self.lst.local_pressure -= pf(supply, pressure, opening)
            * dt
            * self.ep
            * self.ep
            * f64::from(pressure * self.ep < self.highest());
    }

    /// A step, with what moves the electropneumatic brake in it.
    fn step_with(&mut self, input: &DistributorInput, update_ep: fn(&mut Self, f64)) -> f64 {
        let dt = input.dt;
        let auxiliary = self.base().auxiliary_pressure();
        let chamber = self.base().chamber_pressure();
        let impulse = self.lst.impulse.pressure();
        let control = self.lst.est.control.pressure();
        let highest = self.highest();

        self.lst.est.update_releaser(dt);
        self.update_status(impulse, chamber, control);

        // any flag of the state, of the anti-slip protection too, shuts the filler
        let opening = if auxiliary < control - 0.2 || !self.base().status.is_empty() || impulse > 0.25 {
            0.0
        } else if chamber > control + 0.4 {
            0.1
        } else {
            0.5
        };
        let mut taken = self.lst.est.fill_control(0.0015 * opening / 1.8, dt);
        // charged from the brake pipe too, so that a unit hauled by the brake hose alone brakes
        taken += self.lst.est.fill_auxiliary(impulse, dt) * 0.96;

        update_ep(self, dt);

        let Lst {
            est,
            impulse: impulse_chamber,
            local_pressure,
            ..
        } = &mut self.lst;
        let base = &mut est.base;
        if !base.status.contains(BrakeStatus::HOLD) {
            impulse_chamber.flow(-(pf(0.0, impulse, 0.00083) * dt));
        }
        if base.status.contains(BrakeStatus::APPLY) && impulse < highest {
            let flow = pf(auxiliary, impulse, 0.0006) * dt;
            base.auxiliary.flow(flow);
            impulse_chamber.flow(-flow);
        }
        let flow = pf(input.pipe, chamber, 0.01 * base.auxiliary_size) * dt;
        base.chamber.flow(-flow);
        let result = flow - taken;

        // the target still goes by the electropneumatic brake which the pneumatic one switches off here
        let target = max(impulse, *local_pressure);
        if impulse > *local_pressure + 0.01 {
            *local_pressure = 0.0;
        }
        let asked = max(impulse, 8.0 * *local_pressure);
        let cylinder = base.cylinder.pressure();
        let size = base.cylinder_size;
        if cylinder > target + 0.005 || asked < 0.05 {
            let flow = pf(0.0, cylinder, 0.25 * size * (0.01 + (cylinder - target))) * dt;
            base.cylinder.flow(-flow);
        }
        if cylinder < target - 0.005 && asked > 0.10 && max(impulse, *local_pressure) < highest {
            let flow = pf(auxiliary, cylinder, 0.35 * size * (0.01 - (cylinder - target))) * dt;
            base.auxiliary.flow(flow);
            base.cylinder.flow(-flow);
        }

        impulse_chamber.act();
        est.act();
        result
    }
}

impl Distributor for Ep2 {
    inherits_lst!(lst);

    /// Sets it to P whatever the setting asked for, and leaves it no other, as in the original.
    fn init(&mut self, start: &InitialState) {
        self.lst.init(start);
        self.lst.impulse.set_capacity(1.0);
        self.lst.impulse.fill(start.cylinder);
        let base = self.base_mut();
        base.auxiliary.fill(start.pipe);
        base.delay = BrakeDelays::P;
        base.available_delays = BrakeDelays::P;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        self.step_with(input, Self::update_ep)
    }

    fn electrodynamic_pressure(&self) -> f64 {
        self.lst.electrodynamic_pressure()
    }

    fn set_ep(&mut self, intensity: f64) {
        self.ep = intensity;
        // takes over from the pneumatic brake where that one is
        let cylinder = self.base().cylinder_pressure();
        if self.ep > 0.0 && self.lst.local_pressure + 0.01 < cylinder {
            self.lst.local_pressure = cylinder;
        }
    }

    fn set_rapid_speeds(&mut self, on: f64, off: f64) {
        self.lst.set_rapid_speeds(on, off);
    }

    fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.load.set(tare_mass, load_mass, tare_pressure);
    }

    fn weigh(&mut self, mass: f64) {
        self.load.weigh(mass, self.lst.est.base.max_pressure);
    }
}

/// An [`Ep2`] with a proportional electropneumatic brake (`TEStEP1`): the fraction of what it is told is the share of the
/// highest pressure for the load.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ep1 {
    ep2: Ep2,
}

impl Ep1 {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            ep2: Ep2::new(config),
        }
    }

    /// Moves the pressure of the electropneumatic brake towards the one asked for (`EPCalc`).
    fn update_ep(valve: &mut Ep2, dt: f64) {
        let share = valve.ep - valve.ep.floor();
        let auxiliary = valve.base().auxiliary_pressure();
        let target = min(valve.highest() * share, auxiliary);
        let pressure = valve.lst.local_pressure;
        // the valve closes over the last 0.1 bar
        let opening = 10.0 * clamp(target - pressure, -0.1, 0.1);
        valve.lst.local_pressure -= pf(
            if opening > 0.0 { auxiliary } else { 0.0 },
            pressure,
            opening.abs() * (0.00053 + 0.00060 * f64::from(opening < 0.0)),
        ) * dt;
    }
}

impl Distributor for Ep1 {
    inherits_lst!(ep2);

    fn init(&mut self, start: &InitialState) {
        self.ep2.init(start);
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        self.ep2.step_with(input, Self::update_ep)
    }

    fn electrodynamic_pressure(&self) -> f64 {
        self.ep2.electrodynamic_pressure()
    }

    fn set_ep(&mut self, intensity: f64) {
        self.ep2.ep = intensity;
    }

    fn set_rapid_speeds(&mut self, on: f64, off: f64) {
        self.ep2.set_rapid_speeds(on, off);
    }

    fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.ep2.set_load_weighing(tare_mass, load_mass, tare_pressure);
    }

    fn weigh(&mut self, mass: f64) {
        self.ep2.weigh(mass);
    }
}
