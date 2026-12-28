// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/oerlikonest.cpp (TNESt3)
//! The Oerlikon ESt with its nozzles and relays, of the models `NESt3`, `ESt3`, `ESt3AL2` and `ESt4`: what most wagons and
//! coaches of the game brake with.

use super::charger::{Charger, Nozzles};
use super::{Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState};
use crate::flags::{BrakeDelays, BrakeStatus, DistributorSounds};
use crate::flow::{d2a, max, min, pf};
use crate::load::LoadWeighing;
use crate::relay::{RapidRelay, Relay, RelayChain, RelayKind};
use crate::reservoir::Reservoir;
use serde::{Deserialize, Serialize};

/// What the springs press the main valve with, as a difference between the control reservoir and the pipe, bar.
const SPRING: f64 = 0.21;
/// The smallest step of braking in the cylinders, bar.
const SMALLEST_STEP: f64 = 0.28;

/// The ESt3 and ESt4 with their relays (`TNESt3`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nest3 {
    /// What every distributor has.
    pub base: DistributorBase,
    /// The control reservoir, ZS (`CntrlRes`).
    control: Reservoir,
    charger: Charger,
    /// The relays between the main valve and the cylinders (`Przekladniki`).
    relays: RelayChain,
    /// How many times more the pressure in the cylinders changes than that in the brake pipe, less the springs (`BVM`).
    ratio: f64,
    /// The accelerator has worked and is shut until the brake is off (`Przys_blok`).
    accelerator_used: bool,
    /// The rapid step is in (`RapidStatus`).
    rapid: bool,
    /// Up to this pressure the cylinders are filled faster, bar (`Podskok`); under zero for no such jump.
    jump: f64,
    /// The valve stops at the highest pressure by itself (`HBG300`).
    limited: bool,
    /// The releaser works until the control reservoir is down, not only while it is pulled (`autom`).
    automatic_releaser: bool,
    load: LoadWeighing,
    /// The pressure of the independent brake, bar (`LBP`).
    local_pressure: f64,
}

impl Nest3 {
    /// A valve of this definition, for cylinders of `size`: 10, 12, 14 or 16 inches, or 100, 150, 200 or 375 litres of the
    /// auxiliary reservoir (`SetSize`). The text of the `parameters` has the relays in it: `ESt3` for none of the rapid step,
    /// else `-ED` or `-s216` for those of the locomotives and of the coaches, `AL2` or `PZZ` for the one of the load or of
    /// the independent brake; `3d` or `4d` for a releaser let go at once, `HBG300` for the limit of the pressure.
    ///
    /// With any other size neither the cylinders nor the auxiliary reservoir get anything. The original leaves two of the
    /// nozzles then as the memory was; they are shut here.
    pub fn new(config: &DistributorConfig, size: i32, parameters: &str) -> Self {
        let has = |word| parameters.contains(word);
        let rapid = !has("ESt3");
        let first = match (rapid, has("-ED"), has("-s216")) {
            (false, ..) => RelayKind::Pipe,
            (true, true, _) => RelayKind::Rapid(RapidRelay::new(2.0, 18.0)),
            (true, false, true) => RelayKind::Rapid(RapidRelay::new(2.0, 16.0)),
            (true, false, false) => RelayKind::Rapid(RapidRelay::new(2.0, 0.0)),
        };
        // the relays are told the load, the pressures and the slipping at the end of a step, so the first step goes by these
        let (second, second_capacity) = if has("AL2") {
            (RelayKind::Continuous { ratio: 0.0 }, 1.0)
        } else if has("PZZ") {
            (RelayKind::DoubleCheck { local_pressure: 0.0 }, 2.0)
        } else {
            (RelayKind::Pipe, 2.0)
        };
        let third = match (rapid, has("-ED")) {
            (false, _) => RelayKind::Pipe,
            (true, true) => RelayKind::ElectroDynamic { max_pressure: 0.0 },
            (true, false) => RelayKind::AntiSlip { slipping: false },
        };

        let mut bores = bores(size);
        if has("AL2") {
            // to the 1 l of the impulse chamber of this relay
            bores.filling_p *= 0.914;
            bores.filling_g *= 0.885;
            bores.emptying_p *= 0.82;
            bores.emptying_g *= 0.8;
        }
        let mut charger = Charger::new(d2a(5.0));
        charger.nozzles = bores.openings();
        Self {
            base: DistributorBase::new(config),
            control: Reservoir::default(),
            charger,
            relays: RelayChain([
                Relay::new(first, 1.0, 0.0),
                Relay::new(second, second_capacity, 0.0),
                Relay::new(third, 3.0, 0.0),
            ]),
            ratio: 0.0,
            accelerator_used: true,
            rapid: true,
            jump: if rapid { -1.0 } else { 0.7 },
            limited: has("HBG300"),
            automatic_releaser: !(has("3d") || has("4d")),
            load: LoadWeighing::default(),
            local_pressure: 0.0,
        }
    }

    /// The pressure asked for in the cylinders, bar; at least the smallest step once it is over zero (`CelBCP`).
    fn target(&self, control: f64, chamber: f64) -> f64 {
        let target = (control - SPRING - chamber) * self.ratio;
        if target > 0.0 {
            max(target, SMALLEST_STEP)
        } else {
            target
        }
    }

