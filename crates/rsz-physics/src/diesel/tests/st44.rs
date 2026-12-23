// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_st44.cpp
//! The ST44 (M62) of its book: E. Domański, Z. Ożóg, "Lokomotywy spalinowe serii ST44", WKiŁ 1984. Its starter, the
//! protections of its engine, its cooling and the load of its engine on the selective excitation. The definition is the one
//! the original proposes, read from its sources in `RSZ_CPP_DIR`; without them these tests have nothing to do.

use super::bench::{Bench, Fiz, WAGON, near};
use crate::commands::VehicleCommand;
use crate::settings::Settings;
use crate::types::{CoolingSwitchKind, Scope};

fn st44() -> Option<Fiz> {
    Fiz::proposed("st44_v2/st44.fiz.inc")
}

/// Prepared from a dark cab, the pressure of the oil built up, and the starter pressed.
fn cranked(fiz: &Fiz) -> Bench {
    let mut bench = Bench::new(fiz, 0.0);
    bench.prepare();
    bench.drive(15);
    bench.main_switch(true);
    bench
}

fn going(fiz: &Fiz, speed: f64) -> Bench {
    let mut bench = Bench::started(fiz, speed);
    bench.drive(20);
    bench
}

/// The controller up a notch a second to a position, the speed held.
fn notch_to(bench: &mut Bench, speed: f64, position: i32) {
    for _ in 0..60 {
        if bench.state().controllers.main >= position {
            break;
        }
        bench.notch(1);
        bench.hold(speed, 1.0);
    }
}

fn set_cooling(bench: &mut Bench, water: f64, oil: f64, oil_water: f64) {
    let cooling = bench.state_mut().diesel.cooling.as_mut().unwrap();
    cooling.engine_water = water;
    cooling.oil = oil;
    cooling.oil_water = oil_water;
}

/// The voltage and the current of the generator \[kW\].
fn generator(bench: &Bench) -> f64 {
    let traction = &bench.state().traction;
    traction.engine_voltage * traction.motor_current / 1000.0
}

fn starter_current(bench: &Bench) -> f64 {
    bench.state().diesel.guard.starter_current
}

#[test]
fn from_a_dark_cab_the_starter_turns_the_engine_it_fires_and_idles_at_400_rpm() {
    let Some(fiz) = st44() else { return };
    let mut bench = cranked(&fiz);
    let (mut peak, mut time) = (0.0, 0.0);
    // the current 5 to 8 s into the cranking, as long as it lasts: 400 to 800 A by the book
    let (mut cranked, mut least, mut most) = (None, f64::MAX, 0.0);
    while time < 40.0 && !(bench.state().diesel.governor.engaged && (bench.rpm() - 400.0).abs() < 15.0) {
        bench.hold_with(0.0, 0.1, |bench, _| {
            peak = f64::max(peak, starter_current(bench));
        });
        time += 0.1;
        let current = starter_current(&bench);
        if current > 0.0 {
            let since = time - *cranked.get_or_insert(time);
            if (5.0..=8.0).contains(&since) {
                least = f64::min(least, current);
                most = f64::max(most, current);
            }
        }
    }
    bench.drive(15);
    assert!(peak > 1500.0, "{peak}");
    assert!(least >= 400.0 && most > 0.0 && most <= 800.0, "{least} to {most}");
    // 12 to 15 s after the start is called for, by the book
    near(time, 12.3, 0.05);
    near(bench.rpm(), 400.0, 0.02);
}

#[test]
fn a_starter_which_cannot_turn_the_engine_gives_up_after_its_time() {
    let Some(fiz) = st44() else { return };
    // an engine seized against what the battery can give
    let mut bench = cranked(&fiz.set("Engine", "CrankingMoment", 20000));
    bench.hold(0.0, 5.0);
    assert!(bench.is_running());
    assert!(starter_current(&bench) > 1500.0);
    assert_eq!(bench.rpm(), 0.0);
    // it isn't kept from giving up in time by a saved game
    let guard = &bench.state().diesel.guard;
    assert!(guard.cranking_time > 3.0 && guard.cranking_time < 5.0, "{guard:?}");
    let limit = bench.definition().fiz.diesel_electric.guard.starter_time_limit;
    bench.hold(0.0, limit);
    assert!(!bench.is_running());
    assert_eq!(starter_current(&bench), 0.0);
    assert!(!bench.state().diesel.governor.engaged);
}

