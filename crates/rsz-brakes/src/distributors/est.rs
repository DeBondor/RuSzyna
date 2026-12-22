// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TESt, TESt3, TESt3AL2, TESt4R)
//! The Oerlikon ESt valves the others are derived from: [`Est`], and [`Est3`], [`Est3Al2`], [`Est4R`] made of it.
//!
//! The game makes none of these four itself: the models `ESt3`, `ESt3AL2` and `ESt4` of a .fiz are the
//! [`super::nest3::Nest3`]. The LSt, the EStED and the EP valves are made of the first one.
//!
//! In all the distributors here a flow `pf(a, b, ..)` is positive when it goes from `b` into `a`, and what a step gives
//! back is what flows into the brake pipe, so what the pipe loses has a minus.

use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::{BrakeDelays, BrakeStatus, DistributorSounds};
use crate::flow::{min, pf, pfva, pfvd};
use crate::load::LoadWeighing;
use crate::reservoir::Reservoir;
use serde::{Deserialize, Serialize};

/// What the main valve of a kind goes by, where the kinds differ.
#[derive(Clone, Copy, Debug)]
pub(super) struct MainValve {
    /// The pressure in the cylinders the first step is over at, bar.
    pub first_step: f64,
    /// The share of its pressure the accelerator leaves in the chamber.
    pub accelerator: f64,
    /// How much lower the cylinders are taken for when it decides to release, bar.
    pub release_margin: f64,
}

impl MainValve {
    const EST: Self = Self {
        first_step: 0.25,
        accelerator: 0.02,
        release_margin: 0.1,
    };

    /// Moves the valve by the pressure `braked` in the cylinders, or in the impulse chamber in front of them
    /// (`CheckState`): braking against the control reservoir, `ratio` times weaker than the cylinders press back.
    pub fn update(self, base: &mut DistributorBase, control: f64, ratio: f64, braked: f64) {
        let chamber = base.chamber.pressure();
        let holding = base.status.contains(BrakeStatus::HOLD);
        if braked > self.first_step {
            if holding {
                self.update_holding(&mut base.status, chamber, control, ratio, braked);
            } else if chamber + braked / ratio < control && (control - chamber) * ratio > 0.25 {
                base.status.insert(BrakeStatus::HOLD); // the release stopped
            }
        } else if chamber + 0.1 < control {
            // the braking begins
            if !holding {
                base.chamber.fill(self.accelerator * chamber);
                base.sounds.insert(DistributorSounds::ACCELERATOR);
            }
            base.status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD);
        }
        if !base.status.contains(BrakeStatus::HOLD) {
            base.sounds.insert(DistributorSounds::CYLINDER_EMPTYING);
        }
    }

    /// The holding valve: a further step, the filling stopped, or the release (`CheckStateHeld`).
    fn update_holding(self, status: &mut BrakeStatus, chamber: f64, control: f64, ratio: f64, braked: f64) {
        if chamber + 0.003 + braked / ratio < control {
            status.insert(BrakeStatus::APPLY);
        } else {
            if chamber + braked / ratio > control {
                status.remove(BrakeStatus::APPLY);
            }
            if chamber - 0.003 + (braked - self.release_margin) / ratio > control {
                status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD);
            }
        }
    }
}

/// The opening the cylinders are filled through: with G twice as big for the first stroke, and small after it.
pub(super) fn filling_opening(opening: f64, delay: BrakeDelays, braked: f64) -> f64 {
    let goods = delay == BrakeDelays::G;
    opening * (1.0 + f64::from(braked < 0.58 && goods)) * (1.13 - f64::from(braked > 0.6 && goods))
}

/// The opening the cylinders are let out through, small with G.
pub(super) fn emptying_opening(opening: f64, delay: BrakeDelays) -> f64 {
    opening * (1.37 - f64::from(delay == BrakeDelays::G))
}

/// How many times more the pressure in the cylinders changes than that in the pipe, for the full one at the full service
/// drop (`BVM`).
pub(super) fn valve_ratio(pipe_high: f64, pipe_low: f64, max_pressure: f64) -> f64 {
    1.0 / (pipe_high - pipe_low) * max_pressure
}