    /// What the nozzle of the release lets out of the cylinders in a step, l at 1 bar.
    ///
    /// Less than 0.08 bar over the pressure asked for its opening is under zero, and it lets air in which comes from nowhere:
    /// the pressure settles 0.08 bar over the one asked for, from below as well. So does the original, and the bits are
    /// compared with it, so it stays.
    fn release_flow(&self, braked: f64, target: f64, goods: f64, dt: f64) -> f64 {
        // without a step asked for it releases to nothing
        let rest = if target > 0.0 { target + 0.1 } else { 0.0 };
        pf(0.0, braked, self.charger.nozzles.emptying(goods)) * dt * (0.1 + 4.9 * min(0.2, braked - rest))
    }

    /// The air [`Nest3::release_flow`] makes in the next step, l at 1 bar, for the tests which count the air.
    #[cfg(test)]
    pub(super) fn made_by_releasing(&self, dt: f64) -> f64 {
        let chamber = self.base.chamber.pressure();
        let braked = self.relays.pressure(&self.base.cylinder);
        let control = self.control.pressure();
        let goods = f64::from(self.base.delay.contains(BrakeDelays::G));
        let mut next = self.clone();
        next.update_status(braked, chamber, control);
        if next.base.status.contains(BrakeStatus::HOLD) {
            return 0.0;
        }
        let flow = next.release_flow(braked, next.target(control, chamber), goods, dt);
        (-flow).max(0.0)
    }

    /// The state of the main valve, the accelerator and the closing valve (`CheckState`).
    fn update_status(&mut self, braked: f64, chamber: f64, control: f64) {
        if braked < 0.25 && chamber + 0.08 > control {
            self.accelerator_used = false;
        }

        let target = self.target(control, chamber);
        let status = &mut self.base.status;
        if braked < target - 0.01 * self.ratio && self.accelerator_used {
            status.insert(BrakeStatus::APPLY | BrakeStatus::HOLD); // a further step
        } else if braked - 0.1 > target + 0.01 * self.ratio {
            status.remove(BrakeStatus::APPLY | BrakeStatus::HOLD); // the release
        } else if braked > target {
            status.remove(BrakeStatus::APPLY); // the filling stopped
        } else if braked - 0.1 < target && braked > 0.25 {
            status.insert(BrakeStatus::HOLD); // the release stopped
        }
        if !status.contains(BrakeStatus::HOLD) {
            self.base.sounds.insert(DistributorSounds::CYLINDER_EMPTYING);
        }

        if chamber + 0.10 < control && braked < 0.25 && !self.accelerator_used {
            // the braking begins
            self.base.chamber.fill(0.1 * chamber);
            self.base.sounds.insert(DistributorSounds::ACCELERATOR);
            self.accelerator_used = true;
        }
        self.charger.update_closing(braked, chamber);
    }

    /// Lets the control reservoir out by the releaser, which lets go by itself (`CheckReleaser`).
    fn update_releaser(&mut self, control: f64, dt: f64) {
        if self.base.releaser() {
            self.control.flow(pf(control, 0.0, 0.0049) * dt); // 15 l from 5.0 to 0.4 bar in 23 s
            // the chamber as the accelerator has left it
            if control < self.base.chamber.pressure() + 0.3 || !self.automatic_releaser {
                self.base.set_releaser(false);
            }
        }
    }

    /// Tells the relays how things are, for the next step.
    fn set_relays(&mut self, speed: f64) {
        for relay in &mut self.relays.0 {
            match &mut relay.kind {
                RelayKind::Rapid(relay) => {
                    let speed = speed.abs();
                    self.rapid = self.base.delay.contains(BrakeDelays::R)
                        && (speed > 70.0 || (speed > 50.0 && self.rapid) || self.base.friction.is_disc());
                    relay.rapid = self.rapid;
                }
                RelayKind::AntiSlip { slipping } => {
                    *slipping = self.base.status.contains(BrakeStatus::ANTI_SLIP_HOLD);
                }
                RelayKind::ElectroDynamic { max_pressure } => {
                    // the speed a distributor is given has no sign, so the first is never so
                    *max_pressure = if speed < -15.0 {
                        0.0
                    } else {
                        self.base.max_pressure * 3.0
                    };
                }
                RelayKind::Continuous { ratio } => *ratio = self.load.coefficient,
                RelayKind::DoubleCheck { local_pressure } => *local_pressure = self.local_pressure,
                RelayKind::Pipe => {}
            }
        }
    }
}

