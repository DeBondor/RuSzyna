// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TKE)
//! The Knorr KE (Knorr-Einheitsbauart), one valve for every kind of vehicle.

use super::est::{MainValve, valve_ratio};
use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::{BrakeDelays, BrakeStatus};
use crate::flow::{max, min, pf, pfva, pfvd};
use crate::load::LoadWeighing;
use crate::reservoir::Reservoir;
use serde::{Deserialize, Serialize};

const MAIN_VALVE: MainValve = MainValve {
    first_step: 0.1,
    accelerator: 0.8,
    release_margin: 0.0,
};

/// The Knorr KE (`TKE`). The original gives it a second auxiliary reservoir too, which nothing fills or reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ke {
    /// What every distributor has.
    pub base: DistributorBase,
    /// The control reservoir, ZS (`CntrlRes`).
    control: Reservoir,
    /// The impulse chamber, KI (`ImplsRes`).
    impulse: Reservoir,
    /// How many times more the pressure in the cylinders changes than that in the brake pipe (`BVM`).
    ratio: f64,
    /// The rapid step is in (`RapidStatus`).
    rapid: bool,
    /// By how much it changes the ratio of the relay (`RM`): over zero it adds to the pressure while it is in, under zero
    /// it takes from it while it isn't.
    rapid_share: f64,
    load: LoadWeighing,
    /// The pressure of the independent brake, bar (`LBP`).
    local_pressure: f64,
}

impl Ke {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            base: DistributorBase::new(config),
            control: Reservoir::default(),
            impulse: Reservoir::default(),
            ratio: 0.0,
            rapid: false,
            rapid_share: 0.0,
            load: LoadWeighing::default(),
            local_pressure: 0.0,
        }
    }

    /// Lets the control reservoir out while the releaser is pulled, until it is under the pipe (`CheckReleaser`).
    fn update_releaser(&mut self, dt: f64) {
        let chamber = self.base.chamber.pressure();
        let control = self.control.pressure();
        if self.base.releaser() {
            if control - chamber < 0.0 {
                self.base.set_releaser(false);
            } else {
                self.control.flow(pf(control, 0.0, 0.1) * dt);
            }
        }
    }

    /// How far the filler of the control reservoir is open (`CVs`).
    fn control_opening(&self, impulse: f64) -> f64 {
        if impulse > 0.2 {
            0.0
        } else if self.base.chamber.pressure() > self.control.pressure() + 0.4 {
            0.05
        } else {
            0.23
        }
    }

    /// How far the filler of the auxiliary reservoir is open (`BVs`).
    fn auxiliary_opening(&self) -> f64 {
        let auxiliary = self.base.auxiliary.pressure();
        if auxiliary > self.base.chamber.pressure() {
            0.0
        } else if auxiliary < self.control.pressure() - 0.3 {
            0.6
        } else {
            0.13
        }
    }

    /// Fills the cylinders or lets them out to the pressure of the impulse chamber changed by the load and the rapid step,
    /// or to that of the independent brake or against slipping if it is higher; gives that pressure (`CylinderFlowKE`).
    fn update_cylinder(&mut self, impulse: f64, input: &DistributorInput) -> f64 {
        let DistributorInput { dt, speed, .. } = *input;
        let base = &mut self.base;
        let rapid_speed = base.rapid_speed;
        // with cast iron the step goes out as the train slows down, with discs it stays
        self.rapid = base.delay.contains(BrakeDelays::R)
            && (base.friction.is_disc()
                || rapid_speed < 0.0
                || (speed > rapid_speed && self.rapid)
                || speed > rapid_speed + 20.0);
        let share = self.rapid_share;
        let reduction = if share * share > 0.001 {
            if share > 0.0 {
                1.0 - share * f64::from(self.rapid)
            } else {
                1.0 - share * (1.0 - f64::from(self.rapid))
            }
        } else {
            1.0
        };
        let reduction = reduction / self.load.coefficient;

        let anti_slip = base.status.contains(BrakeStatus::ANTI_SLIP_HOLD);
        let mut target = max(
            impulse / reduction,
            max(
                self.local_pressure,
                base.anti_slip_pressure * f64::from(anti_slip),
            ),
        );
        if base.anti_slip_pressure < 0.1 && anti_slip {
            target = 0.0;
        }

        let asked = max(impulse, 8.0 * self.local_pressure);
        let auxiliary = base.auxiliary.pressure();
        let cylinder = base.cylinder.pressure();
        if cylinder > target + 0.005 || asked < 0.25 {
            base.cylinder.flow(-(pfvd(cylinder, 0.0, 0.05, target) * dt));
        }
        if cylinder < target - 0.005 && asked > 0.3 {
            let flow = pfva(auxiliary, cylinder, 0.05, target) * dt;
            base.auxiliary.flow(-flow);
            base.cylinder.flow(flow);
        }
        target
    }
}

