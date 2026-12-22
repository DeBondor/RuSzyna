// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp, physics/brakes.h (TBrake)
//! What all distributors share: the trait, its input, the reservoirs and the settings (`TBrake`).

use crate::flags::{BrakeDelays, BrakeStatus, DistributorSounds, UniversalButtons};
use crate::friction::FrictionPair;
use crate::reservoir::{BrakeCylinder, Reservoir};
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

/// What a distributor is made for, from the definition of the vehicle: the parameters of the constructors of the C++,
/// but for the axles and the blocks on them, which none of the valves reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DistributorConfig {
    /// The highest pressure in the cylinders in service braking, bar.
    pub max_pressure: f64,
    /// The radius of a cylinder, m.
    pub cylinder_radius: f64,
    /// The stroke of a cylinder, m.
    pub cylinder_stroke: f64,
    /// The capacity of the auxiliary reservoir, l.
    pub auxiliary_volume: f64,
    /// How many cylinders there are.
    pub cylinder_count: u32,
    /// The delay settings there are.
    pub delays: BrakeDelays,
    /// What rubs.
    pub friction: FrictionPair,
}

/// The state a distributor starts in (the parameters of `Init`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct InitialState {
    /// The pressure in the brake pipe, bar.
    pub pipe: f64,
    /// The highest working pressure of the brake pipe, bar (`HPP`).
    pub pipe_high: f64,
    /// The lowest one, of the full service brake, bar (`LPP`).
    pub pipe_low: f64,
    /// The pressure in the cylinders, bar.
    pub cylinder: f64,
    /// The delay setting.
    pub delay: BrakeDelays,
}

/// What a distributor is given for a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DistributorInput {
    /// The pressure in the brake pipe, bar; 0 for a brake which is cut out.
    pub pipe: f64,
    /// The length of the step, s.
    pub dt: f64,
    /// The speed of the vehicle, km/h, without a sign.
    pub speed: f64,
}

/// What every distributor has. `Default` is one litre reservoirs and nothing else; make one with
/// [`DistributorBase::new`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DistributorBase {
    /// The brake cylinders (`BrakeCyl`).
    pub cylinder: BrakeCylinder,
    /// The auxiliary reservoir, ZP (`BrakeRes`).
    pub auxiliary: Reservoir,
    /// The chamber of the valve, which follows the brake pipe (`ValveRes`).
    pub chamber: Reservoir,
    /// The delay settings there are (`BrakeDelays`).
    pub available_delays: BrakeDelays,
    /// The delay setting now (`BrakeDelayFlag`).
    pub delay: BrakeDelays,
    /// What rubs (`FM`, `Material`).
    pub friction: FrictionPair,
    /// The share of the friction the water and the ice leave, which the vehicle sets every step.
    pub weather_factor: f64,
    /// The highest pressure in the cylinders in service braking, bar (`MaxBP`).
    pub max_pressure: f64,
    /// The area of all the pistons, m^2 (`BCA`).
    pub piston_area: f64,
    /// The size of the auxiliary reservoir against that of a 14" cylinder (`SizeBR`).
    pub auxiliary_size: f64,
    /// The size of the cylinders against a 14" one (`SizeBC`).
    pub cylinder_size: f64,
    /// The double check valve is over to the independent brake (`DCV`).
    pub double_check: bool,
    /// The pressure of the braking against slipping, bar (`ASBP`).
    pub anti_slip_pressure: f64,
    /// The speed the rapid step works over, km/h (`RV`).
    pub rapid_speed: f64,
    /// The universal buttons pressed (`UniversalFlag`).
    pub buttons: UniversalButtons,
    /// What the valve is doing (`BrakeStatus`).
    pub status: BrakeStatus,
    /// What has been heard since it was last asked for (`SoundFlag`).
    pub sounds: DistributorSounds,
}