/// The valve the other ESt ones are derived from, working the cylinders directly (`TESt`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Est {
    /// What every distributor has.
    pub base: DistributorBase,
    /// The control reservoir, ZS (`CntrlRes`).
    pub(super) control: Reservoir,
    /// How many times more the pressure in the cylinders changes than that in the brake pipe (`BVM`).
    pub(super) ratio: f64,
}

impl Est {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            base: DistributorBase::new(config),
            control: Reservoir::default(),
            ratio: 0.0,
        }
    }

    /// Moves the main valve by the pressure in the cylinders or in the impulse chamber (`CheckState`).
    fn update_status(&mut self, braked: f64) {
        MainValve::EST.update(&mut self.base, self.control.pressure(), self.ratio, braked);
    }

    /// Lets the control reservoir out while the releaser is pulled, until it is under the pipe (`CheckReleaser`).
    pub(super) fn update_releaser(&mut self, dt: f64) {
        let chamber = min(
            self.base.chamber.pressure(),
            self.base.auxiliary.pressure() + 0.05,
        );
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
    fn control_opening(&self, braked: f64) -> f64 {
        let auxiliary = self.base.auxiliary.pressure();
        let control = self.control.pressure();
        let chamber = self.base.chamber.pressure();
        if chamber < control - 0.12 || auxiliary < control - 0.3 || braked > 0.4 {
            0.0
        } else if chamber > control + 0.4 {
            if auxiliary > control + 0.2 { 0.23 } else { 0.05 }
        } else if auxiliary > control - 0.1 {
            1.0
        } else {
            0.3
        }
    }

    /// How far the filler of the auxiliary reservoir is open (`BVs`).
    fn auxiliary_opening(&self, braked: f64) -> f64 {
        let auxiliary = self.base.auxiliary.pressure();
        let control = self.control.pressure();
        let chamber = self.base.chamber.pressure();
        if auxiliary < control - 0.3 {
            0.6
        } else if braked < 0.5 {
            if chamber > control + 0.4 { 0.1 } else { 0.3 }
        } else {
            0.0
        }
    }

    /// Fills the control reservoir through this opening, and gives what the pipe loses by it.
    pub(super) fn fill_control(&mut self, opening: f64, dt: f64) -> f64 {
        fill_control(&mut self.base, &mut self.control, opening, dt)
    }

    /// Fills the auxiliary reservoir and gives how much, of which 0.96 comes out of the pipe (`FillBrakeRes`).
    pub(super) fn fill_auxiliary(&mut self, braked: f64, dt: f64) -> f64 {
        let auxiliary = self.base.auxiliary.pressure();
        let chamber = self.base.chamber.pressure();
        let opening = self.auxiliary_opening(braked);
        if chamber - 0.05 > auxiliary {
            fill_auxiliary(&mut self.base, opening, dt)
        } else {
            0.0
        }
    }

    /// Takes over the flows of the step.
    pub(super) fn act(&mut self) {
        self.base.chamber.act();
        self.base.cylinder.act();
        self.base.auxiliary.act();
        self.control.act();
    }
}

/// Fills the control reservoir of a valve from its chamber, and gives what the pipe loses by it. The original has the sign
/// of this wrong: the pipe gains 0.96 of what the reservoir gets instead of losing it, here and in the KE and the CV1. It
/// is kept, as the charging of the trains goes by it.
pub(super) fn fill_control(
    base: &mut DistributorBase,
    control: &mut Reservoir,
    opening: f64,
    dt: f64,
) -> f64 {
    let flow = pf(control.pressure(), base.chamber.pressure(), opening) * dt;
    control.flow(flow);
    base.chamber.flow(-0.04 * flow);
    0.0 - 0.96 * flow
}

/// Fills the auxiliary reservoir from the chamber, opened to the share `opening`, and gives how much.
pub(super) fn fill_auxiliary(base: &mut DistributorBase, opening: f64, dt: f64) -> f64 {
    let flow = pf(
        base.auxiliary.pressure(),
        base.chamber.pressure(),
        0.02 * base.auxiliary_size * opening / 1.87,
    ) * dt;
    base.auxiliary.flow(flow);
    base.chamber.flow(-0.04 * flow);
    flow
}

