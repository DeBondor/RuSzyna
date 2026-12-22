// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselcooling.cpp
//! The cooling of a diesel engine by its heat balance, as the ST44 (M62) has it (E. Domański, Z. Ożóg, "Lokomotywy spalinowe
//! serii ST44", WKiŁ 1984, ch. 3).
//!
//! Two open water circuits, that of the engine with its radiator and that of the oil, whose water cools the oil in a heat
//! exchanger and itself in the other radiator; one fan for both, driven from the engine through a hydraulic coupling the
//! thermostats fill: the fan runs from the opening of the shutters to its full speed, its power with the cube of its speed.
//! The radiators by eps-NTU in cross flow, the exchanger in counter flow.
//!
//! ```text
//! Cs dTs/dt = Qw - Qrad,s        Co dTo/dt = Qo - Qx        Cc dTc/dt = Qx - Qrad,c
//! ```

use crate::num::{clamp, max, min};
use rsz_core::math;
use serde::{Deserialize, Serialize};

/// J/(kg K).
const WATER_HEAT: f64 = 4190.0;
/// J/(kg K).
const OIL_HEAT: f64 = 2000.0;
/// Of a cubic metre, J/(m3 K).
const AIR_HEAT: f64 = 1.15 * 1005.0;

/// The cooling of an engine as built, section `Cooling:` of the vehicle definition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoolingConfig {
    /// The share of the heat of the fuel not turned into work that goes into the water.
    pub water_share: f64,
    /// And into the oil.
    pub oil_share: f64,
    /// The lower heating value of the fuel, J/kg.
    pub fuel_heat: f64,
    /// The heat capacity of the circuit of the engine with the metal of the engine, J/K.
    pub engine_capacity: f64,
    /// Of the oil, J/K.
    pub oil_capacity: f64,
    /// Of the water circuit of the oil, J/K.
    pub oil_water_capacity: f64,
    /// The radiator of the engine, W/K.
    pub engine_radiator: f64,
    /// The one of the oil, W/K.
    pub oil_radiator: f64,
    /// Between the oil and its water, W/K.
    pub exchanger: f64,
    /// The water of a circuit at the rated revolutions, kg/s.
    pub water_flow: f64,
    /// The oil, kg/s.
    pub oil_flow: f64,
    /// The air of the fan, m3/s.
    pub fan_flow: f64,
    /// The air through the radiators with the fan standing, m3/s.
    pub natural_flow: f64,
    /// More with the speed of the vehicle, m3/s per m/s.
    pub ram_flow: f64,
    /// The speed of the fan at the rated revolutions of the engine, rpm.
    pub fan_rpm: f64,
    /// Its power there, kW.
    pub fan_power: f64,
    /// The time its coupling fills in, s.
    pub fan_time: f64,
    pub rated_rpm: f64,
    /// The water opens its shutters at, degrees C.
    pub water_shutter_temperature: f64,
    /// It runs the fan full at, degrees C.
    pub water_fan_full_temperature: f64,
    /// The oil opens its shutters at, degrees C.
    pub oil_shutter_temperature: f64,
    /// It runs the fan full at, degrees C.
    pub oil_fan_full_temperature: f64,
    /// The shutters close that much under it, degrees C.
    pub shutter_hysteresis: f64,
    /// The loss of the engine to the air of the engine room, W/K.
    pub engine_loss: f64,
    /// Of the oil, W/K.
    pub oil_loss: f64,
    /// The water heater, run with the water pump; it warms the block of the engine standing, with the water and the oil in it
    /// alike, kW.
    pub heater_power: f64,
}

impl Default for CoolingConfig {
    fn default() -> Self {
        Self {
            water_share: 0.25,
            oil_share: 0.14,
            fuel_heat: 42.7e6,
            engine_capacity: 4.49e6,
            oil_capacity: 2.20e6,
            oil_water_capacity: 1.59e6,
            engine_radiator: 30.0e3,
            oil_radiator: 40.0e3,
            exchanger: 60.0e3,
            water_flow: 20.8,
            oil_flow: 13.6,
            fan_flow: 40.0,
            natural_flow: 1.5,
            ram_flow: 0.3,
            fan_rpm: 1395.0,
            fan_power: 64.4,
            fan_time: 4.0,
            rated_rpm: 750.0,
            water_shutter_temperature: 75.0,
            water_fan_full_temperature: 85.0,
            oil_shutter_temperature: 65.0,
            oil_fan_full_temperature: 70.0,
            shutter_hysteresis: 5.0,
            engine_loss: 150.0,
            oil_loss: 50.0,
            heater_power: 30.0,
        }
    }
}

