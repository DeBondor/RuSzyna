// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TLSt)
//! The Oerlikon LSt of the locomotives, with the independent brake, the rapid step and the release for the
//! electrodynamic brake.

use super::est::Est;
use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::{BrakeDelays, BrakeStatus, DistributorSounds, UniversalButtons};
use crate::flow::{max, min, pf, pf_soft, pf1, pfva, pfvd};
use crate::reservoir::Reservoir;
use serde::{Deserialize, Serialize};

/// The LSt (`TLSt`). Its impulse chamber works the other way round than that of the others: it follows the brake pipe, and
/// the brake is as strong as it is below the control reservoir.
///
/// The C++ derives it from `TESt4R`, whose rapid step it doesn't use; here it is made of [`Est`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lst {
    /// The control reservoir and the rest of an ESt.
    pub(super) est: Est,
    /// The impulse chamber, KI (`ImplsRes`).
    pub(super) impulse: Reservoir,
    /// How far the rapid step has come in, of `rapid_share` (`RapidTemp`).
    pub(super) rapid_level: f64,
    /// By how much the rapid step lowers the ratio of the relay (`RM`); under zero with a ratio over 1.
    pub(super) rapid_share: f64,
    /// The pressure of the independent brake, bar (`LBP`).
    pub(super) local_pressure: f64,
    /// How much the electrodynamic brake works, 0 to 1 (`EDFlag`).
    pub(super) electrodynamic: f64,
    /// The speeds the rapid step comes in over and goes out under, km/h.
    rapid_on_speed: f64,
    rapid_off_speed: f64,
    /// The rapid step held between them (`rapidStage`).
    rapid: bool,
}

impl Lst {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            est: Est::new(config),
            impulse: Reservoir::default(),
            rapid_level: 0.0,
            rapid_share: 0.0,
            local_pressure: 0.0,
            electrodynamic: 0.0,
            rapid_on_speed: 55.0,
            rapid_off_speed: 55.0,
            rapid: false,
        }
    }

    /// The state of the valve, by the pressures in the impulse chamber, the chamber and the control reservoir
    /// (`UpdateStatusLSt`). The cylinders don't go by it: it is what is heard and shown.
    fn update_status(&mut self, impulse: f64, chamber: f64, control: f64) {
        let ratio = self.est.ratio;
        let base = &mut self.est.base;
        if base.status.contains(BrakeStatus::HOLD) && impulse > 0.25 {
            if chamber + 0.003 + impulse / ratio < control {
                base.status.insert(BrakeStatus::APPLY); // a further step
            } else if chamber - 0.003 + (impulse - 0.1) / ratio > control {
                base.status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD); // the release
            } else if chamber + impulse / ratio > control {
                base.status.remove(BrakeStatus::APPLY); // the filling stopped
            }
        } else if chamber + 0.10 < control && impulse < 0.25 {
            // the braking begins
            if !base.status.contains(BrakeStatus::HOLD) {
                base.sounds.insert(DistributorSounds::ACCELERATOR);
            }
            base.status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD);
        } else if chamber + (impulse - 0.1) / ratio < control
            && (control - chamber) * ratio > 0.25
            && impulse > 0.25
        {
            base.status.insert(BrakeStatus::HOLD); // the release stopped
        }
        if !base.status.contains(BrakeStatus::HOLD) {
            base.sounds.insert(DistributorSounds::CYLINDER_EMPTYING);
        }
    }

    /// The releaser, or the universal button for it, evens the control reservoir out with the impulse chamber, whose air
    /// stays as it was (`ReleaserLSt`).
    fn update_releaser(&mut self, impulse: f64, control: f64, dt: f64) {
        let base = &mut self.est.base;
        if base.releaser() || base.buttons.intersects(UniversalButtons::RELEASE) {
            if control < 0.0 {
                base.set_releaser(false);
            } else {
                self.est.control.flow(pf1(control, impulse, 0.024) * dt);
            }
        }
    }

    /// Fills the cylinders or lets them out to the pressure asked for by the chambers, the braking against slipping and
    /// the rapid step, or to that of the independent brake if it is higher (`CylinderFlowLSt`).
    fn update_cylinder(&mut self, impulse: f64, control: f64, input: &DistributorInput) {
        let DistributorInput { dt, speed, .. } = *input;
        let base = &mut self.est.base;
        let rapid_setting = base.delay.contains(BrakeDelays::R);
        let mut rapid = speed > self.rapid_on_speed && rapid_setting;
        if self.rapid_off_speed < self.rapid_on_speed {
            // once in, the step stays until the speed falls under the lower one
            self.rapid = rapid_setting
                && (speed > self.rapid_on_speed || (self.rapid && speed > self.rapid_off_speed));
            rapid = self.rapid;
        }
        self.rapid_level += (self.rapid_share * f64::from(rapid) - self.rapid_level) * dt / 2.0;
        let reduction = if self.electrodynamic > 0.2 {
            10000.0
        } else {
            1.0 - self.rapid_level
        };
        let anti_slip = if base.buttons.intersects(UniversalButtons::ANTI_SLIP_BRAKE)
            || base.status.contains(BrakeStatus::ANTI_SLIP_RELEASE)
        {
            base.anti_slip_pressure
        } else {
            0.0
        };
        let target = max(
            ((control - impulse) * self.est.ratio + anti_slip) / reduction,
            self.local_pressure,
        );

        let auxiliary = base.auxiliary.pressure();
        let cylinder = base.cylinder.pressure();
        let size = base.cylinder_size;
        if cylinder > target + 0.005 || target < 0.28 {
            let flow = pfvd(cylinder, 0.0, 0.005 * 7.0 * size, target) * dt;
            base.cylinder.flow(-flow);
        }
        if cylinder < target - 0.005 && target > 0.29 {
            let flow = -pfva(auxiliary, cylinder, 0.002 * 7.0 * size * 2.0, target) * dt;
            base.auxiliary.flow(flow);
            base.cylinder.flow(-flow);
        }
    }
}

