// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TEStED), physics/oerlikonest.cpp (TNESt3)
//! What the [`super::ested::Ested`] and the [`super::nest3::Nest3`] have the same: the nozzles, and the filling of the
//! reservoirs from the brake pipe through them.

use super::DistributorBase;
use crate::flow::{d2a, pf};
use crate::reservoir::Reservoir;
use serde::{Deserialize, Serialize};

/// The nozzles of a valve: their bores in mm, or the openings they give (`Nozzles`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Nozzles {
    /// The cylinders filled with P (`dON`).
    pub filling_p: f64,
    /// The cylinders let out with P (`dOO`).
    pub emptying_p: f64,
    /// The cylinders filled with G (`dTN`).
    pub filling_g: f64,
    /// The cylinders let out with G (`dTO`).
    pub emptying_g: f64,
    /// The intermediate volume filled while it is far under the control reservoir (`dP`).
    pub charging: f64,
    /// The control reservoir's, wide (`dSd`).
    pub control_wide: f64,
    /// The control reservoir's, narrow (`dSm`).
    pub control_narrow: f64,
    /// The closing valve open (`dPd`).
    pub closing_wide: f64,
    /// The closing valve shut to its narrow way (`dPm`).
    pub closing_narrow: f64,
    /// The auxiliary reservoir's with P (`dPO`).
    pub supply_p: f64,
    /// The auxiliary reservoir's with G (`dPT`).
    pub supply_g: f64,
}

impl Nozzles {
    /// The openings of nozzles given by their bores.
    pub fn openings(self) -> Self {
        Self {
            filling_p: d2a(self.filling_p),
            emptying_p: d2a(self.emptying_p),
            filling_g: d2a(self.filling_g),
            emptying_g: d2a(self.emptying_g),
            charging: d2a(self.charging),
            control_wide: d2a(self.control_wide),
            control_narrow: d2a(self.control_narrow),
            closing_wide: d2a(self.closing_wide),
            closing_narrow: d2a(self.closing_narrow),
            supply_p: d2a(self.supply_p),
            supply_g: d2a(self.supply_g),
        }
    }

    /// The opening the cylinders are filled through, wider under the first step `first_step`, bar. `goods` is 1 with G.
    pub fn filling(&self, goods: f64, braked: f64, first_step: f64) -> f64 {
        self.filling_g * (goods + 2.0 * f64::from(braked < first_step)) + self.filling_p * (1.0 - goods)
    }

    /// The opening the cylinders are let out through.
    pub fn emptying(&self, goods: f64) -> f64 {
        self.emptying_g * goods + (1.0 - goods) * self.emptying_p
    }

    fn supply(&self, goods: f64) -> f64 {
        self.supply_g * goods + (1.0 - goods) * self.supply_p
    }
}

/// The filling of the auxiliary and the control reservoir from the brake pipe, through an intermediate volume.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Charger {
    /// The intermediate volume (`Miedzypoj`), a made up one: the air which goes through it is counted from the pipe
    /// straight into the reservoirs.
    pub intermediate: Reservoir,
    /// The openings of the nozzles.
    pub nozzles: Nozzles,
    /// The closing valve is shut (`Zamykajacy`).
    pub closing: bool,
    /// How wide the intermediate volume opens back into the chamber when it has the higher pressure.
    pub relief: f64,
}

impl Charger {
    pub fn new(relief: f64) -> Self {
        Self {
            intermediate: Reservoir::default(),
            nozzles: Nozzles::default(),
            closing: false,
            relief,
        }
    }

    /// Puts it into its state at the start.
    pub fn init(&mut self, pipe: f64) {
        self.intermediate.set_capacity(5.0);
        self.intermediate.fill(pipe);
        self.closing = false;
    }

    /// Shuts the closing valve while the brake is on, and opens it once the volume has nearly filled.
    pub fn update_closing(&mut self, braked: f64, chamber: f64) {
        if braked > 0.5 {
            self.closing = true;
        } else if chamber - 0.6 < self.intermediate.pressure() {
            self.closing = false;
        }
    }

    /// The flows of a step through it, and between the pipe and the chamber, whose pressure as the step began is
    /// `chamber`: the accelerator may have let it out since. Gives what flows into the pipe.
    pub fn step(
        &mut self,
        base: &mut DistributorBase,
        control: &mut Reservoir,
        braked: f64,
        chamber: f64,
        pipe: f64,
        dt: f64,
    ) -> f64 {
        let nozzles = &self.nozzles;
        let goods = f64::from(base.delay.contains(crate::flags::BrakeDelays::G));
        let auxiliary_pressure = base.auxiliary.pressure();
        let control_pressure = control.pressure();
        let volume = self.intermediate.pressure();
        // the reservoir is filled by what is over 0.05 bar more than it has
        let supply = (volume - 0.05 > auxiliary_pressure).then(|| nozzles.supply(goods));

        let entry = if volume < control_pressure - 0.3 {
            nozzles.charging
        } else if braked < 0.5 {
            if self.closing {
                nozzles.closing_narrow
            } else {
                nozzles.closing_wide
            }
        } else {
            0.0
        };
        let filler = if volume < control_pressure - 0.17 {
            0.0
        } else if volume > control_pressure - 0.08 {
            nozzles.control_wide
        } else {
            nozzles.control_narrow
        };
        let mut flow = pf(volume, chamber, entry) + pf(volume, control_pressure, filler);
        if let Some(supply) = supply {
            flow += pf(volume - 0.05, auxiliary_pressure, supply);
        }
        if volume > chamber {
            flow += pf(volume, chamber, self.relief);
        }
        self.intermediate.flow(flow * dt * 0.15);

        let mut taken = 0.0;
        let flow = pf(control_pressure, volume, filler) * dt;
        control.flow(flow);
        base.chamber.flow(-0.02 * flow);
        taken += 0.98 * flow;
        if let Some(supply) = supply {
            let flow = pf(auxiliary_pressure, volume - 0.05, supply) * dt;
            base.auxiliary.flow(flow);
            taken += flow * 0.98;
            base.chamber.flow(-0.02 * flow);
        }
        let flow = pf(pipe, chamber, 0.005) * dt;
        base.chamber.flow(-flow);
        flow - taken
    }
}