impl CoolingConfig {
    /// What the coupling of the fan takes from the shaft at the speed of the fan \[rpm\], W.
    pub fn coupling_power(&self, fan_rpm: f64) -> f64 {
        if self.fan_rpm > 0.0 {
            // the coupling slips 5 %
            1000.0 * self.fan_power * math::pow(fan_rpm / self.fan_rpm, 3.0) / 0.95
        } else {
            0.0
        }
    }
}

/// Who works the shutters and the fan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CoolingControl {
    /// The thermostats.
    #[default]
    Automatic,
    /// The switches of the desk.
    Manual {
        water_shutters: bool,
        oil_shutters: bool,
        fan: bool,
    },
}

/// What a step goes by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoolingInput {
    /// The fuel the engine burns, kg/s.
    pub fuel: f64,
    /// The power the engine gives its shaft, W.
    pub shaft_power: f64,
    pub engine_rpm: f64,
    /// degrees C.
    pub ambient: f64,
    /// Of the vehicle, m/s.
    pub speed: f64,
    pub control: CoolingControl,
    /// The cylinders of the shutters and of the coupling have their air: without it the shutters fall shut and the coupling
    /// empties.
    pub air: bool,
    /// The water heater working, the water pump with it.
    pub heater: bool,
    /// s.
    pub dt: f64,
}

impl Default for CoolingInput {
    fn default() -> Self {
        Self {
            fuel: 0.0,
            shaft_power: 0.0,
            engine_rpm: 0.0,
            ambient: 20.0,
            speed: 0.0,
            control: CoolingControl::Automatic,
            air: true,
            heater: false,
            dt: 0.0,
        }
    }
}

/// The temperatures, the fan and the shutters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DieselCooling {
    /// The water of the engine, degrees C.
    pub engine_water: f64,
    /// degrees C.
    pub oil: f64,
    /// The water which cools the oil, degrees C.
    pub oil_water: f64,
    pub fan_rpm: f64,
    pub engine_shutters: bool,
    pub oil_shutters: bool,
}

impl Default for DieselCooling {
    fn default() -> Self {
        Self::at(20.0)
    }
}

/// The effectiveness of a cross flow exchanger, both fluids unmixed.
fn cross_flow(ntu: f64, ratio: f64) -> f64 {
    if ntu <= 0.0 {
        return 0.0;
    }
    1.0 - math::exp(
        math::pow(ntu, 0.22) / max(ratio, 1e-6) * (math::exp(-ratio * math::pow(ntu, 0.78)) - 1.0),
    )
}

/// The effectiveness of a counter flow exchanger.
fn counter_flow(ntu: f64, ratio: f64) -> f64 {
    if ratio >= 0.999 {
        return ntu / (1.0 + ntu);
    }
    let e = math::exp(-ntu * (1.0 - ratio));
    (1.0 - e) / (1.0 - ratio * e)
}

/// The heat a radiator gives the air \[W\]: its conductance and the air through it as the shutters are, the water by its pump,
/// from the water at the temperature.
fn radiator_heat(
    conductance: f64,
    water: f64,
    open: bool,
    air_capacity: f64,
    water_capacity: f64,
    ambient: f64,
) -> f64 {
    let air_side = air_capacity * if open { 1.0 } else { 0.08 };
    let least = min(air_side, water_capacity);
    if least <= 0.0 || conductance <= 0.0 {
        // no air through it (the fan stopped, no natural flow, the vehicle standing) or no radiator: it gives no heat
        return 0.0;
    }
    let most = max(air_side, water_capacity);
    cross_flow(conductance * if open { 1.0 } else { 0.15 } / least, least / most) * least * (water - ambient)
}

impl DieselCooling {
    /// All at the temperature \[degrees C\], the fan standing, the shutters shut.
    pub fn at(temperature: f64) -> Self {
        Self {
            engine_water: temperature,
            oil: temperature,
            oil_water: temperature,
            fan_rpm: 0.0,
            engine_shutters: false,
            oil_shutters: false,
        }
    }

    /// What the coupling of the fan takes from the shaft, W.
    pub fn fan_power(&self, config: &CoolingConfig) -> f64 {
        config.coupling_power(self.fan_rpm)
    }

