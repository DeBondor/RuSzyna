// SPDX-License-Identifier: MPL-2.0
//! The port against the C++ it comes from: `data/cpp_figures.txt` is what `cpp/figures.cpp` prints, built against
//! `physics/steam/` of MaSzyna (commit 60bdf66ce49793b4746af82fcad9eab832538dce), and the same is worked out here.

use std::collections::VecDeque;
use std::sync::Arc;

use rsz_steam::*;

/// How far a figure may be from the one of the C++, relative to it. The arithmetic is the same to the bit; what is left is
/// the rounding of `pow`, `exp` and the like, which are other libraries.
const CLOSE: f64 = 1.0e-9;
/// The same for a run of the whole locomotive, relative to the greatest value of the figure in the run. At a standstill the
/// steam left in the exhaust passages trembles about the pressure of the smokebox, a flow going with the root of next to no
/// difference, and the tremble follows the last bit: two builds of the C++ part as much.
const CLOSE_IN_A_RUN: f64 = 1.0e-4;

/// The figures of the C++, line by line.
struct Reference {
    group: &'static str,
    lines: VecDeque<Vec<f64>>,
    /// The greatest of each figure, for comparing by them.
    greatest: Option<Vec<f64>>,
    tolerance: f64,
    compared: usize,
    worst: f64,
}

impl Reference {
    fn new(group: &'static str) -> Self {
        let lines: VecDeque<Vec<f64>> = include_str!("data/cpp_figures.txt")
            .lines()
            .filter_map(|line| line.strip_prefix(group)?.strip_prefix(' '))
            .map(|line| line.split(' ').map(|value| value.parse().unwrap()).collect())
            .collect();
        assert!(!lines.is_empty(), "no figures of {group}");
        Self {
            group,
            lines,
            greatest: None,
            tolerance: CLOSE,
            compared: 0,
            worst: 0.0,
        }
    }

    fn of_a_run(group: &'static str) -> Self {
        let mut reference = Self::new(group);
        let mut greatest = vec![0.0_f64; reference.lines[0].len()];
        for line in &reference.lines {
            for (most, value) in greatest.iter_mut().zip(line) {
                *most = most.max(value.abs());
            }
        }
        reference.greatest = Some(greatest);
        reference.tolerance = CLOSE_IN_A_RUN;
        reference
    }

    fn check(&mut self, values: &[f64]) {
        let line = self.lines.pop_front().expect("more figures than the C++ gave");
        assert_eq!(line.len(), values.len(), "{}", self.group);
        for (place, (&value, &reference)) in values.iter().zip(&line).enumerate() {
            self.compared += 1;
            if value == reference {
                continue;
            }
            if reference.is_nan() {
                // off the tables, where the port holds to the edge of them
                assert!(value.is_finite(), "{} {place}: {value}", self.group);
                continue;
            }
            let scale = self
                .greatest
                .as_ref()
                .map_or(reference.abs(), |greatest| greatest[place]);
            let error = (value - reference).abs() / scale;
            assert!(
                error < self.tolerance,
                "{} {place}: {value} is not {reference}, the whole line is {line:?}",
                self.group
            );
            self.worst = self.worst.max(error);
        }
    }

    fn finish(self) {
        assert!(self.lines.is_empty(), "the C++ gave more figures");
        println!(
            "{}: {} figures, the worst {:.1e} off",
            self.group, self.compared, self.worst
        );
    }
}

fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}

#[test]
fn steam_properties() {
    let tables = SteamTables::new();
    let mut reference = Reference::new("saturation");
    for pressure in [
        0.1e5, 0.2e5, 0.65e5, 1.01325e5, 3.3e5, 10.0e5, 15.72325e5, 24.9e5, 30.0e5,
    ] {
        let s = tables.saturation(pressure);
        reference.check(&[
            pressure,
            s.temperature,
            s.liquid_volume,
            s.vapour_volume,
            s.liquid_energy,
            s.vapour_energy,
            s.liquid_enthalpy,
            s.vapour_enthalpy,
            s.liquid_entropy,
            s.vapour_entropy,
        ]);
    }
    reference.finish();

    let mut reference = Reference::new("saturation_pressure");
    for temperature in [300.0, 340.0, 372.756, 453.03, 490.0, 600.0] {
        reference.check(&[temperature, tables.saturation_pressure(temperature)]);
    }
    reference.finish();

    let mut reference = Reference::new("superheated");
    for pressure in [0.5e5, 1.3e5, 9.0e5, 14.0e5] {
        for temperature in [350.0, 480.0, 611.0, 900.0] {
            let s = tables.superheated_steam(pressure, temperature);
            reference.check(&[
                pressure,
                temperature,
                s.volume,
                s.enthalpy,
                s.entropy,
                s.heat_capacity,
                s.energy,
            ]);
        }
    }
    reference.finish();

    let mut reference = Reference::new("orifice");
    for dryness in [0.7, 0.95, 1.0] {
        for downstream in [1.0e5, 6.0e5, 9.5e5, 11.0e5] {
            let flow = orifice_flow(
                Orifice {
                    area: 0.01,
                    discharge: 0.8,
                },
                Upstream {
                    pressure: 10.0e5,
                    volume: 0.2,
                    dryness,
                },
                downstream,
            );
            reference.check(&[dryness, downstream, flow]);
        }
    }
    reference.finish();
}

