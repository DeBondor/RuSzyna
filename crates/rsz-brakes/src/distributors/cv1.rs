// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TCV1, TCV1L_TR)
//! The DAKO valves: [`Cv1`], and [`Cv1LTr`] with the independent brake and the air of the main pipe.

use super::est::{emptying_opening, fill_auxiliary, fill_control, filling_opening, valve_ratio};
use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::BrakeStatus;
use crate::flow::{max, min, pf};
use crate::reservoir::Reservoir;
use serde::{Deserialize, Serialize};

/// The DAKO CV1 (`TCV1`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cv1 {
    /// What every distributor has.
    pub base: DistributorBase,
    /// The control reservoir, ZS (`CntrlRes`).
    control: Reservoir,
    /// How many times more the pressure in the cylinders changes than that in the brake pipe (`BVM`).
    ratio: f64,
}

impl Cv1 {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            base: DistributorBase::new(config),
            control: Reservoir::default(),
            ratio: 0.0,
        }
    }

    /// The state of the valve by the pressure `braked` in the cylinders or in the impulse chamber (`CheckState`). Gives the
    /// air the accelerator lets out of the pipe as the braking begins. The releaser only switches itself off here: the
    /// original lets nothing out for it.
    fn update_status(&mut self, braked: f64) -> f64 {
        let ratio = self.ratio;
        let chamber = min(
            self.base.chamber.pressure(),
            self.base.auxiliary.pressure() + 0.05,
        );
        let control = self.control.pressure();
        if self.base.releaser() && control - chamber < 0.0 {
            self.base.set_releaser(false);
        }
        let status = &mut self.base.status;
        if status.contains(BrakeStatus::HOLD) {
            if chamber + 0.003 + braked / ratio < control {
                status.insert(BrakeStatus::APPLY); // a further step
            } else if chamber - 0.003 + braked / ratio > control {
                status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD); // the release
            } else if chamber + braked / ratio > control {
                status.remove(BrakeStatus::APPLY); // the filling stopped
            }
        } else if chamber + 0.10 < control && braked < 0.1 {
            status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD); // the braking begins
            return 1.25;
        } else if chamber + braked / ratio < control && braked > 0.25 {
            status.insert(BrakeStatus::HOLD); // the release stopped
        }
        0.0
    }

    /// Fills the control reservoir, and gives what the pipe loses by it (`CVs` and the flow).
    fn fill_control(&mut self, braked: f64, dt: f64) -> f64 {
        let opening = if braked > 0.05 { 0.0 } else { 0.23 };
        fill_control(&mut self.base, &mut self.control, 0.0015 * opening, dt)
    }

    /// Fills the auxiliary reservoir, or lets it back into the pipe, and gives how much (`BVs` and the flow).
    fn fill_auxiliary(&mut self, braked: f64, dt: f64) -> f64 {
        let auxiliary = self.base.auxiliary.pressure();
        let chamber = self.base.chamber.pressure();
        let opening = if auxiliary < self.control.pressure() - 0.1 {
            1.0
        } else if braked > 0.05 {
            0.0
        } else {
            0.2 * (1.5 - f64::from(auxiliary > chamber))
        };
        if chamber + 0.05 > auxiliary {
            fill_auxiliary(&mut self.base, opening, dt)
        } else {
            0.0
        }
    }

    fn act(&mut self) {
        self.base.chamber.act();
        self.base.cylinder.act();
        self.base.auxiliary.act();
        self.control.act();
    }
}

impl Distributor for Cv1 {
    fn base(&self) -> &DistributorBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut DistributorBase {
        &mut self.base
    }

    fn init(&mut self, start: &InitialState) {
        self.base.chamber.fill(start.pipe);
        self.base.cylinder.fill(start.cylinder);
        self.base.auxiliary.fill(start.pipe);
        self.control.set_capacity(15.0);
        self.control.fill(start.pipe_high);
        self.base.status = BrakeStatus::NONE;
        self.ratio = valve_ratio(start.pipe_high, start.pipe_low, self.base.max_pressure);
        self.base.delay = start.delay;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let auxiliary = self.base.auxiliary.pressure();
        let braked = self.base.cylinder.pressure();
        let (size, delay) = (self.base.cylinder_size, self.base.delay);

        let mut taken = self.update_status(braked);

        let chamber = self.base.chamber.pressure();
        taken += self.fill_control(braked, dt);
        if !self.base.status.contains(BrakeStatus::HOLD) {
            let flow = pf(0.0, braked, emptying_opening(0.0042, delay) * size) * dt;
            self.base.cylinder.flow(-flow);
        }
        if self.base.status.contains(BrakeStatus::APPLY) {
            let flow = pf(auxiliary, braked, filling_opening(0.017, delay, braked) * size) * dt;
            self.base.auxiliary.flow(flow);
            self.base.cylinder.flow(-flow);
        }
        taken += self.fill_auxiliary(braked, dt) * 0.96;
        let flow = pf(input.pipe, chamber, 0.01) * dt;
        self.base.chamber.flow(-flow);

        self.act();
        flow - taken
    }

