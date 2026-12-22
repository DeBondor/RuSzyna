// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TWest)
//! The Westinghouse triple valve, of the models `W` and `K`. It goes by the auxiliary reservoir, not by a control one, so
//! it releases all at once and tires when braked again and again.

use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::BrakeStatus;
use crate::flow::pf;
use crate::load::LoadWeighing;
use serde::{Deserialize, Serialize};

/// The Westinghouse triple valve (`TWest`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct West {
    /// What every distributor has.
    pub base: DistributorBase,
    /// The pressure of the independent brake and of the electropneumatic one, bar (`LBP`).
    local_pressure: f64,
    /// What the last step took from the main pipe, with a minus (`dVP`).
    main_flow: f64,
    /// The electropneumatic brake: over zero applies, under zero releases (`EPS`).
    ep: f64,
    load: LoadWeighing,
}

impl West {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            base: DistributorBase::new(config),
            local_pressure: 0.0,
            main_flow: 0.0,
            ep: 0.0,
            load: LoadWeighing::default(),
        }
    }
}

/// The state of the valve by the auxiliary reservoir against the chamber (`westStatusAfterPressures`).
fn status_after(mut status: BrakeStatus, chamber: f64, auxiliary: f64) -> BrakeStatus {
    if status.contains(BrakeStatus::HOLD) {
        if chamber + 0.03 < auxiliary {
            status.insert(BrakeStatus::APPLY);
        } else if chamber > auxiliary + 0.1 {
            status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD);
        } else if chamber > auxiliary {
            status.remove(BrakeStatus::APPLY);
        }
    } else if chamber + 0.25 < auxiliary {
        status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD);
    }
    status
}

impl Distributor for West {
    fn base(&self) -> &DistributorBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut DistributorBase {
        &mut self.base
    }

    /// Leaves the state of the valve as it was, as in the original.
    fn init(&mut self, start: &InitialState) {
        self.base.delay = start.delay;
        self.base.chamber.fill(start.pipe);
        self.base.cylinder.fill(start.cylinder);
        self.base.auxiliary.fill(start.pipe / 2.0 + start.pipe_high / 2.0);
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let base = &mut self.base;
        let auxiliary = base.auxiliary.pressure();
        let chamber = base.chamber.pressure();
        let cylinder = base.cylinder.pressure();
        let size = base.cylinder_size;
        let highest = base.max_pressure * self.load.coefficient;

        base.status = status_after(base.status, chamber, auxiliary);
        let released = !base.status.contains(BrakeStatus::HOLD);

        // the cylinders let out: by the valve, by the independent brake, by the releaser
        if released && !base.double_check {
            base.cylinder.flow(-(pf(0.0, cylinder, 0.0068 * size) * dt));
        }
        if cylinder > self.local_pressure + 0.01 && base.double_check {
            base.cylinder.flow(-(pf(0.0, cylinder, 0.1 * size) * dt));
        }
        if base.releaser() {
            base.cylinder.flow(-(pf(0.0, cylinder, 0.1 * size) * dt));
        }

        // the electropneumatic brake sets the pressure of the independent one, with air the auxiliary reservoir doesn't
        // lose in the original
        let supply = auxiliary * f64::from(self.ep > 0.0);
        self.local_pressure -= pf(supply, self.local_pressure, 0.0015)
            * dt
            * self.ep
            * self.ep
            * f64::from(self.local_pressure * self.ep < highest);

        if base.status.contains(BrakeStatus::APPLY)
            && (self.load.tare_pressure < 0.1 || cylinder < highest)
            && auxiliary > self.local_pressure
        {
            base.double_check = false;
            let flow = pf(auxiliary, cylinder, 0.017 * size) * dt;
            base.auxiliary.flow(flow);
            base.cylinder.flow(-flow);
        }
        self.main_flow = if base.double_check {
            pf(self.local_pressure, cylinder, 0.01 * size) * dt
        } else {
            0.0
        };
        base.cylinder.flow(-self.main_flow);
        if self.main_flow > 0.0 {
            self.main_flow = 0.0; // let out into the air
        }

        // the auxiliary reservoir and the pipe
        let filling = if released {
            pf(auxiliary, chamber, 0.0011 * base.auxiliary_size) * dt
        } else {
            0.0
        };
        base.auxiliary.flow(filling);
        base.chamber.flow(-0.05 * filling);
        let flow = pf(input.pipe, chamber, 0.01 * base.auxiliary_size) * dt;
        base.chamber.flow(-flow);

        base.chamber.act();
        base.cylinder.act();
        base.auxiliary.act();
        flow - filling * 0.95
    }

    fn main_pipe_flow(&mut self, _pressure: f64, _dt: f64) -> f64 {
        self.main_flow
    }

    fn set_ep(&mut self, intensity: f64) {
        if intensity > 0.0 {
            self.base.double_check = true;
        } else if intensity == 0.0 && self.ep != 0.0 {
            // the brake held where it is, or let go when there is little of it
            if self.local_pressure > 0.4 {
                self.local_pressure = self.base.cylinder.pressure();
            }
            if self.local_pressure < 0.15 {
                self.local_pressure = 0.0;
            }
        }
        self.ep = intensity;
    }

    fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.load.set(tare_mass, load_mass, tare_pressure);
    }

    fn weigh(&mut self, mass: f64) {
        self.load.weigh(mass, self.base.max_pressure);
    }

    fn set_local_pressure(&mut self, pressure: f64) {
        self.local_pressure = pressure;
        if pressure > self.base.cylinder.pressure() {
            self.base.double_check = true;
        }
    }
}