impl DistributorBase {
    /// The reservoirs without pressure and the sizes worked out from the definition.
    pub fn new(config: &DistributorConfig) -> Self {
        let DistributorConfig {
            cylinder_radius: radius,
            cylinder_stroke: stroke,
            ..
        } = *config;
        let count = f64::from(config.cylinder_count);
        let piston_area = count * radius * radius * std::f64::consts::PI;
        Self {
            cylinder: BrakeCylinder::new(stroke * piston_area * 1000.0),
            auxiliary: Reservoir::new(config.auxiliary_volume),
            chamber: Reservoir::new(0.25),
            available_delays: config.delays,
            delay: BrakeDelays::P,
            friction: config.friction,
            weather_factor: 1.0,
            max_pressure: config.max_pressure,
            piston_area,
            auxiliary_size: config.auxiliary_volume * 0.0128,
            // to a 14" cylinder at 4.2 bar
            cylinder_size: count * radius * radius * stroke * 210.88 * config.max_pressure / 4.2,
            ..Self::default()
        }
    }

    /// The pressure in the cylinders, bar (`GetBCP`).
    pub fn cylinder_pressure(&self) -> f64 {
        self.cylinder.pressure()
    }

    /// The pressure in the auxiliary reservoir, bar (`GetBRP`).
    pub fn auxiliary_pressure(&self) -> f64 {
        self.auxiliary.pressure()
    }

    /// The pressure in the chamber of the valve, bar (`GetVRP`).
    pub fn chamber_pressure(&self) -> f64 {
        self.chamber.pressure()
    }

    /// The force of the pistons, kN (`GetBCF`).
    pub fn piston_force(&self) -> f64 {
        self.piston_area * 100.0 * self.cylinder.pressure()
    }

    /// The coefficient of friction at a speed, km/h, with a force on a block, kN, in the weather there is (`GetFC`).
    pub fn friction_coefficient(&self, speed: f64, force: f64) -> f64 {
        self.friction.coefficient(force, speed) * self.weather_factor
    }

    /// Changes the delay setting, if the valve has it; says whether it changed (`SetBDF`). As in the original a setting of
    /// none counts as one it has.
    pub fn set_delay(&mut self, delay: BrakeDelays) -> bool {
        let changes = self.available_delays.contains(delay) && delay != self.delay;
        if changes {
            self.delay = delay;
        }
        changes
    }

    /// Pulls the releaser or lets it go (`Releaser`).
    pub fn set_releaser(&mut self, on: bool) {
        self.status.set(BrakeStatus::RELEASER, on);
    }

    /// Whether the releaser is pulled.
    pub fn releaser(&self) -> bool {
        self.status.contains(BrakeStatus::RELEASER)
    }

    /// Tells the valve of the slipping wheels (`ASB`): to stop filling, to release. The hand button of the original asks
    /// only for the release, the automatic protection for the release, or for both when the wheels are being locked.
    pub fn set_anti_slip(&mut self, hold: bool, release: bool) {
        self.status.set(BrakeStatus::ANTI_SLIP_HOLD, hold);
        self.status.set(BrakeStatus::ANTI_SLIP_RELEASE, release);
    }

    /// Gives what has been heard and forgets it (`GetSoundFlag`).
    pub fn take_sounds(&mut self) -> DistributorSounds {
        std::mem::take(&mut self.sounds)
    }
}

/// The distributor of a vehicle: the valve which fills the brake cylinders as the pressure in the brake pipe falls.
///
/// The methods without a body are the valve's own; the others do what `TBrake` does, which is mostly nothing, and a valve
/// overrides those its C++ class overrides.
pub trait Distributor: Debug + Send + Sync {
    /// What it has in common with the others.
    fn base(&self) -> &DistributorBase;

    /// The same, to change.
    fn base_mut(&mut self) -> &mut DistributorBase;

    /// Puts the valve into its state at the start (`Init`).
    fn init(&mut self, start: &InitialState) {
        self.base_mut().delay = start.delay;
    }

    /// A step (`GetPF`). Gives the air which leaves the brake pipe, with a minus: the caller lets it flow into the pipe.
    fn step(&mut self, input: &DistributorInput) -> f64;