impl Distributor for Lst {
    inherits_est!(est);

    fn init(&mut self, start: &InitialState) {
        self.est.init(start);
        self.est.base.chamber.set_capacity(1.0);
        self.impulse.set_capacity(8.0);
        self.impulse.fill(start.pipe);
        self.est.base.auxiliary.fill(8.0);
        self.est.base.chamber.fill(start.pipe);
        self.electrodynamic = 0.0;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let ratio = self.est.ratio;
        let chamber = self.est.base.chamber.pressure();
        let impulse = self.impulse.pressure();
        let control = self.est.control.pressure();

        self.update_status(impulse, chamber, control);
        self.update_releaser(impulse, control, dt);

        let braked = (control - impulse) * ratio;
        let opening = if braked > 0.5 { 0.0 } else { 0.5 };
        let flow = pf1(control, chamber, 0.0015 * opening / 1.8 / 2.0) * dt;
        self.est.control.flow(flow);
        self.est.base.chamber.flow(-0.04 * flow);
        // the wrong sign of the others, see `fill_control` of the ESt
        let taken = 0.0 - 0.96 * flow;

        // the impulse chamber follows the pipe, slower with G once the brake is on
        let slow = f64::from(braked > 1.0 && self.est.base.delay == BrakeDelays::G);
        let flow = if chamber > impulse {
            pf_soft(chamber, impulse, 0.00043 * (1.5 - slow), 0.1) * dt
        } else if control - impulse < 1.5 {
            pf_soft(chamber, impulse, 0.001472 * (1.36 - slow), 0.1) * dt
        } else {
            0.0
        };
        self.impulse.flow(-flow);
        self.est.base.chamber.flow(flow);
        let flow = pf_soft(input.pipe, chamber, 0.01, 0.1) * dt;
        self.est.base.chamber.flow(-flow);

        self.update_cylinder(impulse, control, input);

        self.impulse.act();
        self.est.act();
        flow - taken
    }

    /// Fills the auxiliary reservoir from the main pipe.
    fn main_pipe_flow(&mut self, pressure: f64, dt: f64) -> f64 {
        let auxiliary = &mut self.est.base.auxiliary;
        let flow = min(pf(pressure, auxiliary.pressure(), 0.01 * dt), 0.0);
        auxiliary.flow(-flow);
        flow
    }

    fn electrodynamic_pressure(&self) -> f64 {
        (self.est.control.pressure() - self.impulse.pressure()) * self.est.ratio
    }

    fn set_rapid_ratio(&mut self, ratio: f64) {
        self.rapid_share = 1.0 - ratio;
    }

    fn set_rapid_speeds(&mut self, on: f64, off: f64) {
        self.rapid_on_speed = on;
        self.rapid_off_speed = min(off, on);
    }

    fn set_local_pressure(&mut self, pressure: f64) {
        self.local_pressure = pressure;
    }

    fn set_electrodynamic(&mut self, state: f64) {
        self.electrodynamic = state;
    }
}