/// The bores of the nozzles for a size, mm.
fn bores(size: i32) -> Nozzles {
    // the reservoirs of a size by themselves: the cylinders are worked through a chamber of 1 l
    let by_volume = |emptying_p, charging, closing_wide, closing_narrow, supply_p, supply_g| Nozzles {
        filling_p: 1.250,
        emptying_p,
        filling_g: 0.510,
        emptying_g: 0.524,
        charging,
        closing_wide,
        closing_narrow,
        supply_p,
        supply_g,
        ..Nozzles::default()
    };
    // and those of the cylinders of a size in inches
    let by_cylinders =
        |filling: (f64, f64), emptying: (f64, f64), charging, closing_wide, closing_narrow| Nozzles {
            filling_p: filling.0,
            emptying_p: emptying.0,
            filling_g: filling.1,
            emptying_g: emptying.1,
            charging,
            closing_wide,
            closing_narrow,
            supply_p: filling.0,
            supply_g: filling.1,
            ..Nozzles::default()
        };
    let nozzles = match size {
        16 => by_cylinders((5.0, 2.0), (3.4, 1.75), 3.8, 2.70, 1.25),
        14 => by_cylinders((4.3, 1.83), (2.85, 1.57), 3.4, 2.20, 1.10),
        12 => by_cylinders((3.7, 1.62), (2.50, 1.39), 2.65, 1.80, 0.85),
        10 => by_cylinders((3.1, 1.35), (2.0, 1.13), 1.6, 1.55, 0.7),
        200 => by_volume(0.907 / 1.15, 7.4, 5.3, 2.5, 7.28, 2.96),
        375 => by_volume(0.907 / 1.15, 13.0, 9.6, 4.4, 9.92, 3.99),
        150 => by_volume(0.907, 5.8, 4.1, 1.9, 6.33, 2.58),
        100 => by_volume(0.907, 4.2, 2.9, 1.4, 5.19, 2.14),
        _ => Nozzles::default(),
    };
    Nozzles {
        control_wide: 1.1,
        control_narrow: 0.9,
        ..nozzles
    }
}

impl Distributor for Nest3 {
    fn base(&self) -> &DistributorBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut DistributorBase {
        &mut self.base
    }

    /// Leaves the relays as they were, so one with a chamber of its own starts without the pressure of the cylinders.
    fn init(&mut self, start: &InitialState) {
        self.base.chamber.fill(start.pipe);
        self.base.cylinder.fill(start.cylinder);
        self.base.auxiliary.fill(start.pipe);
        self.control = Reservoir::new(15.0);
        self.control.fill(start.pipe_high);
        self.base.status = if start.cylinder > 1.0 {
            BrakeStatus::HOLD
        } else {
            BrakeStatus::NONE
        };
        self.charger.init(start.pipe);
        self.ratio = 1.0 / (start.pipe_high - SPRING - start.pipe_low) * self.base.max_pressure;
        self.base.delay = start.delay;
    }

    fn step(&mut self, input: &DistributorInput) -> f64 {
        let dt = input.dt;
        let auxiliary = self.base.auxiliary.pressure();
        let chamber = self.base.chamber.pressure();
        let braked = self.relays.pressure(&self.base.cylinder);
        let control = self.control.pressure();
        let goods = f64::from(self.base.delay.contains(BrakeDelays::G));

        self.update_status(braked, chamber, control);
        self.update_releaser(control, dt);

        let target = self.target(control, chamber);
        if !self.base.status.contains(BrakeStatus::HOLD) {
            let flow = self.release_flow(braked, target, goods, dt);
            self.relays.flow(-flow);
        }
        if self.base.status.contains(BrakeStatus::APPLY)
            && braked * f64::from(self.limited) < self.base.max_pressure
        {
            let flow = pf(
                auxiliary,
                braked,
                self.charger.nozzles.filling(goods, braked, self.jump),
            ) * dt
                * (0.1 + 4.9 * min(0.2, target - braked));
            self.relays.flow(-flow);
            self.base.auxiliary.flow(flow);
        }

        self.relays
            .update(dt, &mut self.base.auxiliary, &mut self.base.cylinder);
        self.set_relays(input.speed);

        let result = self
            .charger
            .step(&mut self.base, &mut self.control, braked, chamber, input.pipe, dt);

        self.base.chamber.act();
        self.base.cylinder.act();
        self.base.auxiliary.act();
        self.control.act();
        self.charger.intermediate.act();
        self.relays.act();
        result
    }

    fn control_pressure(&self) -> f64 {
        self.control.pressure()
    }

    fn has_control_reservoir(&self) -> bool {
        true
    }

    fn brake_ratio(&self, drop: f64) -> f64 {
        let highest = self.base.max_pressure;
        if highest <= 0.0 || self.ratio <= 0.0 {
            return drop;
        }
        let full_drop = highest / self.ratio + SPRING;
        let target = (drop * full_drop - SPRING) * self.ratio;
        if target > 0.0 {
            max(target, SMALLEST_STEP) / highest
        } else {
            0.0
        }
    }

    fn rapid_ratio(&self, speed: f64) -> f64 {
        match self.relays.0[0].kind {
            // the step goes out at 50 km/h; with discs it stays
            RelayKind::Rapid(relay) if !self.base.friction.is_disc() && speed < 50.0 => 1.0 / relay.ratio,
            _ => 1.0,
        }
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

    /// Leaves the relays, like the cylinders, as they are.
    fn empty(&mut self) {
        self.base.chamber.fill(0.0);
        self.base.auxiliary.fill(0.0);
        self.charger.intermediate.fill(0.0);
        self.control.fill(0.0);
    }
}