impl Distributor for Est {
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
        let size = self.base.cylinder_size;

        self.update_status(braked);
        self.update_releaser(dt);

        let chamber = self.base.chamber.pressure();
        let mut taken = self.fill_control(0.0015 * self.control_opening(braked), dt);
        if !self.base.status.contains(BrakeStatus::HOLD) {
            self.base.cylinder.flow(-(pf(0.0, braked, 0.0058 * size) * dt));
        }
        if self.base.status.contains(BrakeStatus::APPLY) {
            let flow = pf(auxiliary, braked, 0.016 * size) * dt;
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

/// An ESt with the times of G and P (`TESt3`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Est3 {
    est: Est,
}

impl Est3 {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            est: Est::new(config),
        }
    }
}

impl Distributor for Est3 {
    inherits_est!(est);

    fn init(&mut self, start: &InitialState) {
        self.est.init(start);
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let est = &mut self.est;
        let auxiliary = est.base.auxiliary.pressure();
        let braked = est.base.cylinder.pressure();
        let (size, delay) = (est.base.cylinder_size, est.base.delay);

        est.update_status(braked);
        est.update_releaser(dt);

        let chamber = est.base.chamber.pressure();
        let mut taken = est.fill_control(0.0015 * est.control_opening(braked), dt);
        if !est.base.status.contains(BrakeStatus::HOLD) {
            let flow = pf(0.0, braked, emptying_opening(0.0042, delay) * size) * dt;
            est.base.cylinder.flow(-flow);
        }
        if est.base.status.contains(BrakeStatus::APPLY) {
            let flow = pf(auxiliary, braked, filling_opening(0.017, delay, braked) * size) * dt;
            est.base.auxiliary.flow(flow);
            est.base.cylinder.flow(-flow);
        }
        taken += est.fill_auxiliary(braked, dt) * 0.96;
        let flow = pf(input.pipe, chamber, 0.01) * dt;
        est.base.chamber.flow(-flow);

        est.act();
        flow - taken
    }
}

/// An ESt3 with the load relay AL2 behind an impulse chamber (`TESt3AL2`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Est3Al2 {
    est: Est,
    /// The impulse chamber, KI (`ImplsRes`).
    impulse: Reservoir,
    load: LoadWeighing,
}

impl Est3Al2 {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            est: Est::new(config),
            impulse: Reservoir::default(),
            load: LoadWeighing::default(),
        }
    }
}

impl Distributor for Est3Al2 {
    inherits_est!(est);

    fn init(&mut self, start: &InitialState) {
        self.est.init(start);
        self.impulse.set_capacity(1.0);
        self.impulse.fill(start.cylinder);
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let est = &mut self.est;
        let auxiliary = est.base.auxiliary.pressure();
        let impulse = self.impulse.pressure();
        let (size, delay) = (est.base.cylinder_size, est.base.delay);

        est.update_status(impulse);
        est.update_releaser(dt);

        let chamber = est.base.chamber.pressure();
        let mut taken = est.fill_control(0.0015 * est.control_opening(impulse), dt);
        if !est.base.status.contains(BrakeStatus::HOLD) {
            let flow = pf(0.0, impulse, emptying_opening(0.00017, delay)) * dt;
            self.impulse.flow(-flow);
        }
        if est.base.status.contains(BrakeStatus::APPLY) && impulse < est.base.max_pressure {
            let flow = pf(auxiliary, impulse, filling_opening(0.0008, delay, impulse)) * dt;
            est.base.auxiliary.flow(flow);
            self.impulse.flow(-flow);
        }
        taken += est.fill_auxiliary(impulse, dt) * 0.96;
        let flow = pf(input.pipe, chamber, 0.01) * dt;
        est.base.chamber.flow(-flow);
        let result = flow - taken;

        // the relay
        let cylinder = est.base.cylinder.pressure();
        let target = impulse * self.load.coefficient;
        if cylinder > target + 0.005 || impulse < 0.15 {
            est.base.cylinder.flow(-(pf(0.0, cylinder, 0.015 * size) * dt));
        }
        if cylinder < target - 0.005 && impulse > 0.15 {
            let flow = pf(auxiliary, cylinder, 0.020 * size) * dt;
            est.base.auxiliary.flow(flow);
            est.base.cylinder.flow(-flow);
        }

        self.impulse.act();
        est.act();
        result
    }

