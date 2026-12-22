// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TEStED)
//! The Oerlikon valve of the EP09: an ESt4 with a relay of its own, which holds the air brake back while the
//! electrodynamic one works.

use super::charger::{Charger, Nozzles};
use super::lst::Lst;
use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::{BrakeDelays, BrakeStatus, DistributorSounds, UniversalButtons};
use crate::flow::{clamp, max, pf, pfva, pfvd};
use crate::load::LoadWeighing;
use serde::{Deserialize, Serialize};

/// The first stroke of the cylinders ends at this pressure, bar.
const FIRST_STEP: f64 = 0.8;

/// The valve of the EP09 (`TEStED`). It has the reservoirs, the independent brake and the ratio of the rapid step of the
/// [`Lst`], and brakes in its own way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ested {
    lst: Lst,
    charger: Charger,
    /// The accelerator has worked and is shut until the brake is off (`Przys_blok`).
    accelerator_used: bool,
    load: LoadWeighing,
}

impl Ested {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            lst: Lst::new(config),
            charger: Charger::new(0.02),
            accelerator_used: false,
            load: LoadWeighing::default(),
        }
    }

    /// The state of the valve, the accelerator and the closing valve (`UpdateStatus`).
    fn update_status(&mut self, impulse: f64, chamber: f64, control: f64) {
        let ratio = self.lst.est.ratio;
        let base = &mut self.lst.est.base;
        if impulse < 0.25 && chamber + 0.08 > control {
            self.accelerator_used = false;
        }

        let status = &mut base.status;
        if chamber + 0.002 + impulse / ratio < control - 0.05 && self.accelerator_used {
            status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD); // a further step
        } else if chamber - 0.002 + (impulse - 0.1) / ratio > control - 0.05 {
            status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD); // the release
        } else if chamber + impulse / ratio > control - 0.05 {
            status.remove(BrakeStatus::APPLY); // the filling stopped
        } else if chamber + (impulse - 0.1) / ratio < control - 0.05 && impulse > 0.25 {
            status.insert(BrakeStatus::HOLD); // the release stopped
        }

        if chamber + 0.10 < control && impulse < 0.25 && !self.accelerator_used {
            // the braking begins
            base.chamber.fill(0.75 * chamber);
            base.sounds.insert(DistributorSounds::ACCELERATOR);
            self.accelerator_used = true;
        }
        self.charger.update_closing(impulse, chamber);
    }

    /// Fills the cylinders or lets them out to the pressure of the impulse chamber changed by the load, the rapid step and
    /// the electrodynamic brake, or to that of the independent brake or against slipping if it is higher (`CylinderFlow`).
    fn update_cylinder(&mut self, impulse: f64, input: &DistributorInput) {
        let DistributorInput { dt, speed, .. } = *input;
        let lst = &mut self.lst;
        let base = &mut lst.est.base;
        let rapid = speed > base.rapid_speed && base.delay.contains(BrakeDelays::R);
        lst.rapid_level += (lst.rapid_share * f64::from(rapid) - lst.rapid_level) * dt / 2.0;
        let reduction = max(1.0 - lst.rapid_level, 0.001);
        let mut target = max(
            self.load.coefficient * impulse / reduction * clamp(1.0 - lst.electrodynamic, 0.0, 1.0),
            lst.local_pressure,
        );
        if base.buttons.intersects(UniversalButtons::ANTI_SLIP_BRAKE) {
            target = max(target, base.anti_slip_pressure);
        }
        let mut speed = 1.0;
        if base.anti_slip_pressure < 0.1 && base.status.contains(BrakeStatus::ANTI_SLIP_RELEASE) {
            target = 0.0;
            speed = 3.0;
        }

        let auxiliary = base.auxiliary.pressure();
        let cylinder = base.cylinder.pressure();
        let size = base.cylinder_size;
        if cylinder > target {
            let flow = -pfvd(cylinder, 0.0, 0.05 * size * speed, target) * dt;
            base.cylinder.flow(flow);
        } else if cylinder < target && !base.status.contains(BrakeStatus::ANTI_SLIP_HOLD) {
            let flow = pfva(auxiliary, cylinder, 0.05 * size, target) * dt;
            base.cylinder.flow(flow);
            base.auxiliary.flow(-flow);
        }
    }
}

impl Distributor for Ested {
    inherits_lst!(lst);

    fn init(&mut self, start: &InitialState) {
        self.lst.init(start);
        self.lst.impulse.set_capacity(1.0);
        self.lst.impulse.fill(start.cylinder);
        self.charger.init(start.pipe);
        self.charger.nozzles = Nozzles {
            filling_p: 1.250 / 1.7,
            emptying_p: 0.907,
            filling_g: 0.510 / 1.7,
            emptying_g: 0.524 / 1.17,
            charging: 7.4,
            control_wide: 1.1,
            control_narrow: 0.9,
            closing_wide: 5.3,
            closing_narrow: 2.5,
            supply_p: 7.28,
            supply_g: 2.96,
        }
        .openings();
        let est = &mut self.lst.est;
        est.base.status = if start.cylinder > 1.0 {
            BrakeStatus::HOLD
        } else {
            BrakeStatus::NONE
        };
        est.ratio = 1.0 / (start.pipe_high - 0.05 - start.pipe_low) * est.base.max_pressure;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let auxiliary = self.base().auxiliary_pressure();
        let chamber = self.base().chamber_pressure();
        let impulse = self.lst.impulse.pressure();
        let control = self.lst.est.control.pressure();

        self.update_status(impulse, chamber, control);

        let est = &mut self.lst.est;
        let goods = f64::from(est.base.delay.contains(BrakeDelays::G));
        if est.base.releaser() {
            // evened out with the impulse chamber, whose air stays as it was; nothing lets go of the releaser by itself
            est.control.flow(pf(control, impulse, 0.024) * dt);
        }
        if !est.base.status.contains(BrakeStatus::HOLD) {
            let flow = pf(0.0, impulse, self.charger.nozzles.emptying(goods)) * dt;
            self.lst.impulse.flow(-flow);
        }
        if est.base.status.contains(BrakeStatus::APPLY) && impulse < est.base.max_pressure {
            let opening = self.charger.nozzles.filling(goods, impulse, FIRST_STEP);
            let flow = pf(auxiliary, impulse, opening) * dt;
            self.lst.impulse.flow(-flow);
            est.base.auxiliary.flow(flow);
        }

        self.update_cylinder(impulse, input);

        let est = &mut self.lst.est;
        let result = self
            .charger
            .step(&mut est.base, &mut est.control, impulse, chamber, input.pipe, dt);

        est.act();
        self.charger.intermediate.act();
        self.lst.impulse.act();
        result
    }

    fn electrodynamic_pressure(&self) -> f64 {
        self.lst.impulse.pressure() * self.load.coefficient
    }

    fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.load.set(tare_mass, load_mass, tare_pressure);
    }

    fn weigh(&mut self, mass: f64) {
        self.load.weigh(mass, self.lst.est.base.max_pressure);
    }
}