    /// The air a step of `dt` seconds takes from the main pipe with this pressure, with a minus; the caller lets it flow
    /// into the main pipe (`GetHPFlow`). Called once after every [`Distributor::step`].
    fn main_pipe_flow(&mut self, _pressure: f64, _dt: f64) -> f64 {
        0.0
    }

    /// The cylinder pressure the train brake alone asks for, bar, which the electrodynamic brake follows (`GetEDBCP`).
    fn electrodynamic_pressure(&self) -> f64 {
        0.0
    }

    /// The pressure in the control reservoir, bar, or in the auxiliary one of a valve without it (`GetCRP`).
    fn control_pressure(&self) -> f64 {
        self.base().auxiliary_pressure()
    }

    /// Whether the valve has a control reservoir, which braking leaves charged.
    fn has_control_reservoir(&self) -> bool {
        false
    }

    /// The share of the full cylinder pressure for a share of the full service drop of the pipe. Only for foreseeing the
    /// force (`GetBrakeRatio`).
    fn brake_ratio(&self, drop: f64) -> f64 {
        drop
    }

    /// The share of the full cylinder pressure at a speed, km/h, of a vehicle set to R which is slowing down. Only for
    /// foreseeing the force (`GetRapidRatio`).
    fn rapid_ratio(&self, speed: f64) -> f64 {
        if speed < 40.0 { 0.5 } else { 1.0 }
    }

    /// Sets the electropneumatic brake: over zero applies, under zero releases (`SetEPS`).
    fn set_ep(&mut self, _intensity: f64) {}

    /// Sets the ratio of the rapid step (`SetRM`).
    fn set_rapid_ratio(&mut self, _ratio: f64) {}

    /// Sets the speeds the rapid step comes in over and goes out under, km/h (`SetRapidSpeeds`).
    fn set_rapid_speeds(&mut self, _on: f64, _off: f64) {}

    /// Sets the masses and the pressure of the load weighing (`SetLP`).
    fn set_load_weighing(&mut self, _tare_mass: f64, _load_mass: f64, _tare_pressure: f64) {}

    /// Weighs the vehicle (`PLC`). A definition without masses has pressures in their place.
    fn weigh(&mut self, _mass: f64) {}

    /// Sets the pressure of the independent brake, bar (`SetLBP`). The vehicle does so every step, but not for the models
    /// `EP1` and `EP2`, nor for a `W` or a `K` without an independent brake.
    fn set_local_pressure(&mut self, _pressure: f64) {}

    /// Tells how much the electrodynamic brake works, 0 to 1, for which the air brake lets go (`SetED`).
    fn set_electrodynamic(&mut self, _state: f64) {}

    /// Lets all the air out but for that in the cylinders (`ForceEmptiness`).
    fn empty(&mut self) {
        let base = self.base_mut();
        base.chamber.fill(0.0);
        base.auxiliary.fill(0.0);
        base.chamber.act();
        base.auxiliary.act();
    }

    /// Loses a little air, `amount` litres for every bar (`ForceLeak`).
    fn leak(&mut self, amount: f64) {
        let base = self.base_mut();
        base.auxiliary.flow(-amount * base.auxiliary.pressure());
        base.chamber.flow(-amount * base.chamber.pressure() * 0.01); // so small that it would be empty at once
        base.auxiliary.act();
        base.chamber.act();
    }
}

/// A distributor which does nothing (`TBrake` itself): what the original gives a vehicle with a valve it knows no model
/// of. The air stays where it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlainDistributor {
    /// All there is of it.
    pub base: DistributorBase,
}

impl PlainDistributor {
    /// A valve of this definition.
    pub fn new(config: &DistributorConfig) -> Self {
        Self {
            base: DistributorBase::new(config),
        }
    }
}

impl Distributor for PlainDistributor {
    fn base(&self) -> &DistributorBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut DistributorBase {
        &mut self.base
    }

