// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st44.cpp
use super::*;
use crate::num::testing::{approx, approx_eps};

#[test]
fn with_no_air_through_the_radiators_or_no_radiator_the_temperatures_stay_numbers() {
    for (natural_flow, engine_radiator) in [(0.0, 30000.0), (1.5, 0.0), (0.0, 0.0)] {
        let config = CoolingConfig {
            natural_flow,
            engine_radiator,
            ..CoolingConfig::default()
        };
        let mut cooling = DieselCooling::at(80.0);
        // the engine stopped, the fan standing, the vehicle standing: the air through the radiators only the natural one
        for _ in 0..1000 {
            cooling.update(
                &config,
                &CoolingInput {
                    dt: 0.01,
                    ..CoolingInput::default()
                },
            );
        }
        assert!(cooling.engine_water.is_finite() && cooling.oil.is_finite() && cooling.oil_water.is_finite());
        assert!(cooling.engine_water <= 80.0 && cooling.engine_water > 20.0);
    }
}

/// The engine at its rated power: 190 g/kWh of 1470 kW.
fn at_full_power() -> CoolingInput {
    CoolingInput {
        fuel: 1470.0 * 0.19 / 3600.0,
        shaft_power: 1470.0e3,
        engine_rpm: 750.0,
        speed: 15.0,
        dt: 1.0,
        ..CoolingInput::default()
    }
}

#[test]
fn the_thermostats_hold_the_temperatures_at_full_power() {
    let config = CoolingConfig::default();
    let mut cooling = DieselCooling::default();
    for _ in 0..7200 {
        cooling.update(&config, &at_full_power());
    }
    // both shutters open, the fan somewhere between standing and full, neither the water nor the oil past its limit
    assert!(cooling.engine_shutters && cooling.oil_shutters);
    assert!(cooling.fan_rpm > 0.0 && cooling.fan_rpm <= config.fan_rpm);
    assert!(cooling.engine_water < config.water_fan_full_temperature + 5.0);
    assert!(cooling.oil < config.oil_fan_full_temperature + 5.0);
    // steady: what goes in goes out
    let before = cooling;
    cooling.update(&config, &at_full_power());
    approx_eps(cooling.engine_water, before.engine_water, 1e-3);
    // without the air of its cylinders the shutters fall shut, the coupling empties and the water heats up
    for _ in 0..600 {
        cooling.update(
            &config,
            &CoolingInput {
                air: false,
                ..at_full_power()
            },
        );
    }
    assert!(!cooling.engine_shutters && !cooling.oil_shutters);
    assert!(cooling.fan_rpm < 1.0);
    assert!(cooling.engine_water > before.engine_water + 5.0);
}

#[test]
fn the_shutters_close_a_hysteresis_under_the_temperature_they_open_at() {
    let config = CoolingConfig::default();
    let step = CoolingInput {
        dt: 1e-6,
        ..CoolingInput::default()
    };
    let mut cooling = DieselCooling::at(75.0);
    cooling.update(&config, &step);
    assert!(cooling.engine_shutters && cooling.oil_shutters);
    cooling.engine_water = 71.0;
    cooling.oil = 59.0;
    cooling.update(&config, &step);
    assert!(cooling.engine_shutters && !cooling.oil_shutters);
    cooling.engine_water = 69.0;
    cooling.update(&config, &step);
    assert!(!cooling.engine_shutters);
    cooling.engine_water = 71.0;
    cooling.update(&config, &step);
    assert!(!cooling.engine_shutters);
}

#[test]
fn by_hand_the_fan_runs_as_switched_and_takes_its_power_with_the_cube_of_its_speed() {
    let config = CoolingConfig::default();
    let mut cooling = DieselCooling::at(40.0);
    let input = CoolingInput {
        control: CoolingControl::Manual {
            water_shutters: true,
            oil_shutters: false,
            fan: true,
        },
        engine_rpm: 750.0,
        dt: 0.1,
        ..CoolingInput::default()
    };
    for _ in 0..1000 {
        cooling.update(&config, &input);
    }
    assert!(cooling.engine_shutters && !cooling.oil_shutters);
    approx_eps(cooling.fan_rpm, 1395.0, 1e-6);
    approx_eps(cooling.fan_power(&config), 64.4e3 / 0.95, 1e-6);
    approx(config.coupling_power(697.5), 64.4e3 / 0.95 / 8.0);
    let no_fan = CoolingConfig {
        fan_rpm: 0.0,
        ..config
    };
    assert_eq!(no_fan.coupling_power(100.0), 0.0);
}

#[test]
fn the_heater_warms_the_water_and_the_oil_of_a_standing_engine() {
    let config = CoolingConfig::default();
    let mut cooling = DieselCooling::at(5.0);
    let input = CoolingInput {
        ambient: 5.0,
        heater: true,
        dt: 1.0,
        ..CoolingInput::default()
    };
    for _ in 0..3600 {
        cooling.update(&config, &input);
    }
    // 30 kW for an hour into 6.69 MJ/K at the most
    assert!(cooling.engine_water > 10.0 && cooling.engine_water < 5.0 + 108.0 / 6.69);
    assert!(cooling.oil > 8.0);
}