#[test]
fn equilibrium_states() {
    let tables = SteamTables::new();
    let mut reference = Reference::new("state");
    for energy in [0.4e6, 1.5e6, 2.5e6, 2.6e6, 2.9e6, 3.4e6] {
        for volume in [0.0011, 0.05, 0.14, 0.4, 1.7, 9.0] {
            for guess in [None, Some(5.0e5)] {
                let f = tables.state_from_energy_and_volume(energy, volume, guess);
                reference.check(&[
                    energy,
                    volume,
                    guess.unwrap_or(0.0),
                    f.pressure,
                    f.temperature,
                    f.dryness,
                    f.enthalpy,
                ]);
            }
        }
    }
    reference.finish();
}

#[test]
fn valve_gear() {
    let data = Parameters::default();
    let gear = ValveGear::new(&data.valve_gear, &data.cylinders);
    let middle = mid_gear(&gear);
    let mut reference = Reference::new("mid_gear");
    reference.check(&[
        middle,
        weighshaft_angle(&data.valve_gear, middle, 0.4),
        weighshaft_angle(&data.valve_gear, middle, -0.7),
        reverser_position(&data.valve_gear, middle, -0.2),
    ]);
    reference.finish();

    let mut reference = Reference::new("timing");
    for weighshaft in [-0.45, -0.2, -0.09, 0.1, 0.38] {
        let e = valve_timing(&gear, weighshaft, TIMING_STEPS);
        let mut values = vec![
            weighshaft,
            flag(e.forward),
            e.die_block_mean,
            e.die_block_max,
            e.die_block_slip,
            e.valve_travel_forward,
            e.valve_travel_back,
        ];
        for event in [e.cutoff, e.release, e.compression, e.admission] {
            values.extend(event.map(|at| at.expect("every event comes")));
        }
        values.extend(e.admission_opening);
        values.extend(e.exhaust_opening);
        reference.check(&values);
    }
    reference.finish();

    let mut reference = Reference::new("position");
    for crank in [0.0, 1.0, 2.5, 4.0, 6.0, -1.0, 9.0] {
        let p = gear.follow(&mut GearSolution::default(), crank, -0.2);
        let o = gear.openings(p.valve);
        reference.check(&[
            crank,
            p.valve,
            p.die_block,
            p.link,
            p.lever,
            p.crosshead,
            gear.piston(crank),
            gear.piston_rate(crank),
            o.front_admission,
            o.front_exhaust,
            o.back_admission,
            o.back_exhaust,
        ]);
    }
    reference.finish();
}

#[test]
fn setting_the_gear_for_a_cutoff() {
    let data = Parameters::default();
    let gear = ValveGear::new(&data.valve_gear, &data.cylinders);
    let mut reference = Reference::new("cutoff");
    reference.check(&[
        30.0,
        weighshaft_for_cutoff(&gear, 30.0, true),
        weighshaft_for_cutoff(&gear, 30.0, false),
    ]);
    reference.finish();
}

fn engine_figures(state: &EngineState, o: &EngineOutput) -> Vec<f64> {
    let mut values = vec![
        o.torque,
        o.friction_torque,
        o.rim_force,
        o.indicated_power,
        o.regulator_flow,
        o.cylinder_flow,
        o.nozzle_flow,
        o.nozzle_velocity,
        o.nozzle_enthalpy_flow,
        o.cocks_flow,
        o.superheater_heat,
        o.wall_heat,
        o.chest_pressure,
        o.chest_temperature,
        o.exhaust_pressure,
        o.exhaust_temperature,
        o.exhaust_dryness,
        o.exhaust_volume,
    ];
    values.extend(o.chamber_pressures);
    values.extend([
        o.crank,
        o.weighshaft,
        o.gears[0].die_block,
        state.chest.mass,
        state.chest.energy,
        state.exhaust.mass,
        state.exhaust.energy,
    ]);
    values.extend(state.wall_temperature);
    values.extend(state.block_temperature);
    values
}