    fn step(&mut self, _input: &DistributorInput) -> f64 {
        self.base.chamber.act();
        self.base.cylinder.act();
        self.base.auxiliary.act();
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valve() -> PlainDistributor {
        PlainDistributor::new(&DistributorConfig {
            max_pressure: 3.8,
            cylinder_radius: 0.2032,
            cylinder_stroke: 0.14,
            auxiliary_volume: 100.0,
            cylinder_count: 2,
            delays: BrakeDelays::G | BrakeDelays::P,
            friction: FrictionPair::P10Bgu,
        })
    }

    #[test]
    #[allow(clippy::excessive_precision)]
    fn sizes_and_forces_of_the_original() {
        // printed by the C++ for the same valve
        let mut valve = valve();
        let base = valve.base_mut();
        assert_eq!(base.piston_area, 0.25943422929791882);
        assert_eq!(base.cylinder_size, 2.2058457388373336);
        assert_eq!(base.auxiliary_size, 1.28);
        assert_eq!(base.cylinder.air.capacity(), 36.320792101708641);
        base.cylinder.fill(2.0);
        base.auxiliary.fill(5.0);
        base.chamber.fill(4.8);
        assert_eq!(base.cylinder_pressure(), 1.0);
        assert_eq!(base.piston_force(), 25.943422929791883);
        assert!((base.friction_coefficient(60.0, 20.0) - 0.13681318151213356).abs() < 1e-15);
        base.weather_factor = 0.7;
        assert!((base.friction_coefficient(60.0, 20.0) - 0.095769227058493486).abs() < 1e-15);
        valve.leak(0.01);
        assert_eq!(valve.base().auxiliary_pressure(), 4.9995000000000003);
        assert_eq!(valve.base().chamber_pressure(), 4.7980799999999997);
        assert_eq!(valve.control_pressure(), 4.9995000000000003);
    }

    #[test]
    fn delays() {
        let mut valve = valve();
        let base = valve.base_mut();
        assert_eq!(base.delay, BrakeDelays::P);
        assert!(!base.set_delay(BrakeDelays::P));
        assert!(!base.set_delay(BrakeDelays::R));
        assert!(base.set_delay(BrakeDelays::G));
        assert!(base.set_delay(BrakeDelays::NONE)); // as in the original
        valve.init(&InitialState {
            delay: BrakeDelays::G,
            ..InitialState::default()
        });
        assert_eq!(valve.base().delay, BrakeDelays::G);
    }

    #[test]
    fn releaser_anti_slip_and_sounds() {
        let mut valve = valve();
        let base = valve.base_mut();
        base.status = BrakeStatus::HOLD;
        base.set_releaser(true);
        base.set_anti_slip(true, false);
        assert_eq!(base.status.bits(), 1 | 8 | 32);
        assert!(base.releaser());
        base.set_releaser(false);
        base.set_anti_slip(false, true);
        assert_eq!(base.status.bits(), 1 | 64);
        base.sounds.insert(DistributorSounds::ACCELERATOR);
        assert_eq!(base.take_sounds(), DistributorSounds::ACCELERATOR);
        assert!(base.take_sounds().is_empty());
    }

    #[test]
    fn a_step_only_takes_the_flows_over() {
        let mut valve = valve();
        valve.base.auxiliary.fill(5.0);
        valve.base.auxiliary.flow(-100.0);
        assert_eq!(
            valve.step(&DistributorInput {
                pipe: 3.5,
                dt: 0.01,
                speed: 20.0
            }),
            0.0
        );
        assert_eq!(valve.base.auxiliary_pressure(), 4.0);
        assert_eq!(valve.main_pipe_flow(8.0, 0.01), 0.0);
        valve.base.cylinder.fill(3.0);
        valve.empty();
        assert_eq!(
            (valve.base.auxiliary_pressure(), valve.base.cylinder_pressure()),
            (0.0, 2.0)
        );
    }

    #[test]
    fn foreseeing() {
        let valve = valve();
        assert_eq!(
            (
                valve.rapid_ratio(39.9),
                valve.rapid_ratio(40.0),
                valve.brake_ratio(0.3)
            ),
            (0.5, 1.0, 0.3)
        );
        assert!(!valve.has_control_reservoir());
    }
}
