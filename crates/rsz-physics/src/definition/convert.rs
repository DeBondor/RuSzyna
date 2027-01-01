// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/components/setup.cpp
//! Parts of a definition in the shapes of the standalone models.

use rsz_dynamics::adhesion::{AdhesionConfig, RailLaw, SpeedLaw};
use rsz_dynamics::diesel_cooling::CoolingConfig;
use rsz_dynamics::induction_motor::{
    BrakeLevels, Braking, Converter, InductionMotorConfig, SupplySystem, SwitchingRow, Traction, Winding,
};
use rsz_protection::{AtpConfig, ProtectionConfig, SecurityConfig};
use rsz_vehicle_def::fiz::{
    self, BrakeSystem, Cooling, FizDef, FrequencyPoint, Induction, PolachRail, Wheels,
};

fn rail(law: &PolachRail) -> RailLaw {
    RailLaw {
        mu0: law.mu0,
        k_a: law.adhesion_reduction,
        k_s: law.slip_reduction,
        a: law.infinite_slip_ratio,
        b: law.slip_velocity_decay,
    }
}

/// `Polach:` of a vehicle with `AdhesionModel=Polach`.
pub(super) fn adhesion(wheels: &Wheels) -> Option<AdhesionConfig> {
    let polach = &wheels.polach;
    let given = |value: f64| (value > 0.0).then_some(value);
    polach.enabled.then(|| AdhesionConfig {
        dry: rail(&polach.dry),
        wet: rail(&polach.wet),
        sand_mu0: polach.sand_mu0,
        coupler_height: polach.coupler_height,
        pivot_height: given(polach.pivot_height),
        pivot_base: given(polach.pivot_base),
        bogie_base: given(polach.bogie_base),
        speed: (polach.speed_b > 0.0 && polach.speed_c > 0.0).then_some(SpeedLaw {
            a: polach.speed_a,
            b: polach.speed_b,
            c: polach.speed_c,
        }),
        ..AdhesionConfig::default()
    })
}

/// The rows of the table up to its `Size` and the one behind, which the original reads past them: most definitions have one more
/// row than they say, and the last frequencies go by it.
fn switching(rows: &[FrequencyPoint], size: i32) -> Vec<SwitchingRow> {
    /// How many rows the original has room for (`TFFSchemeTable`).
    const ROOM: usize = 33;
    let size = usize::try_from(size).unwrap_or_default();
    if size == 0 {
        return Vec::new();
    }
    let row = |at| {
        rows.get(at)
            .map_or_else(SwitchingRow::default, |row: &FrequencyPoint| SwitchingRow {
                supply: row.speed,
                switching: row.frequency,
            })
    };
    (0..=size.min(ROOM - 1)).map(row).collect()
}

/// The induction motors and their converters.
pub(super) fn induction(induction: &Induction) -> InductionMotorConfig {
    let (motor, inverter) = (&induction.motor, &induction.inverter);
    InductionMotorConfig {
        winding: Winding {
            current_per_slip: motor.current_per_slip,
            max_slip_frequency: motor.max_slip,
            pole_pairs: motor.pole_pairs,
            volts_per_hertz: motor.volts_per_hertz,
            torque_per_current: motor.torque_per_current,
            field_current_ratio: motor.field_current_ratio,
        },
        converter: Converter {
            max_link_voltage: inverter.max_voltage,
            braking_link_voltage: inverter.max_braking_voltage,
            voltage_drop: inverter.voltage_drop,
            no_load_current: inverter.no_load_current,
            volts_per_hertz: inverter.volts_per_hertz,
            braking_volts_per_hertz: inverter.braking_volts_per_hertz,
        },
        traction: Traction {
            starting_force: induction.traction.starting_force,
            force_drop_per_speed: induction.traction.force_drop,
            max_power: induction.traction.max_power,
            max_current: induction.traction.max_current,
            ..Traction::default()
        },
        braking: Braking {
            max_force: induction.braking.max_force,
            max_power: induction.braking.max_power,
            off_speed: induction.braking.off_speed,
            full_speed: induction.braking.full_speed,
            cylinder_pressure_gain: induction.braking.cylinder_pressure_gain,
            max_ep_deceleration: induction.braking.max_ep_deceleration,
            resistor_max_power: induction.braking.resistor_max_power,
            recuperation_off: induction.braking.recuperation_off,
            recuperation_max_voltage: induction.braking.recuperation_max_voltage,
            losses: induction.braking.losses,
            levels: BrakeLevels {
                goods: induction.braking.levels.goods,
                passenger: induction.braking.levels.passenger,
                rapid: induction.braking.levels.rapid,
            },
            goes_on_with_inverters_out: induction.braking.goes_on_with_inverters_out,
            driver_limit: induction.braking.driver_limit,
            emergency_pressure: induction.braking.emergency_pressure,
        },
        max_power_table: induction.max_power.points().to_vec(),
        power_by_voltage: induction.power_by_voltage.points().to_vec(),
        braking_force_by_speed: induction.braking.force_by_speed.points().to_vec(),
        inverter_count: u32::try_from(inverter.count).unwrap_or_default(),
        log_force: induction.log_force,
        switching: switching(&induction.frequencies, induction.frequencies_size),
        braking_switching: switching(&induction.braking_frequencies, induction.braking_frequencies_size),
    }
}