impl Distributor for Ke {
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
        self.control.set_capacity(5.0);
        self.control.fill(start.pipe_high);
        self.impulse.set_capacity(1.0);
        self.impulse.fill(start.cylinder);
        self.base.status = BrakeStatus::NONE;
        self.ratio = valve_ratio(start.pipe_high, start.pipe_low, self.base.max_pressure);
        self.base.delay = start.delay;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let auxiliary = self.base.auxiliary.pressure();
        // before the accelerator, unlike in the ESt: the flows below go by it, the openings by the new one
        let chamber = self.base.chamber.pressure();
        let cylinder = self.base.cylinder.pressure();
        let impulse = self.impulse.pressure();
        let control = self.control.pressure();

        MAIN_VALVE.update(&mut self.base, control, self.ratio, impulse);
        self.update_releaser(dt);

        let flow = pf(control, chamber, 0.0015 * self.control_opening(impulse)) * dt;
        self.control.flow(flow);
        self.base.chamber.flow(-0.04 * flow);
        // the wrong sign of the others, see `fill_control` of the ESt
        let mut taken = 0.0 - 0.96 * flow;

        let goods = self.base.delay.contains(BrakeDelays::G);
        if !self.base.status.contains(BrakeStatus::HOLD) {
            let opening = if goods { 0.139 } else { 0.283 + 0.139 };
            self.impulse.flow(-(pf(0.0, impulse, 0.001 * opening) * dt));
        }
        if self.base.status.contains(BrakeStatus::APPLY) && impulse < self.base.max_pressure {
            let mut opening = 0.113;
            if !goods {
                opening += 0.636;
            }
            if cylinder < 0.5 {
                opening += 0.785; // the first stroke
            }
            let flow = pf(auxiliary, impulse, 0.001 * opening) * dt;
            self.base.auxiliary.flow(flow);
            self.impulse.flow(-flow);
        }

        let target = self.update_cylinder(impulse, input);

        if target < 0.25 || chamber + 0.05 > auxiliary {
            let opening = self.auxiliary_opening();
            let flow = pf(
                auxiliary,
                chamber,
                0.02 * self.base.auxiliary_size * opening / 1.87,
            ) * dt;
            self.base.auxiliary.flow(flow);
            taken += flow * 0.96;
            self.base.chamber.flow(-0.04 * flow);
        }
        let flow = pf(input.pipe, chamber, 0.01) * dt;
        self.base.chamber.flow(-flow);

        self.base.chamber.act();
        self.base.cylinder.act();
        self.base.auxiliary.act();
        self.control.act();
        self.impulse.act();
        flow - taken
    }

    /// Fills the auxiliary reservoir from the main pipe.
    fn main_pipe_flow(&mut self, pressure: f64, dt: f64) -> f64 {
        let auxiliary = &mut self.base.auxiliary;
        let flow = min(0.0, pf(pressure, auxiliary.pressure(), 0.01) * dt);
        auxiliary.flow(-flow);
        flow
    }

    fn control_pressure(&self) -> f64 {
        self.control.pressure()
    }

    fn has_control_reservoir(&self) -> bool {
        true
    }

    fn set_rapid_ratio(&mut self, ratio: f64) {
        self.rapid_share = 1.0 - ratio;
    }

    fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.load.set(tare_mass, load_mass, tare_pressure);
    }

    fn weigh(&mut self, mass: f64) {
        self.load.weigh(mass, self.base.max_pressure);
    }

    fn set_local_pressure(&mut self, pressure: f64) {
        self.local_pressure = pressure;
    }

    fn empty(&mut self) {
        self.base.chamber.fill(0.0);
        self.base.auxiliary.fill(0.0);
        self.control.fill(0.0);
        self.impulse.fill(0.0);
    }
}
