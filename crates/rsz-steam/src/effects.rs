// SPDX-License-Identifier: MPL-2.0
//! What is heard and seen of a steam locomotive, for the sounds and the smoke. The C++ has nothing of the kind: everything
//! here is taken from the figures the model works out anyway.

use std::f64::consts::{FRAC_PI_4, TAU};

use crate::boiler::{BLOWER_STEAM_VOLUME, BoilerOutput};
use crate::engine::{Beats, EngineOutput};
use crate::fire::{AIR_GAS_CONSTANT, Combustion};
use crate::parameters::{Ambient, DraughtParameters};
use crate::properties::{BAR, KELVIN};

/// The sounds and the smoke of a step. Flows in kg/s of steam, as averages over the step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effects {
    /// The beats of the exhaust: how many came in the step, when the last did and how sharp it was.
    pub beats: Beats,
    /// How many beats a second the wheels give at their speed, whether steam is used or not.
    pub beat_rate: f64,
    /// Out of the blast pipe.
    pub exhaust_flow: f64,
    /// m/s, out of the blast pipe.
    pub exhaust_velocity: f64,
    /// Into the chimney from the blower.
    pub blower_flow: f64,
    /// Out of the safety valves.
    pub safety_valve_flow: f64,
    /// Out of the cylinder cocks and relief valves.
    pub cocks_flow: f64,
    /// Into the steam chests through the snifting valve, drifting.
    pub snifting_flow: f64,
    /// Into the air pump.
    pub air_pump_flow: f64,
    /// Into the generator.
    pub generator_flow: f64,
    /// Of water through the injectors.
    pub injector_flow: f64,
    /// Out of the chimney with the gases, of the engine and the blower.
    pub chimney_steam: f64,
    /// Of the gases of the fire out of the chimney.
    pub chimney_gas: f64,
    /// m/s of the steam and the gases at the top of the chimney.
    pub chimney_velocity: f64,
    /// Of the gases in the smokebox, degrees Celsius.
    pub smoke_temperature: f64,
    /// How black the smoke is, 0..1: how little air there is over the need of the coal. A deep bed makes it, the firehole
    /// door ajar clears it.
    pub smoke_darkness: f64,
    /// kg/s of coal thrown out unburnt: the sparks and the cinders.
    pub cinders: f64,
    /// kg/s of fresh coal thrown on the fire: a puff of smoke follows every shovel.
    pub coal_shovelled: f64,
    /// Of the gases in the firebox, degrees Celsius, for the glow of the fire on the steam and in the cab.
    pub fire_temperature: f64,
    /// How far the firehole door is open, 0..1.
    pub firehole_door: f64,
}

/// What of the controls is heard and seen.
pub(crate) struct Working {
    pub omega: f64,
    pub air_pump_flow: f64,
    pub generator_flow: f64,
    pub injector_flow: f64,
    /// Of the exhaust steam, what the injector left.
    pub nozzle_flow: f64,
    pub firehole_door: f64,
    /// kg/s that reached the grate.
    pub firing: f64,
}

/// See [`Effects::smoke_darkness`]. The limit is a judgement: hand-fired coal burns clean with some 40% of air over its
/// need.
fn smoke_darkness(fire: &Combustion) -> f64 {
    const CLEAN: f64 = 1.4;
    if fire.burnt <= 0.0 {
        return 0.0;
    }
    // the air by the need of all the coal leaving the bed, burnt or thrown out
    let air = fire.excess_air * (1.0 - fire.unburnt_loss);
    ((CLEAN - air) / (CLEAN - 1.0)).clamp(0.0, 1.0)
}

impl Effects {
    pub(crate) fn new(
        engine: &EngineOutput,
        boiler: &BoilerOutput,
        working: &Working,
        draught: &DraughtParameters,
        ambient: &Ambient,
    ) -> Self {
        /// Two cylinders, a beat an end.
        const BEATS: f64 = 4.0;
        let fire = &boiler.fire;
        // the volumes as the ejector of the boiler takes them
        let volume_flow = working.nozzle_flow * engine.exhaust_volume
            + boiler.blower_flow * BLOWER_STEAM_VOLUME
            + fire.gas_flow * AIR_GAS_CONSTANT * fire.smokebox_temperature / ambient.pressure;
        let top = FRAC_PI_4 * draught.chimney_top * draught.chimney_top;
        Self {
            beats: engine.beats,
            beat_rate: BEATS * working.omega.abs() / TAU,
            exhaust_flow: engine.nozzle_flow,
            exhaust_velocity: engine.nozzle_velocity,
            blower_flow: boiler.blower_flow,
            safety_valve_flow: boiler.safety_valve_flow,
            cocks_flow: engine.cocks_flow,
            snifting_flow: engine.snifting_flow,
            air_pump_flow: working.air_pump_flow,
            generator_flow: working.generator_flow,
            injector_flow: working.injector_flow,
            chimney_steam: working.nozzle_flow + boiler.blower_flow,
            chimney_gas: fire.gas_flow,
            chimney_velocity: volume_flow / top,
            smoke_temperature: fire.smokebox_temperature - KELVIN,
            smoke_darkness: smoke_darkness(fire),
            cinders: fire.burnt - fire.consumed,
            coal_shovelled: working.firing,
            fire_temperature: fire.firebox_exit_temperature - KELVIN,
            firehole_door: working.firehole_door,
        }
    }

    /// How sharp the last beat of the step was, bar over the pressure in the exhaust; nothing without one.
    pub fn beat_pressure_bar(&self) -> f64 {
        self.beats.pressure / BAR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_less_air_the_blacker_the_smoke() {
        let smoke = |excess_air: f64, burnt: f64| {
            smoke_darkness(&Combustion {
                excess_air,
                burnt,
                ..Combustion::default()
            })
        };
        assert_eq!(smoke(2.0, 0.3), 0.0);
        assert!((smoke(1.2, 0.3) - 0.5).abs() < 1.0e-9);
        assert_eq!(smoke(0.9, 0.3), 1.0);
        assert_eq!(smoke(0.0, 0.0), 0.0);
    }
}