    fn control_pressure(&self) -> f64 {
        self.control.pressure()
    }

    fn has_control_reservoir(&self) -> bool {
        true
    }

    fn empty(&mut self) {
        self.base.chamber.fill(0.0);
        self.base.auxiliary.fill(0.0);
        self.control.fill(0.0);
    }
}

/// The DAKO CV1-L-TR of the locomotives (`TCV1L_TR`): an impulse chamber, and the cylinders following it or the
/// independent brake, whichever is higher.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cv1LTr {
    cv1: Cv1,
    /// The impulse chamber, KI (`ImplsRes`).
    impulse: Reservoir,
    /// The pressure of the independent brake, bar (`LBP`).
    local_pressure: f64,
}

impl Cv1LTr {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            cv1: Cv1::new(config),
            impulse: Reservoir::default(),
            local_pressure: 0.0,
        }
    }
}

impl Distributor for Cv1LTr {
    inherits_est!(cv1);

    fn init(&mut self, start: &InitialState) {
        self.cv1.init(start);
        self.impulse.set_capacity(2.5);
        self.impulse.fill(start.cylinder);
    }

    /// The original doesn't let the flow of the brake pipe into the chamber of the valve, so the chamber stays near the
    /// pressure it began with: the valve hardly brakes by the pipe, and the pipe loses air for nothing, or gains it. It is
    /// kept as it is.
    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let cv1 = &mut self.cv1;
        let auxiliary = cv1.base.auxiliary.pressure();
        let impulse = self.impulse.pressure();
        let (size, delay, highest) = (cv1.base.cylinder_size, cv1.base.delay, cv1.base.max_pressure);

        let mut taken = cv1.update_status(impulse);

        let chamber = cv1.base.chamber.pressure();
        taken += cv1.fill_control(impulse, dt);
        if !cv1.base.status.contains(BrakeStatus::HOLD) {
            let flow = pf(0.0, impulse, emptying_opening(0.000425, delay)) * dt;
            self.impulse.flow(-flow);
        }
        if cv1.base.status.contains(BrakeStatus::APPLY) && impulse < highest {
            let flow = pf(auxiliary, impulse, filling_opening(0.002, delay, impulse)) * dt;
            cv1.base.auxiliary.flow(flow);
            self.impulse.flow(-flow);
        }
        taken += cv1.fill_auxiliary(impulse, dt) * 0.96;
        let result = pf(input.pipe, chamber, 0.01) * dt - taken;

        let target = max(impulse, self.local_pressure);
        let asked = max(impulse, 8.0 * self.local_pressure);
        let cylinder = cv1.base.cylinder.pressure();
        if cylinder > target + 0.005 || asked < 0.25 {
            let flow = pf(0.0, cylinder, 0.015 * size) * dt;
            cv1.base.cylinder.flow(-flow);
        }
        if cylinder < target - 0.005 && asked > 0.3 && target < highest {
            let flow = pf(auxiliary, cylinder, 0.020 * size) * dt;
            cv1.base.auxiliary.flow(flow);
            cv1.base.cylinder.flow(-flow);
        }

        self.impulse.act();
        cv1.act();
        result
    }

    /// Fills the auxiliary reservoir from the main pipe.
    fn main_pipe_flow(&mut self, pressure: f64, dt: f64) -> f64 {
        let auxiliary = &mut self.cv1.base.auxiliary;
        let flow = min(0.0, pf(pressure, auxiliary.pressure(), 0.01) * dt);
        auxiliary.flow(-flow);
        flow
    }

    fn set_local_pressure(&mut self, pressure: f64) {
        self.local_pressure = pressure;
    }
}
