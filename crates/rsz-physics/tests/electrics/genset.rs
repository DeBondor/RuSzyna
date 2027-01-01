// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_genset.cpp
//! A dual-mode locomotive on its generator set: the Dragon 2 of the installation with the set the original's tests give it,
//! 520 kW. The set by itself is tested in `src/electrics/genset_tests.rs`.

use glam::DVec3;
use rsz_brakes::HandlePosition;
use rsz_physics::VehicleCommand as C;
use rsz_physics::commands::WireCommand;
use rsz_physics::controllers::positions;
use rsz_physics::electrics::state::{Genset, GensetFault};
use rsz_physics::electrics::{self, sources};
use rsz_physics::types::{Relays, Scope, TractionMode};
use rsz_vehicle_def::fiz::{Couplings, Genset as GensetDefinition};

use crate::common::{WIRE, attend, closed, start_up, state, to_zero};
use crate::driven::Driven;
use crate::train::{FULL_COUPLING, assert_near, changed};

pub const SET: [(&str, &str, &str); 7] = [
    ("Power:", "GensetPower", "520"),
    ("Power:", "GensetVoltage", "3000"),
    ("Power:", "GensetIdleRPM", "700"),
    ("Power:", "GensetMaxRPM", "1800"),
    ("Power:", "GensetStartTime", "8"),
    ("Power:", "GensetSpinUpTime", "3"),
    ("Power:", "GensetPmaxRatio", "0.85"),
];
const AUTOMATIC: (&str, &str, &str) = ("Cntrl.", "GensetStart", "Automatic");
const TANK: (&str, &str, &str) = ("Power:", "GensetFuelCapacity", "50");
/// It can join the control and the high voltage lines.
pub const JOINS: (&str, &str, &str) = ("BuffCoupl.", "AllowedFlag", "47");
/// What the traction may take from it at full revolutions \[kW\].
const TRACTION_POWER: f64 = 520.0 * 0.85;