/// The supply systems with the whole drive as it is on each: what the system gives over what `Power:` and `Engine:` do
/// (`SupplySystem::Apply`).
pub(super) fn supply_systems(induction: &Induction, base: &InductionMotorConfig) -> Vec<SupplySystem> {
    let system = |given: &fiz::SupplySystem| {
        let mut drive = base.clone();
        let InductionMotorConfig {
            converter,
            traction,
            braking,
            ..
        } = &mut drive;
        if let Some(power) = given.max_power {
            traction.max_power = power;
            traction.system_max_power = power;
        }
        for (target, value) in [
            (&mut traction.max_current, given.max_current),
            (&mut converter.no_load_current, given.no_load_current),
            (&mut converter.max_link_voltage, given.max_link_voltage),
            (&mut converter.braking_link_voltage, given.braking_link_voltage),
            (&mut braking.max_power, given.braking_power),
        ] {
            *target = value.unwrap_or(*target);
        }
        braking.resistor_max_power = given.resistor_power.or(braking.resistor_max_power);
        braking.recuperation_off = given.recuperation_off.unwrap_or(braking.recuperation_off);
        // RecupVMax of Engine: is of another voltage, but says that the resistors take over gradually: here up to MaxVoltage
        if given.recuperation_max_voltage > 0.0 {
            braking.recuperation_max_voltage = given.recuperation_max_voltage;
        } else if braking.recuperation_max_voltage > 0.0 {
            braking.recuperation_max_voltage = given.max_voltage;
        }
        if given.delta {
            drive.switch_to_delta();
        }
        SupplySystem {
            number: given.number,
            nominal_voltage: given.nominal_voltage,
            min_voltage: given.min_voltage,
            max_voltage: given.max_voltage,
            trip_voltage: fiz::trip_voltage(given.trip_voltage, given.max_voltage),
            current_reserve: given.current_reserve.unwrap_or(induction.line_current.reserve),
            drive,
        }
    };
    induction.supply_systems.iter().map(system).collect()
}

/// `Cooling:` of a vehicle with `CoolingModel=HeatBalance`.
pub(super) fn cooling(cooling: &Cooling) -> CoolingConfig {
    macro_rules! same {
        ($($field:ident)*) => { CoolingConfig { $($field: cooling.$field,)* } };
    }
    same!(water_share oil_share fuel_heat engine_capacity oil_capacity oil_water_capacity engine_radiator oil_radiator
        exchanger water_flow oil_flow fan_flow natural_flow ram_flow fan_rpm fan_power fan_time rated_rpm
        water_shutter_temperature water_fan_full_temperature oil_shutter_temperature oil_fan_full_temperature
        shutter_hysteresis engine_loss oil_loss heater_power)
}