#[test]
fn a_run_down_battery_turns_the_engine_slower() {
    let Some(fiz) = st44() else { return };
    let moment = |charge: f64| {
        let mut bench = Bench::new(&fiz, 0.0);
        let nominal = bench.definition().fiz.power.battery_voltage;
        bench.state_mut().electrics.low_voltage.battery_voltage = charge * nominal;
        bench.turn(|turn| {
            let own = turn.own();
            crate::diesel::guard::starter_moment(own.definition, own.state, 1.0)
        })
    };
    assert!(moment(1.0) > moment(0.7) && moment(0.7) > 0.0);
    assert_eq!(moment(0.0), 0.0);
}

/// The figures of the book are of a hot engine with the fan of the radiators at its full, the compressor cut out, the
/// windings at 110 degrees.
fn book_conditions(bench: &mut Bench) {
    set_cooling(bench, 86.0, 69.0, 60.0);
    let volume = bench.definition().fiz.air.main_reservoir_volume;
    let state = bench.state_mut();
    if let Some(crate::traction::circuits::CircuitState::Selective(circuit)) = &mut state.traction.circuit {
        circuit.motors.temperatures.fill(110.0);
        circuit.motors.generator_temperature = 110.0;
    }
    let air = &mut state.air.supply.compressed_volume;
    *air = f64::max(*air, 8.6 * volume);
}

#[test]
fn accelerating_at_full_power_the_force_and_the_field_shunting_are_those_of_the_book() {
    let Some(fiz) = st44() else { return };
    let mut bench = going(&fiz, 16.0);
    book_conditions(&mut bench);
    notch_to(&mut bench, 16.0, 15);
    let mut speed = 16.0;
    let mut shunted = [0.0; 2];
    // fig. 1-2 [kN]
    for (target, force) in [
        (20.0, 191.5),
        (25.0, 164.0),
        (30.0, 137.5),
        (35.0, 118.2),
        (40.0, 103.9),
        (45.0, 92.1),
        (50.0, 82.9),
        (60.0, 68.9),
        (70.0, 58.7),
        (80.0, 51.2),
        (90.0, 44.4),
        (100.0, 38.1),
    ] {
        while speed < target {
            speed = f64::min(target, speed + 0.05);
            book_conditions(&mut bench);
            bench.hold(speed, 0.1);
            for (stage, at) in (1..).zip(&mut shunted) {
                if *at == 0.0 && bench.state().controllers.second >= stage {
                    *at = speed;
                }
            }
        }
        for _ in 0..20 {
            book_conditions(&mut bench);
            bench.hold(speed, 1.0);
        }
        near(bench.state().traction.force / 1000.0, force, 0.04);
        // table 11-2: 1232 kW
        if speed <= 90.0 {
            near(generator(&bench), 1232.0, 0.025);
        }
    }
    // the first stage at 35 km/h, the second at 50 to 55; 3 % less power moves them a little later
    assert!((34.0..=38.0).contains(&shunted[0]), "{shunted:?}");
    assert!((50.0..=57.0).contains(&shunted[1]), "{shunted:?}");
}

#[test]
fn the_power_of_the_generator_holds_the_hyperbola_of_the_book() {
    let Some(fiz) = st44() else { return };
    for (position, power) in [(8, 670.0), (15, 1232.0)] {
        let mut bench = going(&fiz, 20.0);
        notch_to(&mut bench, 20.0, position);
        bench.hold(20.0, 40.0);
        // the generator gets what a fan not at its full doesn't take
        let given = generator(&bench);
        assert!(given >= 0.95 * power && given <= 1.10 * power, "{given} kW on {position}");
    }
}