#[test]
fn engine() {
    let tables = Arc::new(SteamTables::new());
    let data = Arc::new(Parameters::default());
    let mut reference = Reference::new("engine");
    for (omega, regulator, reverser, cylinder_cocks, smokebox_pressure) in [
        (0.0, 0.1, 1.0, true, 1.01e5),
        (6.0, 0.5, 0.8, false, 1.0e5),
        (-9.0, 1.0, -0.4, false, 1.0e5),
        (25.0, 1.0, 0.2, false, 0.98e5),
        (20.0, 0.0, 0.0, false, 1.01e5),
    ] {
        let mut engine = Engine::new(Arc::clone(&data), Arc::clone(&tables)).unwrap();
        engine.warm_up(480.0);
        engine.fill_chests(9.0e5, 600.0);
        let steam = tables.saturation(13.0e5);
        let input = EngineInput {
            regulator,
            reverser,
            cylinder_cocks,
            boiler_pressure: 13.0e5,
            steam_volume: steam.vapour_volume,
            steam_enthalpy: steam.vapour_enthalpy,
            superheater_temperature: 620.0,
            smokebox_pressure,
        };
        for step in 1..=100 {
            let output = engine.step(0.01, omega, &input);
            if step % 25 == 0 {
                reference.check(&engine_figures(&engine.state, &output));
            }
        }
    }
    reference.finish();
}

fn locomotive_figures(o: &LocomotiveOutput) -> Vec<f64> {
    let mut values = vec![
        o.rim_force,
        o.torque,
        o.friction_torque,
        o.indicated_power,
        o.rim_power,
        o.crank_angle,
        o.weighshaft_angle,
        o.gears[0].die_block,
        o.boiler_pressure,
        o.saturation_temperature,
        o.water_mass,
        o.water_volume,
        o.water_level,
        o.steam_dryness,
        o.regulator_flow,
        o.auxiliary_flow,
        o.safety_valve_flow,
        o.feed_flow,
        flag(o.safety_valves_open),
        flag(o.fusible_plug_melted),
        o.evaporation_power,
        o.lagging_loss,
        o.fuel_on_grate,
        o.fuel_layer,
        o.clinker,
        o.burn_rate,
        o.firing_rate,
        o.excess_air,
        o.unburnt_loss,
        o.fire_power,
        o.adiabatic_temperature,
        o.firebox_temperature,
        o.smokebox_temperature,
        o.air_flow,
        o.gas_flow,
        o.smokebox_vacuum,
        o.superheater_metal_temperature,
        o.chest_pressure,
        o.steam_temperature,
        o.exhaust_pressure,
        o.exhaust_temperature,
        o.exhaust_dryness,
        o.nozzle_flow,
        o.nozzle_velocity,
        o.cocks_flow,
        o.cylinder_wall_loss,
    ];
    values.extend(o.chamber_pressures);
    values.extend(o.wall_temperatures);
    values.extend([
        o.stores.water,
        o.stores.coal,
        o.stores.sand,
        o.locomotive_mass,
        o.tender_mass,
    ]);
    values
}

/// Standing under the blower, starting with the cocks open, notching up, drifting, reversing.
fn drive(time: f64) -> (Controls, Environment, f64) {
    let mut c = Controls {
        generator: true,
        ..Controls::default()
    };
    let mut relative_speed = 0.0;
    let omega;
    if time < 5.0 {
        c.blower = 0.6;
        c.firehole_door = 0.5;
        c.firing = 1.0;
        c.air_pump = 1.0;
        c.ashpan_dampers = 0.8;
        omega = 0.0;
    } else if time < 12.0 {
        c.regulator = 0.3;
        c.reverser = 1.0;
        c.cylinder_cocks = time < 8.0;
        c.sanding = true;
        omega = 0.4 * (time - 5.0);
    } else if time < 20.0 {
        c.regulator = 0.9;
        c.reverser = 0.35;
        c.exhaust_steam_injector = 0.7;
        c.live_steam_injector = 0.2;
        c.firing = 0.6;
        c.train_heating = 0.1;
        c.clinkering = 0.001;
        omega = 2.8 + 2.0 * (time - 12.0);
        relative_speed = omega * 0.925;
    } else if time < 26.0 {
        c.reverser = 0.6;
        c.live_steam_injector = 1.0;
        c.blowdown = 2.0;
        omega = 18.0 - (time - 20.0);
        relative_speed = omega * 0.925;
    } else {
        c.regulator = 0.2;
        c.reverser = -0.6;
        c.blower = 0.2;
        omega = -2.0;
    }
    (c, Environment { relative_speed }, omega)
}

#[test]
fn locomotive() {
    let mut engine = Locomotive::new(Arc::new(Parameters::default()), Arc::new(SteamTables::new())).unwrap();
    engine.boiler.set_state(13.0e5, 9.6);
    engine
        .set_ambient(Ambient {
            pressure: 0.98e5,
            temperature: 268.15,
        })
        .unwrap();
    let mut reference = Reference::of_a_run("locomotive");
    for step in 0..1500 {
        let (controls, environment, omega) = drive(0.02 * f64::from(step));
        let output = engine.step(0.02, omega, &controls, &environment);
        if step % 50 == 49 {
            reference.check(&locomotive_figures(&output));
        }
    }
    reference.finish();
}