/// `Security:` of the vehicle. The definition has put the magnet in the middle of a vehicle which doesn't tell its place.
pub(super) fn protection(fiz: &FizDef) -> ProtectionConfig {
    let security = &fiz.control.security;
    ProtectionConfig {
        security: SecurityConfig {
            vigilance: security.vigilance || security.passive,
            passive: security.passive,
            cab_signal: security.cab_signal,
            sifa: security.sifa,
            separate_acknowledge: security.separate_acknowledge,
            radio_stop: security.radio_stop,
            aware_delay: security.aware_delay,
            aware_min_speed: security.aware_min_speed,
            sound_signal_delay: security.sound_delay,
            emergency_brake_delay: security.emergency_brake_delay,
            max_hold_time: security.max_hold_time,
            cab_dependent: security.cab_dependent,
            off_in_shunt_mode: security.off_in_shunt_mode,
            stand_aware_delay: security.stand_delay,
            stand_max_speed: security.stand_max_speed,
            magnet_location: security.magnet_location,
        },
        atp: AtpConfig {
            shp: security.cab_signal,
            etcs_level1: security.etcs_level1,
            etcs_level2: security.etcs_level2,
            antenna_location: security.magnet_location,
            traction_cut_off: security.etcs_traction_cut_off,
            etcs_train_interface: security.etcs_train_interface,
            max_speed: fiz.body.max_speed,
        },
        train_brake: fiz.brakes.system != BrakeSystem::Individual && fiz.brakes.handle_positions > 0,
    }
}

#[cfg(test)]
mod tests {
    use rsz_vehicle_def::fiz::{EngineKind, FrequencyPoint};

    use crate::definition::VehicleDefinition;
    use crate::rig::wagon;

    #[test]
    fn a_table_of_frequencies_has_the_row_behind_its_size() {
        let point = |speed, frequency| FrequencyPoint { speed, frequency };
        let table = [
            point(0.0, 300.0),
            point(10.0, 500.0),
            point(20.0, 900.0),
            point(30.0, 1.0),
        ];
        let given = |size| -> Vec<(f64, f64)> {
            let rows = super::switching(&table, size);
            rows.iter().map(|row| (row.supply, row.switching)).collect()
        };
        assert_eq!(given(2), [(0.0, 300.0), (10.0, 500.0), (20.0, 900.0)]);
        assert_eq!(given(4).last(), Some(&(0.0, 0.0)));
        assert!(given(0).is_empty() && given(-3).is_empty());
        assert_eq!(given(i32::MAX).len(), 33);
    }

    #[test]
    fn the_models_get_the_numbers_of_the_definition() {
        let mut fiz = wagon();
        fiz.engine.kind = EngineKind::ElectricInductionMotor;
        fiz.induction.inverter.count = 4;
        fiz.induction.motor.pole_pairs = 2.0;
        fiz.wheels.polach.enabled = true;
        fiz.wheels.polach.pivot_base = 10.5;
        fiz.diesel_electric.cooling.enabled = true;
        fiz.diesel_electric.cooling.fan_time = 6.0;
        fiz.control.security.cab_signal = true;
        fiz.control.security.magnet_location = 6.5;
        let definition = VehicleDefinition::new("test", fiz).unwrap();
        let induction = definition.induction.as_ref().unwrap();
        assert_eq!((induction.inverter_count, induction.winding.pole_pairs), (4, 2.0));
        let adhesion = definition.adhesion.unwrap();
        assert_eq!(
            (adhesion.pivot_base, adhesion.bogie_base, adhesion.speed),
            (Some(10.5), None, None)
        );
        assert_eq!(definition.cooling.unwrap().fan_time, 6.0);
        assert!(definition.protection.atp.shp && !definition.protection.train_brake);
        assert_eq!(definition.protection.atp.antenna_location, 6.5);
    }

    #[test]
    fn a_vehicle_without_them_has_none() {
        let definition = VehicleDefinition::new("wagon", wagon()).unwrap();
        assert!(
            definition.induction.is_none() && definition.cooling.is_none() && definition.adhesion.is_none()
        );
    }
}