#[test]
fn the_pressure_switch_of_the_brake_pipe_takes_the_excitation_and_gives_it_back() {
    let Some(fiz) = st44() else { return };
    let mut bench = going(&fiz, 20.0);
    notch_to(&mut bench, 20.0, 8);
    bench.hold(20.0, 10.0);
    let current = |bench: &Bench| bench.state().traction.motor_current;
    let tripped = |bench: &Bench| bench.state().traction.main.relays.pressure_switch;
    assert!(current(&bench) > 1000.0);
    bench.brake_pipe = Some(2.9);
    bench.hold(20.0, 5.0);
    assert!(tripped(&bench) && current(&bench) < 100.0);
    assert!(bench.state().traction.main.contactors.closed);
    bench.brake_pipe = Some(4.0);
    bench.hold(20.0, 5.0);
    assert!(tripped(&bench));
    bench.brake_pipe = Some(4.6);
    bench.hold(20.0, 10.0);
    assert!(!tripped(&bench) && current(&bench) > 1000.0);
}

#[test]
fn an_hour_idling_burns_the_25_kg_of_the_book() {
    let Some(fiz) = st44() else { return };
    let mut bench = Bench::started(&fiz, 0.0);
    bench.drive(120);
    near(bench.state().diesel.engine.fuel_flow * 0.85, 25.0, 0.15);
}

#[test]
#[ignore = "takes a while: 15 minutes of a train of 26 vehicles"]
fn with_a_train_of_1500_t_the_relays_shunt_the_field_at_the_speeds_of_the_book() {
    let Some(fiz) = st44() else { return };
    let mut bench = Bench::new(&fiz, 0.0);
    bench.add_wagons(&Fiz::of(WAGON).set("Param", "M", 60000), 25);
    assert!(bench.start_up(300));
    bench.release_brakes();
    bench.forward();
    bench.drive(20);
    let mut shunted = [0.0; 2];
    for second in 0..900 {
        if shunted[1] > 0.0 {
            break;
        }
        if bench.state().controllers.main < 15 && second % 3 == 0 {
            bench.notch(1);
        }
        bench.drive(1);
        for (stage, at) in (1..).zip(&mut shunted) {
            if *at == 0.0 && bench.state().controllers.second >= stage {
                *at = bench.speed();
            }
        }
    }
    eprintln!("shunting at {} and {} km/h", shunted[0], shunted[1]);
    near(shunted[0], 35.0, 0.10);
    assert!((50.0..=57.0).contains(&shunted[1]), "{shunted:?}");
}

#[test]
fn by_hand_the_switches_of_the_desk_work_the_shutters_and_the_fan() {
    let Some(fiz) = st44() else { return };
    let mut bench = Bench::started(&fiz, 0.0);
    bench.command(VehicleCommand::DieselHeatSet { value: 40.0 });
    bench.drive(30);
    let cooling = |bench: &Bench| bench.state().diesel.cooling.clone().unwrap();
    // by itself and cold: shut and still
    assert!(!cooling(&bench).engine_shutters && cooling(&bench).fan_rpm < 1.0);
    for (which, on) in [
        (CoolingSwitchKind::Automatic, false),
        (CoolingSwitchKind::WaterShutters, true),
        (CoolingSwitchKind::Fan, true),
    ] {
        assert!(bench.command(VehicleCommand::CoolingSwitch { which, on }));
        assert!(!bench.command(VehicleCommand::CoolingSwitch { which, on }));
    }
    bench.drive(30);
    let by_hand = cooling(&bench);
    assert!(by_hand.engine_shutters && !by_hand.oil_shutters);
    // 1395 rpm at 750 of the engine
    near(by_hand.fan_rpm, 1395.0 * 400.0 / 750.0, 0.05);
    // the gauges and the lamps look at the same
    let heat = &bench.state().diesel.heat;
    assert!(heat.shutters && !heat.auxiliary_shutters);
    near(f64::from(heat.gauge), by_hand.engine_water, 0.01);
}