    /// How full the coupling of the fan is, having worked the shutters.
    fn control(&mut self, c: &CoolingConfig, input: &CoolingInput) -> f64 {
        if !input.air {
            self.engine_shutters = false;
            self.oil_shutters = false;
            return 0.0;
        }
        match input.control {
            CoolingControl::Automatic => {
                // the shutters open at their temperature and close a hysteresis under it; the hydraulic coupling of the fan
                // fills between the opening of the shutters and the full temperatures
                self.engine_shutters = self.engine_water >= c.water_shutter_temperature
                    || (self.engine_shutters
                        && self.engine_water > c.water_shutter_temperature - c.shutter_hysteresis);
                self.oil_shutters = self.oil >= c.oil_shutter_temperature
                    || (self.oil_shutters && self.oil > c.oil_shutter_temperature - c.shutter_hysteresis);
                let water_fill = (self.engine_water - c.water_shutter_temperature)
                    / max(c.water_fan_full_temperature - c.water_shutter_temperature, 0.1);
                let oil_fill = (self.oil - c.oil_shutter_temperature)
                    / max(c.oil_fan_full_temperature - c.oil_shutter_temperature, 0.1);
                if self.engine_shutters || self.oil_shutters {
                    clamp(max(water_fill, oil_fill), 0.0, 1.0)
                } else {
                    0.0
                }
            }
            CoolingControl::Manual {
                water_shutters,
                oil_shutters,
                fan,
            } => {
                self.engine_shutters = water_shutters;
                self.oil_shutters = oil_shutters;
                if fan { 1.0 } else { 0.0 }
            }
        }
    }

    /// A step of the heat balance.
    pub fn update(&mut self, c: &CoolingConfig, input: &CoolingInput) {
        if input.dt <= 0.0 {
            return;
        }
        let fill = self.control(c, input);
        let speed_ratio = if c.rated_rpm > 0.0 {
            max(input.engine_rpm, 0.0) / c.rated_rpm
        } else {
            0.0
        };
        let target = fill * c.fan_rpm * speed_ratio;
        self.fan_rpm += (target - self.fan_rpm) * min(1.0, input.dt / max(c.fan_time, input.dt));
        // the air: half of it through each radiator; the water and the oil by the pumps driven from the engine
        let fan_air = if c.fan_rpm > 0.0 {
            c.fan_flow * self.fan_rpm / c.fan_rpm
        } else {
            0.0
        };
        let air = fan_air + c.natural_flow + c.ram_flow * input.speed.abs();
        let air_capacity = 0.5 * air * AIR_HEAT;
        let pumps = max(speed_ratio, 0.05);
        let water_capacity = c.water_flow * pumps * WATER_HEAT;
        let to_engine_radiator = radiator_heat(
            c.engine_radiator,
            self.engine_water,
            self.engine_shutters,
            air_capacity,
            water_capacity,
            input.ambient,
        ) + c.engine_loss * (self.engine_water - input.ambient);
        let to_oil_radiator = radiator_heat(
            c.oil_radiator,
            self.oil_water,
            self.oil_shutters,
            air_capacity,
            water_capacity,
            input.ambient,
        );
        let oil_capacity_flow = c.oil_flow * pumps * OIL_HEAT;
        let least = min(water_capacity, oil_capacity_flow);
        let most = max(water_capacity, oil_capacity_flow);
        let to_exchanger =
            counter_flow(c.exchanger / least, least / most) * least * (self.oil - self.oil_water);
        // the heat of the fuel the engine doesn't turn into work
        let lost = max(input.fuel * c.fuel_heat - max(input.shaft_power, 0.0), 0.0);
        // the heater warms the water and, through the block, the oil alike: each by its share of the heat capacity
        let heater = if input.heater {
            1000.0 * c.heater_power / (c.engine_capacity + c.oil_capacity)
        } else {
            0.0
        };
        self.engine_water +=
            ((c.water_share * lost - to_engine_radiator) / c.engine_capacity + heater) * input.dt;
        self.oil += ((c.oil_share * lost - to_exchanger - c.oil_loss * (self.oil - input.ambient))
            / c.oil_capacity
            + heater)
            * input.dt;
        self.oil_water += (to_exchanger - to_oil_radiator) / c.oil_water_capacity * input.dt;
    }
}

#[cfg(test)]
mod tests;