pub type Changes = [(&'static str, &'static str, &'static str)];

/// The Dragon with the set and more keys, under a wire of a voltage \[V\].
pub fn dragon(changes: &Changes, wire: f64) -> Option<Driven> {
    let keys = [&SET[..], changes].concat();
    let mut dragon = Driven::alone(changed("pkp/e6act_v2/e6acta", &keys)?);
    dragon.train.rig.voltage = wire;
    Some(dragon)
}

pub fn genset(dragon: &Driven) -> &Genset {
    &state(dragon).electrics.genset
}

pub fn fitted(dragon: &Driven) -> GensetDefinition {
    dragon
        .train
        .vehicle(0)
        .definition()
        .fiz
        .power
        .genset
        .clone()
        .expect("a genset")
}

pub fn select(dragon: &mut Driven, mode: TractionMode) -> bool {
    dragon.cab(C::TractionModeSwitch {
        mode,
        scope: Scope::Consist,
    })
}

pub fn switch(dragon: &mut Driven, on: bool) -> bool {
    dragon.cab(C::GensetSwitch {
        on,
        scope: Scope::Consist,
    })
}

/// The battery, the cab and a direction, as the driver begins.
pub fn wake(dragon: &mut Driven) {
    dragon.cab(C::BatterySwitch {
        on: true,
        scope: Scope::Consist,
    });
    dragon.cab(C::CabActivisation { enforce: false });
    dragon.forward();
}

/// Makes it ready to run on its genset: the selector, the start, the line breaker once it runs, the converter, the compressor,
/// the brakes released. An action a second, for five minutes at most.
pub fn start_on_genset(dragon: &mut Driven) {
    for _ in 0..300 {
        wake(dragon);
        select(dragon, TractionMode::Genset);
        switch(dragon, true);
        if closed(dragon) {
            let scope = Scope::Consist;
            dragon.cab(C::ConverterSwitch { on: true, scope });
            dragon.cab(C::CompressorSwitch { on: true, scope });
        } else if dragon.train.turn(0, electrics::main_switch::main_switch_check) {
            dragon.close_line_breaker();
        }
        dragon.drive(1);
        let converter = state(dragon).electrics.converter.running;
        if closed(dragon) && converter && state(dragon).air.main_pipe.pressure >= 4.5 {
            dragon.release_brakes();
            for _ in 0..120 {
                if dragon.cylinder(0) <= 0.05 {
                    break;
                }
                dragon.drive(1);
            }
            assert!(dragon.cylinder(0) <= 0.05, "the brakes don't let go");
            return;
        }
    }
    panic!("it didn't get ready: {:#?}", state(dragon).electrics);
}

/// The master controller to its full power position at once.
pub fn notch_up(dragon: &mut Driven) {
    for _ in 0..60 {
        let vehicle = dragon.train.vehicle(0);
        if positions::is_max_power(vehicle.definition(), &vehicle.state) {
            break;
        }
        dragon.cab(C::IncMainCtrl { speed: 1 });
    }
}

/// Steps with the driver attending to the vigilance device once a second, until `done` or so many steps. Returns how many.
pub fn steps(dragon: &mut Driven, most: u32, mut done: impl FnMut(&Driven) -> bool) -> u32 {
    for step in 0..most {
        if done(dragon) {
            return step;
        }
        if step % 100 == 0 {
            attend(dragon);
        }
        dragon.train.step();
    }
    most
}

pub fn limit(dragon: &mut Driven) -> f64 {
    dragon
        .train
        .turn(0, |turn| sources::genset_traction_power_limit(turn))
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_keys_it_stays_on_the_wire() {
    let Some(plain) = changed("pkp/e6act_v2/e6acta", &[]) else {
        return;
    };
    let mut plain = Driven::alone(plain);
    plain.train.rig.voltage = WIRE;
    assert!(plain.train.vehicle(0).definition().fiz.power.genset.is_none());
    assert!(!select(&mut plain, TractionMode::Genset));
    start_up(&mut plain);
    assert!(state(&plain).electrics.pantograph_circuit.supply_voltage > 2900.0);
    assert_eq!(limit(&mut plain), f64::MAX);
    switch(&mut plain, true);
    plain.drive(20);
    assert!(!genset(&plain).active);
    assert_eq!(genset(&plain).voltage, 0.0);
    assert_eq!(state(&plain).electrics.traction_mode, TractionMode::Catenary);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_without_induction_motors_ignore_the_keys() {
    for path in ["pkp/4e_v1/4e", "pkp/ep09_v2/104e"] {
        let Some(other) = changed(path, &SET[..1]) else {
            return;
        };
        assert!(other.fiz.power.genset.is_none(), "{path}");
        assert!(!select(&mut Driven::alone(other), TractionMode::Genset), "{path}");
    }
    // the defaults of one with the power alone
    let plain = changed("pkp/e6act_v2/e6acta", &[SET[0]]).unwrap();
    let genset = plain.fiz.power.genset.clone().unwrap();
    // of the highest voltage of the pantographs
    assert_near(genset.voltage, 0.65 * 4600.0, 1e-9);
    assert_near(genset.idle_revolutions, 10.0, 1e-9);
    assert_near(genset.max_revolutions, 30.0, 1e-9);
    assert_eq!(
        (genset.start_time, genset.spin_up_time, genset.traction_share),
        (8.0, 3.0, 1.0)
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_selector_moves_only_with_the_line_breaker_open() {
    let Some(mut dragon) = dragon(&[], WIRE) else {
        return;
    };
    start_up(&mut dragon);
    assert!(!select(&mut dragon, TractionMode::Genset));
    dragon.drive(2);
    assert!(closed(&dragon));
    dragon.cab(C::MainSwitch {
        on: false,
        scope: Scope::Consist,
    });
    assert!(!closed(&dragon));
    assert!(select(&mut dragon, TractionMode::Genset));
    assert!(select(&mut dragon, TractionMode::Catenary));
    assert_eq!(state(&dragon).electrics.traction_mode, TractionMode::Catenary);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn started_it_closes_the_line_breaker_without_a_wire() {
    let Some(mut dragon) = dragon(&[], 0.0) else {
        return;
    };
    wake(&mut dragon);
    assert!(select(&mut dragon, TractionMode::Genset));
    switch(&mut dragon, true);
    dragon.drive(7);
    assert!(genset(&dragon).cranking);
    assert!(!dragon.train.turn(0, electrics::main_switch::main_switch_check));
    dragon.drive(2);
    assert_eq!(genset(&dragon).voltage, 3000.0);
    // the line breaker gets ready MainInitTime after the voltage came
    for _ in 0..10 {
        if closed(&dragon) {
            break;
        }
        if dragon.train.turn(0, electrics::main_switch::main_switch_check) {
            dragon.close_line_breaker();
        }
        dragon.drive(1);
    }
    assert!(closed(&dragon));
    assert_eq!(state(&dragon).electrics.pantograph_circuit.supply_voltage, 0.0);
    dragon.train.step();
    assert_eq!(state(&dragon).traction.engine_voltage, 3000.0);
    assert!(dragon.train.turn(0, |turn| sources::main_circuit_powered(turn)));
    dragon.drive(5);
    assert!(closed(&dragon));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_source_which_is_not_selected_feeds_nothing() {
    // the genset runs, the selector is on the wire, which is dead
    let Some(mut on_wire) = dragon(&[], 0.0) else {
        return;
    };
    wake(&mut on_wire);
    switch(&mut on_wire, true);
    on_wire.drive(20);
    assert!(genset(&on_wire).active);
    on_wire.close_line_breaker();
    assert!(!closed(&on_wire));
    on_wire.train.step();
    assert_eq!(state(&on_wire).traction.engine_voltage, 0.0);
    assert_eq!(
        on_wire
            .train
            .turn(0, |turn| sources::traction_supply_voltage(turn)),
        0.0
    );
    // the pantographs are up, the selector is on the genset, which stands
    let mut on_genset = dragon(&[], WIRE).unwrap();
    wake(&mut on_genset);
    assert!(select(&mut on_genset, TractionMode::Genset));
    for _ in 0..60 {
        on_genset.raise_pantographs();
        on_genset.close_line_breaker();
        on_genset.drive(1);
    }
    assert!(state(&on_genset).electrics.pantograph_circuit.supply_voltage > 2900.0);
    assert!(!closed(&on_genset));
    assert_eq!(state(&on_genset).traction.engine_voltage, 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_power_at_the_wheels_stays_within_the_gensets() {
    let Some(mut dragon) = dragon(&[], 0.0) else {
        return;
    };
    start_on_genset(&mut dragon);
    notch_up(&mut dragon);
    let (mut peak, mut revolutions) = (0.0_f64, 0.0_f64);
    let taken = steps(&mut dragon, 60000, |dragon| {
        let state = state(dragon);
        peak = peak.max((state.traction.force * state.body.velocity).abs() / 1000.0);
        revolutions = revolutions.max(state.electrics.genset.revolutions);
        state.body.speed >= 80.0 || !state.traction.main.line_breaker.closed
    });
    println!(
        "80 km/h after {:.2} s, {peak:.1} kW at the most",
        f64::from(taken) * 0.01
    );
    assert!(closed(&dragon));
    assert!(state(&dragon).body.speed >= 80.0);
    assert!(peak <= TRACTION_POWER * 1.02, "{peak} kW");
    assert!(peak >= TRACTION_POWER * 0.95, "{peak} kW");
    assert!(revolutions >= 0.95 * fitted(&dragon).max_revolutions);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_revolutions_follow_the_demand() {
    let Some(mut dragon) = dragon(&[], 0.0) else {
        return;
    };
    start_on_genset(&mut dragon);
    let set = fitted(&dragon);
    assert_near(genset(&dragon).revolutions, set.idle_revolutions, 1e-5);
    assert_near(limit(&mut dragon), TRACTION_POWER * 700.0 / 1800.0, 0.001);
    notch_up(&mut dragon);
    let share = |dragon: &Driven| {
        state(dragon)
            .traction
            .induction
            .as_ref()
            .expect("a motor")
            .force_share
    };
    steps(&mut dragon, 3000, |dragon| share(dragon) >= 0.99);
    assert!(share(&dragon) >= 0.99);
    dragon.drive(3);
    assert!(genset(&dragon).available_power(&set) > 520.0 * 0.75);
    dragon.drive(9);
    let power = genset(&dragon).available_power(&set);
    assert!(power > 520.0 * 0.95);
    assert_near(limit(&mut dragon), power * 0.85, 1e-5);
    to_zero(&mut dragon);
    dragon.drive(20);
    assert_near(genset(&dragon).revolutions, set.idle_revolutions, 0.01);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn on_the_wire_it_runs_as_without_the_keys() {
    let run = |mut dragon: Driven| {
        start_up(&mut dragon);
        dragon.release_brakes();
        notch_up(&mut dragon);
        let mut values = Vec::new();
        for second in 0..120 {
            match second {
                60 => to_zero(&mut dragon),
                70 => dragon.train.handle_to(0, HandlePosition::FullService),
                _ => {}
            }
            attend(&mut dragon);
            for _ in 0..100 {
                dragon.train.step();
                let state = state(&dragon);
                assert_eq!(state.diesel.engine.fill, 0.0);
                assert_eq!(
                    (state.electrics.genset.fuel_used, state.electrics.genset.output),
                    (0.0, 0.0)
                );
                let traction = &state.traction;
                let share = traction.induction.as_ref().expect("a motor").force_share;
                let of = [
                    traction.force,
                    state.body.velocity,
                    traction.engine_voltage,
                    traction.total_current,
                    share,
                ];
                values.push(of.map(f64::to_bits));
            }
        }
        let fastest = values
            .iter()
            .map(|value| f64::from_bits(value[1]))
            .fold(0.0, f64::max);
        assert!(fastest > 10.0, "{fastest} m/s");
        values
    };
    let Some(with) = dragon(&[], WIRE) else { return };
    let mut without = Driven::alone(changed("pkp/e6act_v2/e6acta", &[]).unwrap());
    without.train.rig.voltage = WIRE;
    assert!(run(with) == run(without));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn stopped_it_opens_the_line_breaker() {
    let Some(mut dragon) = dragon(&[], 0.0) else {
        return;
    };
    start_on_genset(&mut dragon);
    switch(&mut dragon, false);
    let seconds = f64::from(steps(&mut dragon, 1000, |dragon| !closed(dragon))) * 0.01;
    assert!(!closed(&dragon));
    // to half the voltage, the undervoltage limit, in the time constant by ln 2
    assert_near(seconds, 3.0 * 2.0_f64.ln(), 0.05);
    for _ in 0..20 {
        dragon.close_line_breaker();
        dragon.drive(1);
    }
    assert!(!closed(&dragon));
    assert!(genset(&dragon).revolutions < 0.01 * fitted(&dragon).idle_revolutions);
    assert!(genset(&dragon).voltage < 0.01 * 3000.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pressure_switch_of_the_pantographs_leaves_its_line_breaker_alone() {
    let no_air = |dragon: &mut Driven| {
        let air = &mut dragon.train.vehicle_mut(0).state.electrics.pantograph_air;
        (air.pressure, air.pressure_switch) = (0.0, true);
        dragon
            .train
            .turn(0, electrics::pantograph_air::pantograph_pressure_switch_check);
    };
    let Some(mut on_genset) = dragon(&[], 0.0) else {
        return;
    };
    start_on_genset(&mut on_genset);
    no_air(&mut on_genset);
    assert!(closed(&on_genset));
    let mut on_wire = dragon(&[], WIRE).unwrap();
    start_up(&mut on_wire);
    no_air(&mut on_wire);
    assert!(!closed(&on_wire));
}

/// Up to 60 km/h at full power, then full service braking for 20 s, which it blends with its electrodynamic brake. Returns the
/// lowest current \[A\] and the speed it lost \[km/h\].
fn brake_from_60(dragon: &mut Driven) -> (f64, f64) {
    notch_up(dragon);
    steps(dragon, 60000, |dragon| state(dragon).body.speed >= 60.0);
    assert!(state(dragon).body.speed >= 60.0);
    to_zero(dragon);
    dragon.drive(2);
    dragon.cab(C::DynamicBrakeSwitch { on: true });
    dragon.train.handle_to(0, HandlePosition::FullService);
    let speed = state(dragon).body.speed;
    let (mut lowest, mut electrodynamic) = (0.0_f64, false);
    steps(dragon, 2000, |dragon| {
        let traction = &state(dragon).traction;
        lowest = lowest.min(traction.total_current);
        let motor = traction.induction.as_ref().expect("a motor");
        electrodynamic |= motor.force_share < 0.0 && motor.state.line_current < 0.0;
        false
    });
    assert!(electrodynamic);
    (lowest, speed - state(dragon).body.speed)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn braking_on_it_sends_nothing_back() {
    let Some(mut on_genset) = dragon(&[], 0.0) else {
        return;
    };
    start_on_genset(&mut on_genset);
    let (lowest, lost) = brake_from_60(&mut on_genset);
    assert!(lowest >= -1e-6, "{lowest} A");
    assert!(lost > 5.0, "{lost} km/h");
    assert!(closed(&on_genset));
    // the same braking under the wire feeds it
    let mut on_wire = dragon(&[], WIRE).unwrap();
    start_up(&mut on_wire);
    on_wire.release_brakes();
    on_wire.drive(5);
    let (lowest, lost) = brake_from_60(&mut on_wire);
    assert!(lowest < -10.0, "{lowest} A");
    assert!(lost > 5.0, "{lost} km/h");
}

/// Two of them, the first with a driver.
fn pair(first: &Changes, second: &[(&str, &str, &str)], couplings: Couplings) -> Option<Driven> {
    let first = changed("pkp/e6act_v2/e6acta", &[&SET[..], first].concat())?;
    let mut pair = Driven::alone(first);
    pair.train
        .add(changed("pkp/e6act_v2/e6acta", second)?, 0, couplings, 0.0);
    pair.train.rig.voltage = 0.0;
    Some(pair)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn one_genset_feeds_the_next_car() {
    let Some(mut pair) = pair(&[JOINS], &[JOINS], FULL_COUPLING) else {
        return;
    };
    let line = |pair: &mut Driven| pair.train.turn(1, |turn| electrics::trainset_high_voltage(turn));
    wake(&mut pair);
    assert!(select(&mut pair, TractionMode::Genset));
    switch(&mut pair, true);
    pair.train.run(5.0);
    assert_eq!(line(&mut pair), 0.0);
    pair.train.run(10.0);
    assert!(genset(&pair).active);
    assert!(line(&mut pair) > 2900.0);
    assert_eq!(
        pair.train.state(1).electrics.pantograph_circuit.supply_voltage,
        0.0
    );
    // the second one, on the wire with its pantographs down, takes it as the wire's
    let scope = Scope::Consist;
    pair.train.command(1, C::BatterySwitch { on: true, scope });
    pair.train.run(10.0);
    let relays = Relays(Relays::MAIN_GROUND.0 | Relays::MOTOR_OVERLOAD.0 | Relays::CONVERTER_PRIMARY.0);
    let scope = Scope::Local;
    pair.train.command(1, C::RelayReset { relays, scope });
    assert!(pair.train.turn(1, electrics::main_switch::main_switch_check));
    pair.train.command(1, C::MainSwitch { on: true, scope });
    assert!(pair.train.state(1).traction.main.line_breaker.closed);
    switch(&mut pair, false);
    pair.train.run(30.0);
    assert!(line(&mut pair) < 1.0);
    assert!(!pair.train.state(1).traction.main.line_breaker.closed);
}

/// Two locomotives in multiple: the control line, no permanent coupling.
const MULTIPLE: Couplings = Couplings::COUPLER
    .with(Couplings::BRAKE_HOSE)
    .with(Couplings::MAIN_HOSE)
    .with(Couplings::CONTROL);

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_selector_and_the_start_go_along_the_train() {
    let both = [&SET[..], &[JOINS]].concat();
    let Some(mut pair) = pair(&[JOINS], &both, MULTIPLE) else {
        return;
    };
    let selected = |pair: &Driven| {
        [0, 1].map(|index| pair.train.state(index).electrics.traction_mode == TractionMode::Genset)
    };
    let enabled = |pair: &Driven| [0, 1].map(|index| pair.train.state(index).electrics.genset.enabled);
    wake(&mut pair);
    pair.train.run(1.0);
    assert!(select(&mut pair, TractionMode::Genset));
    assert_eq!(selected(&pair), [true, true]);
    switch(&mut pair, true);
    assert_eq!(enabled(&pair), [true, true]);
    select(&mut pair, TractionMode::Catenary);
    assert_eq!(selected(&pair), [false, false]);
    // the unit keeps to the permanent couplings, which locomotives in multiple don't have
    pair.cab(C::TractionModeSwitch {
        mode: TractionMode::Genset,
        scope: Scope::Unit,
    });
    assert_eq!(selected(&pair), [true, false]);
    // the start switch of one which starts by itself doesn't move, but the car behind starts on it
    let mut pair = self::pair(&[JOINS, AUTOMATIC], &both, MULTIPLE).unwrap();
    wake(&mut pair);
    pair.train.run(1.0);
    assert!(!switch(&mut pair, true));
    assert_eq!(enabled(&pair), [false, true]);
    assert!(!switch(&mut pair, false));
    assert_eq!(enabled(&pair), [false, false]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_selector_refused_in_the_lead_is_not_passed_on() {
    let both = [&SET[..], &[JOINS]].concat();
    let Some(mut pair) = pair(&[JOINS], &both, MULTIPLE) else {
        return;
    };
    let selected = |pair: &Driven| {
        [0, 1].map(|index| pair.train.state(index).electrics.traction_mode == TractionMode::Genset)
    };
    pair.train.rig.voltage = WIRE;
    start_up(&mut pair);
    let open = C::MainSwitch {
        on: false,
        scope: Scope::Local,
    };
    pair.train.command(1, open.clone());
    assert!(!pair.train.state(1).traction.main.line_breaker.closed);
    assert!(!select(&mut pair, TractionMode::Genset));
    assert_eq!(selected(&pair), [false, false]);
    pair.cab(open);
    assert!(select(&mut pair, TractionMode::Genset));
    assert_eq!(selected(&pair), [true, true]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn on_it_the_pantographs_carry_no_traction_current() {
    let Some(mut on_genset) = dragon(&[], 0.0) else {
        return;
    };
    let current = |dragon: &mut Driven| dragon.train.turn(0, |turn| sources::catenary_current(turn));
    start_on_genset(&mut on_genset);
    notch_up(&mut on_genset);
    on_genset.drive(10);
    assert!(state(&on_genset).traction.total_current > 50.0);
    assert_eq!(current(&mut on_genset), 0.0);

    let mut on_wire = dragon(&[], WIRE).unwrap();
    start_up(&mut on_wire);
    on_wire.release_brakes();
    on_wire.drive(5);
    notch_up(&mut on_wire);
    steps(&mut on_wire, 60000, |dragon| state(dragon).body.speed >= 30.0);
    let traction = &state(&on_wire).traction;
    let (total, line) = (traction.total_current, traction.line_current);
    assert!(total > 50.0);
    let factor = sources::induction_braking_factor(state(&on_wire));
    assert_eq!(current(&mut on_wire), total.abs() * factor + line);
    assert!(current(&mut on_wire) > 50.0);
}

/// A command as an event of a scenery gives it.
fn put(dragon: &mut Driven, command: WireCommand, value: f64) {
    dragon.cab(C::PutCommand {
        text: command.name().to_owned(),
        value1: value,
        value2: 0.0,
        location: DVec3::ZERO,
    });
    dragon.train.step();
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn events_of_a_scenery_reach_the_selector_the_start_and_the_tank() {
    let Some(mut dragon) = dragon(&[("Power:", "GensetFuelCapacity", "100")], 0.0) else {
        return;
    };
    wake(&mut dragon);
    put(&mut dragon, WireCommand::TractionMode, 1.0);
    assert_eq!(state(&dragon).electrics.traction_mode, TractionMode::Genset);
    put(&mut dragon, WireCommand::GensetFuel, 30.0);
    assert_near(genset(&dragon).fuel_level, 30.0, 1e-9);
    put(&mut dragon, WireCommand::GensetFuel, 150.0);
    assert_eq!(genset(&dragon).fuel_level, 100.0);
    put(&mut dragon, WireCommand::GensetSwitch, 1.0);
    assert!(genset(&dragon).enabled);
    dragon.drive(10);
    assert!(genset(&dragon).active);
    put(&mut dragon, WireCommand::TractionMode, 0.0);
    assert_eq!(state(&dragon).electrics.traction_mode, TractionMode::Catenary);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_burns_fuel_by_what_the_traction_takes() {
    let Some(mut dragon) = dragon(&[], 0.0) else {
        return;
    };
    let set = fitted(&dragon);
    start_on_genset(&mut dragon);
    dragon.drive(5);
    // what the inverters draw at a stand
    let output = genset(&dragon).output;
    let traction = &state(&dragon).traction;
    assert_near(
        output,
        0.001 * traction.engine_voltage * traction.total_current,
        0.001,
    );
    assert!(output < 0.15 * 520.0);
    let idle = 0.08 * genset(&dragon).available_power(&set);
    assert_near(genset(&dragon).fuel_flow, 250.0 * output.max(idle) / 850.0, 1e-5);
    // at full power
    notch_up(&mut dragon);
    let before = genset(&dragon).fuel_used;
    let (mut integral, mut peak) = (0.0, 0.0_f64);
    let mut first = true;
    steps(&mut dragon, 60000, |dragon| {
        let genset = genset(dragon);
        if !first {
            integral += genset.fuel_flow * 0.01 / 3600.0;
        }
        first = false;
        peak = peak.max(genset.output);
        let power = genset.available_power(&set);
        assert!(genset.output <= power);
        let speed = state(dragon).body.speed;
        if speed > 40.0 && genset.output > 0.08 * power {
            assert_near(genset.fuel_flow, 250.0 * genset.output / 850.0, 1e-5);
        }
        speed >= 60.0
    });
    println!(
        "{peak:.1} kW at the most, {:.4} l up to 60 km/h",
        genset(&dragon).fuel_used - before
    );
    // 442 kW at the wheels, more at the genset
    assert!((TRACTION_POWER..=520.0).contains(&peak), "{peak} kW");
    assert!(genset(&dragon).fuel_flow > 0.9 * 250.0 * TRACTION_POWER / 850.0);
    assert_near(genset(&dragon).fuel_used - before, integral, 0.01);
    assert_eq!(genset(&dragon).fuel_level, 0.0);
    // without a tank it never runs dry
    dragon.drive(60);
    assert!(genset(&dragon).active);
    assert_eq!(genset(&dragon).fault, GensetFault::None);
}

/// Runs at full power until it has given out its fuel.
fn run_dry(dragon: &mut Driven) {
    assert!(dragon.cab(C::GensetFuel { litres: 0.2 }));
    notch_up(dragon);
    let taken = steps(dragon, 6000, |dragon| genset(dragon).fault != GensetFault::None);
    assert!(taken < 6000, "it didn't run dry");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn out_of_fuel_the_line_breaker_opens_and_stays_so() {
    let Some(mut dragon) = dragon(&[TANK], 0.0) else {
        return;
    };
    start_on_genset(&mut dragon);
    run_dry(&mut dragon);
    assert_eq!(genset(&dragon).fuel_level, 0.0);
    assert!(!genset(&dragon).active);
    // from full revolutions to half the idle ones, where half the voltage is left
    let seconds = f64::from(steps(&mut dragon, 1000, |dragon| !closed(dragon))) * 0.01;
    assert!(!closed(&dragon));
    assert!(seconds < 3.0 * (1800.0_f64 / 350.0).ln() + 0.2, "{seconds} s");
    for _ in 0..30 {
        dragon.close_line_breaker();
        dragon.drive(1);
        assert!(!genset(&dragon).cranking);
    }
    assert!(genset(&dragon).enabled && !genset(&dragon).active);
    assert!(!closed(&dragon));
    assert_eq!(
        (genset(&dragon).fuel_flow, state(&dragon).diesel.engine.fill),
        (0.0, 0.0)
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn refuelled_and_switched_off_and_on_it_starts_again() {
    let Some(mut by_switch) = dragon(&[TANK], 0.0) else {
        return;
    };
    start_on_genset(&mut by_switch);
    run_dry(&mut by_switch);
    to_zero(&mut by_switch);
    by_switch.drive(5);
    put(&mut by_switch, WireCommand::GensetFuel, 40.0);
    assert_near(genset(&by_switch).fuel_level, 40.0, 0.001);
    by_switch.drive(10);
    assert!(!genset(&by_switch).cranking);
    assert_eq!(genset(&by_switch).fault, GensetFault::Fuel);
    switch(&mut by_switch, false);
    by_switch.drive(1);
    assert_eq!(genset(&by_switch).fault, GensetFault::None);
    switch(&mut by_switch, true);
    by_switch.drive(9);
    assert!(genset(&by_switch).active);

    let mut by_selector = dragon(&[TANK, AUTOMATIC], 0.0).unwrap();
    start_on_genset(&mut by_selector);
    run_dry(&mut by_selector);
    to_zero(&mut by_selector);
    by_selector.drive(5);
    assert!(!closed(&by_selector));
    assert!(by_selector.cab(C::GensetFuel { litres: 40.0 }));
    by_selector.drive(10);
    assert!(!genset(&by_selector).cranking);
    assert!(select(&mut by_selector, TractionMode::Catenary));
    by_selector.drive(1);
    assert_eq!(genset(&by_selector).fault, GensetFault::None);
    assert!(select(&mut by_selector, TractionMode::Genset));
    by_selector.drive(9);
    assert!(genset(&by_selector).active);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_snapshot_keeps_the_fuel_and_the_fault() {
    let Some(mut first) = dragon(&[TANK], 0.0) else {
        return;
    };
    start_on_genset(&mut first);
    run_dry(&mut first);
    to_zero(&mut first);
    first.drive(5);
    let mut second = dragon(&[TANK], 0.0).unwrap();
    assert_eq!(genset(&second).fuel_level, 50.0);
    second.train.vehicle_mut(0).state = state(&first).clone();
    assert_eq!(genset(&second), genset(&first));
    second.drive(10);
    assert!(!genset(&second).cranking && !genset(&second).active);
    assert_eq!(genset(&second).fault, GensetFault::Fuel);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn its_smoke_follows_the_load() {
    let Some(mut dragon) = dragon(&[], 0.0) else {
        return;
    };
    let fill = |dragon: &Driven| state(dragon).diesel.engine.fill;
    wake(&mut dragon);
    assert!(select(&mut dragon, TractionMode::Genset));
    switch(&mut dragon, true);
    dragon.drive(4);
    assert!(genset(&dragon).cranking);
    assert_eq!(fill(&dragon), 0.0);
    start_on_genset(&mut dragon);
    dragon.drive(5);
    let idle = fill(&dragon);
    assert!(idle >= 0.2);
    notch_up(&mut dragon);
    let mut loaded = 0.0_f64;
    steps(&mut dragon, 3000, |dragon| {
        loaded = loaded.max(fill(dragon));
        false
    });
    assert!(loaded > idle + 0.2 && loaded <= 1.0, "{idle} to {loaded}");
    to_zero(&mut dragon);
    switch(&mut dragon, false);
    dragon.drive(1);
    assert_eq!(fill(&dragon), 0.0);
}