#[test]
fn at_10_degrees_of_frost_the_engine_waits_for_its_water_heater() {
    let Some(fiz) = st44() else { return };
    let settings = Settings {
        air_temperature: -10.0,
        ..Settings::default()
    };
    let mut bench = Bench::with(settings, &fiz, 0.0);
    bench.command(VehicleCommand::DieselHeatSet { value: -10.0 });
    // the water and the oil under their lowest temperatures: no start; the heater runs meanwhile
    assert!(!bench.start_up(30));
    assert!(bench.state().diesel.heat.fault);
    assert!(bench.state().diesel.water_heater.active);
    let mut minutes = 0;
    while minutes < 240 && bench.state().diesel.heat.fault {
        // in steps of a tenth of a second, as the original
        for _ in 0..600 {
            bench.rig.step(crate::fleet::FrameTime { dt: 0.1, steps: 1 });
        }
        minutes += 1;
    }
    assert!(minutes > 10 && minutes < 240, "{minutes}");
    assert!(bench.start_up(300));
    assert!(bench.state().diesel.governor.engaged);
}

#[test]
fn the_thermostatic_relays_take_the_load_off_with_a_hysteresis() {
    let Some(fiz) = st44() else { return };
    let mut bench = Bench::started(&fiz, 0.0);
    let mut shed = |water: f64| {
        set_cooling(&mut bench, water, 60.0, 50.0);
        bench.rig.run(0.1);
        bench.state().diesel.guard.load_shed
    };
    // off at 93 degrees of the water, back 5 under; between them as it was
    let seen = [92.0, 93.5, 90.0, 88.5, 87.5, 90.0].map(&mut shed);
    assert_eq!(seen, [false, true, true, true, false, false]);
}

#[test]
fn the_safety_governor_stops_the_engine_until_it_has_stopped() {
    let Some(fiz) = st44() else { return };
    let mut bench = Bench::started(&fiz, 0.0);
    let limit = bench.definition().fiz.diesel_electric.guard.overspeed_rpm;
    assert!(limit > 750.0);
    bench.state_mut().traction.revolutions = (limit + 20.0) / 60.0;
    bench.rig.run(0.05);
    let tripped = |bench: &Bench| bench.state().diesel.guard.overspeed;
    assert!(!bench.is_running() && tripped(&bench));
    // still turning: the engine doesn't start
    bench.main_switch(true);
    bench.rig.run(2.0);
    assert!(bench.rpm() > 0.0);
    assert!(!bench.is_running() && tripped(&bench));
    bench.drive(60);
    assert_eq!(bench.rpm(), 0.0);
    assert!(!tripped(&bench));
    assert!(bench.start_up(300));
}

#[test]
fn only_this_circuit_has_the_switch_of_the_emergency_excitation() {
    let Some(fiz) = st44() else { return };
    let switch = VehicleCommand::EmergencyExcitationSwitch { on: true };
    let mut bench = Bench::new(&fiz, 0.0);
    assert!(bench.command(switch.clone()));
    assert!(!bench.command(switch.clone()));
    assert!(bench.state().diesel.guard.emergency_excitation);
    let mut other = Bench::new(&Fiz::of(super::bench::SM31_BOOK), 0.0);
    assert!(!other.command(switch));
    assert!(!other.command(VehicleCommand::CoolingSwitch {
        which: CoolingSwitchKind::Fan,
        on: true
    }));
    assert!(!other.state().diesel.guard.emergency_excitation);
}

#[test]
fn the_cock_between_the_water_circuits_needs_two_of_them() {
    let switch = |fiz: &Fiz| {
        Bench::new(fiz, 0.0).command(VehicleCommand::WaterCircuitsLinkSwitch {
            on: true,
            scope: Scope::Local,
        })
    };
    let fiz = Fiz::of(super::bench::SM31_BOOK);
    assert!(switch(&fiz));
    assert!(!switch(&fiz.set("Engine", "WaterAuxCircuit", "No")));
}