    fn set_load_weighing(&mut self, tare_mass: f64, load_mass: f64, tare_pressure: f64) {
        self.load.set(tare_mass, load_mass, tare_pressure);
    }

    fn weigh(&mut self, mass: f64) {
        self.load.weigh(mass, self.est.base.max_pressure);
    }
}

/// An ESt4 with the rapid step (`TESt4R`): over 70 km/h, and down to 55 km/h once in, the cylinders get up to the whole
/// pressure of the impulse chamber, and about half of it otherwise.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Est4R {
    est: Est,
    /// The impulse chamber, KI (`ImplsRes`).
    impulse: Reservoir,
    /// The rapid step is in (`RapidStatus`).
    rapid: bool,
    /// How far it has come in, 0 to 0.9 (`RapidTemp`).
    rapid_level: f64,
}

impl Est4R {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            est: Est::new(config),
            impulse: Reservoir::default(),
            rapid: false,
            rapid_level: 0.0,
        }
    }
}

impl Distributor for Est4R {
    inherits_est!(est);

    /// Sets it to R whatever the setting asked for, as in the original.
    fn init(&mut self, start: &InitialState) {
        self.est.init(start);
        self.impulse.set_capacity(1.0);
        self.impulse.fill(start.cylinder);
        self.est.base.delay = BrakeDelays::R;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let est = &mut self.est;
        let auxiliary = est.base.auxiliary.pressure();
        let impulse = self.impulse.pressure();
        let size = est.base.cylinder_size;

        est.update_status(impulse);
        est.update_releaser(dt);

        let chamber = est.base.chamber.pressure();
        let mut taken = est.fill_control(0.0015 * est.control_opening(impulse) / 1.8, dt);
        if !est.base.status.contains(BrakeStatus::HOLD) {
            self.impulse
                .flow(-(pf(0.0, impulse, 0.00037 * 1.14 * 15.0 / 19.0) * dt));
        }
        if est.base.status.contains(BrakeStatus::APPLY) {
            // the original doesn't take this air from the auxiliary reservoir
            self.impulse.flow(-(pf(auxiliary, impulse, 0.0014) * dt));
        }
        taken += est.fill_auxiliary(impulse, dt) * 0.96;
        let flow = pf(input.pipe, chamber, 0.01 * est.base.auxiliary_size) * dt;
        est.base.chamber.flow(-flow);
        let result = flow - taken;

        self.rapid = est.base.delay.contains(BrakeDelays::R)
            && ((input.speed > 55.0 && self.rapid) || input.speed > 70.0);
        self.rapid_level += (0.9 * f64::from(self.rapid) - self.rapid_level) * dt / 2.0;
        let anti_slip = est.base.status.contains(BrakeStatus::ANTI_SLIP_HOLD);
        let reduction = if anti_slip { 1000.0 } else { 1.9 - self.rapid_level };
        let cylinder = est.base.cylinder.pressure();
        if cylinder * reduction > impulse + 0.005 || impulse < 0.25 {
            let opening = if anti_slip {
                0.115 * size * 4.0
            } else {
                0.115 * size
            };
            let flow = pfvd(cylinder, 0.0, opening, impulse / reduction) * dt;
            est.base.cylinder.flow(-flow);
        }
        if cylinder * reduction < impulse - 0.005 && impulse > 0.3 {
            let flow = pfva(auxiliary, cylinder, 0.60 * size, impulse / reduction) * dt;
            est.base.auxiliary.flow(-flow);
            est.base.cylinder.flow(flow);
        }

        self.impulse.act();
        est.act();
        result
    }
}
