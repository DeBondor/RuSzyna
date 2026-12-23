// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_genset.cpp
//! The generator set of a dual-mode vehicle worked by itself, on a made-up locomotive with the set the original's tests give
//! the Dragon 2. The locomotive running on it is in `tests/electrics.rs`.

use rsz_core::End;
use rsz_vehicle_def::fiz::{self, Start};

use super::state::GensetFault;
use super::tests::{STEP, WIRE, electric, supplied, wait};
use super::*;
use crate::controllers::originals::{Bench, Original, assert_near};
use crate::event::Event;
use crate::types::{Scope, TractionMode};

/// 520 kW, 700 to 1800 revolutions a minute, 8 s to start.
const SET: &str = "GensetPower=520 GensetVoltage=3000 GensetIdleRPM=700 GensetMaxRPM=1800 GensetStartTime=8 \
                   GensetSpinUpTime=3 GensetPmaxRatio=0.85";
/// The fuel it burns idling \[l/h\]: 8 % of its power at idle revolutions, 250 g/kWh, 850 g/l.
const IDLE_FLOW: f64 = 250.0 * 0.08 * 520.0 * 700.0 / 1800.0 / 850.0;

fn dual() -> Original {
    electric()
        .set("Engine", "EngineType", "ElectricInductionMotor")
        .keys("Power", SET)
}

/// On the genset, nothing in the wire, the battery on.
fn on_genset(definition: &Original) -> Bench {
    let mut bench = supplied(definition);
    let electrics = &mut bench.state().electrics;
    electrics.pantograph_circuit.supply_voltage = 0.0;
    electrics.traction_mode = TractionMode::Genset;
    bench
}

fn fitted(bench: &Bench) -> fiz::Genset {
    bench.definition().fiz.power.genset.clone().expect("a genset")
}

fn switch(bench: &mut Bench, on: bool) -> bool {
    bench.turn(|turn| genset_switch(turn, on, Scope::Local)).unwrap()
}

fn fuel(bench: &mut Bench, litres: f64) -> bool {
    bench.turn(|turn| genset_fuel(turn, litres)).unwrap()
}

fn genset(bench: &mut Bench) -> &mut super::state::Genset {
    &mut bench.state().electrics.genset
}

/// Started and running at idle.
fn started(definition: &Original) -> Bench {
    let mut bench = on_genset(definition);
    switch(&mut bench, true);
    wait(&mut bench, 8.5, genset_check);
    assert!(genset(&mut bench).active);
    bench
}

#[test]
fn the_keys_of_the_genset_reach_the_vehicle() {
    let bench = Bench::new(&dual(), 0);
    let set = fitted(&bench);
    assert_eq!(
        (set.power, set.voltage, set.start_time, set.spin_up_time),
        (520.0, 3000.0, 8.0, 3.0)
    );
    assert_near(set.idle_revolutions, 700.0 / 60.0, 1e-12);
    assert_near(set.max_revolutions, 30.0, 1e-12);
    assert_eq!(
        (set.traction_share, set.fuel_rate, set.fuel_capacity),
        (0.85, 250.0, 0.0)
    );
    assert_eq!(bench.definition().fiz.control.starts.genset, Start::Manual);

    // one with a tank starts full
    let mut bench = Bench::new(
        &dual().keys("Power", "GensetFuelCapacity=800 GensetNomFuelConsRate=220"),
        0,
    );
    assert_eq!(fitted(&bench).fuel_rate, 220.0);
    assert_eq!(genset(&mut bench).fuel_level, 800.0);

    // it is there only beside pantographs and induction motors
    let other = dual().set("Engine", "EngineType", "ElectricSeriesMotor");
    let mut bench = Bench::new(&other, 0);
    assert!(bench.definition().fiz.power.genset.is_none());
    switch(&mut bench, true);
    wait(&mut bench, 20.0, genset_check);
    assert_eq!(
        (genset(&mut bench).active, genset(&mut bench).voltage),
        (false, 0.0)
    );
}

#[test]
fn it_starts_in_its_time_and_gives_its_voltage() {
    let mut bench = on_genset(&dual());
    assert!(switch(&mut bench, true));
    assert!(!switch(&mut bench, true));
    wait(&mut bench, 7.0, genset_check);
    let set = genset(&mut bench).clone();
    assert!(set.cranking && !set.active);
    assert_eq!(set.voltage, 0.0);
    assert!(!bench.turn(main_switch::main_switch_check));
    bench.state().outbox.take_events();
    wait(&mut bench, 2.0, genset_check);
    let set = genset(&mut bench).clone();
    assert!(set.active && !set.cranking);
    assert_eq!((set.revolutions, set.voltage), (700.0 / 60.0, 3000.0));
    let keys: Vec<_> = bench
        .state()
        .outbox
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Message(message) => Some(message.key),
            _ => None,
        })
        .collect();
    assert_eq!(keys, ["physics.electrics.genset_running"]);
    // it is the source now, without the pantographs
    assert!(bench.turn(main_switch::main_switch_check));
    assert_eq!(bench.turn(|turn| traction_supply_voltage(turn)), 3000.0);
    assert_eq!(bench.turn(|turn| traction_supply_min_voltage(turn)), 1500.0);
    assert_eq!(bench.turn(|turn| engine_source_voltage(turn)), 3000.0);
}

#[test]
fn the_selector_picks_one_source_and_cuts_the_other_off() {
    let mut bench = started(&dual());
    bench.state().electrics.pantograph_circuit.supply_voltage = 2800.0;
    assert_eq!(bench.turn(|turn| traction_supply_voltage(turn)), 3000.0);
    bench.state().electrics.traction_mode = TractionMode::Catenary;
    assert_eq!(bench.turn(|turn| traction_supply_voltage(turn)), 2800.0);
    assert_eq!(bench.turn(|turn| traction_supply_min_voltage(turn)), 2000.0);
    assert_eq!(bench.turn(|turn| genset_traction_power_limit(turn)), f64::MAX);
    // running isolated, at idle
    bench.state().traction.main.line_breaker.closed = true;
    bench
        .state()
        .traction
        .induction
        .as_mut()
        .expect("a motor")
        .force_share = 1.0;
    wait(&mut bench, 5.0, genset_check);
    assert_eq!(genset(&mut bench).revolutions, 700.0 / 60.0);

    // on the genset the pantographs carry no traction current, only that of a heating fed straight from them
    bench.state().electrics.traction_mode = TractionMode::Genset;
    bench.state().traction.total_current = 100.0;
    bench.state().traction.line_current = 40.0;
    assert_eq!(bench.turn(|turn| catenary_current(turn)), 0.0);
    let heated = dual().keys("Clima", "Heating=CurrentCollector");
    let mut other = started(&heated);
    other.state().traction.total_current = 100.0;
    other.state().traction.line_current = 40.0;
    assert_eq!(other.turn(|turn| catenary_current(turn)), 40.0);
    other.state().electrics.traction_mode = TractionMode::Catenary;
    assert_eq!(other.turn(|turn| catenary_current(turn)), 140.0);
}

#[test]
fn the_revolutions_follow_the_demand() {
    let mut bench = started(&dual());
    let limit = |bench: &mut Bench| bench.turn(|turn| genset_traction_power_limit(turn));
    assert_near(limit(&mut bench), 520.0 * 0.85 * 700.0 / 1800.0, 1e-9);
    bench.state().traction.main.line_breaker.closed = true;
    bench
        .state()
        .traction
        .induction
        .as_mut()
        .expect("a motor")
        .force_share = 1.0;
    wait(&mut bench, 3.0, genset_check);
    // first order: 1 - exp(-1) of the way from idle to full in the time constant
    let set = fitted(&bench);
    let share = (genset(&mut bench).revolutions - set.idle_revolutions)
        / (set.max_revolutions - set.idle_revolutions);
    assert_near(share, 1.0 - (-1.0_f64).exp(), 0.002);
    wait(&mut bench, 9.0, genset_check);
    let power = genset(&mut bench).available_power(&set);
    assert!(power > 520.0 * 0.95);
    assert_near(limit(&mut bench), power * 0.85, 1e-9);
    bench
        .state()
        .traction
        .induction
        .as_mut()
        .expect("a motor")
        .force_share = -0.5;
    wait(&mut bench, 20.0, genset_check);
    assert_near(genset(&mut bench).revolutions, set.idle_revolutions, 0.01);
}

#[test]
fn stopped_it_coasts_down_and_its_voltage_with_it() {
    let mut bench = started(&dual());
    switch(&mut bench, false);
    let mut steps = 0;
    while genset(&mut bench).voltage >= 1500.0 && steps < 1000 {
        wait(&mut bench, STEP, genset_check);
        steps += 1;
    }
    // to the half of it, the undervoltage limit, in the time constant by ln 2
    assert_near(f64::from(steps) * STEP, 3.0 * 2.0_f64.ln(), 0.02);
    wait(&mut bench, 30.0, genset_check);
    assert_eq!(
        (genset(&mut bench).revolutions, genset(&mut bench).voltage),
        (0.0, 0.0)
    );
}

#[test]
fn an_automatic_start_follows_the_selector() {
    let mut bench = on_genset(&dual().set("Cntrl", "GensetStart", "Automatic"));
    bench.state().electrics.traction_mode = TractionMode::Catenary;
    wait(&mut bench, 10.0, genset_check);
    assert!(!genset(&mut bench).active && !genset(&mut bench).cranking);
    bench.state().electrics.traction_mode = TractionMode::Genset;
    wait(&mut bench, 1.0, genset_check);
    assert!(genset(&mut bench).cranking);
    wait(&mut bench, 8.0, genset_check);
    assert!(genset(&mut bench).active);
    // the start switch does nothing to it
    assert!(!switch(&mut bench, false));
    wait(&mut bench, 1.0, genset_check);
    assert!(genset(&mut bench).active);
    bench.state().electrics.traction_mode = TractionMode::Catenary;
    wait(&mut bench, STEP, genset_check);
    assert!(!genset(&mut bench).active);
}

#[test]
fn it_needs_the_low_voltage_and_no_stop_button() {
    let mut bench = on_genset(&dual());
    switch(&mut bench, true);
    set_supply(&mut bench.state().electrics.low_voltage, 0.0, false);
    wait(&mut bench, 20.0, genset_check);
    assert_eq!(
        (genset(&mut bench).cranking, genset(&mut bench).revolutions),
        (false, 0.0)
    );
    set_supply(&mut bench.state().electrics.low_voltage, 110.0, false);
    wait(&mut bench, 8.5, genset_check);
    assert!(genset(&mut bench).active);
    genset(&mut bench).disabled = true;
    wait(&mut bench, STEP, genset_check);
    assert!(!genset(&mut bench).active);
}

#[test]
fn it_burns_fuel_by_its_output() {
    let mut bench = started(&dual());
    // open, it gives nothing and burns the idle share; without a tank there is nothing to run out of
    assert_eq!(genset(&mut bench).output, 0.0);
    assert_near(genset(&mut bench).fuel_flow, IDLE_FLOW, 0.001);
    let used = genset(&mut bench).fuel_used;
    wait(&mut bench, 36.0, genset_check);
    assert_near((genset(&mut bench).fuel_used - used) * 100.0, IDLE_FLOW, 0.001);
    assert_eq!(genset(&mut bench).fuel_level, 0.0);
    // closed, it gives what the traction takes, no more than it has at its revolutions
    let set = fitted(&bench);
    bench.state().traction.main.line_breaker.closed = true;
    bench.state().traction.engine_voltage = WIRE;
    for (amperes, wanted) in [(50.0, 150.0), (1000.0, 520.0 * 700.0 / 1800.0), (-20.0, 0.0)] {
        bench.state().traction.total_current = amperes;
        wait(&mut bench, STEP, genset_check);
        let output = genset(&mut bench).output;
        assert_near(output, wanted, 1e-9);
        let idle = 0.08 * genset(&mut bench).available_power(&set);
        assert_near(
            genset(&mut bench).fuel_flow,
            250.0 * output.max(idle) / 850.0,
            1e-9,
        );
    }
}

#[test]
fn out_of_fuel_it_stops_until_refuelled_and_switched_again() {
    let tank = dual().keys("Power", "GensetFuelCapacity=50");
    let mut bench = started(&tank);
    let set = fitted(&bench);
    assert!(!genset(&mut bench).fuel_reserve(&set));
    assert!(fuel(&mut bench, 0.001));
    assert!(genset(&mut bench).fuel_reserve(&set));
    bench.state().outbox.take_events();
    // 0.001 l at 4.76 l/h lasts for 0.76 s
    wait(&mut bench, 0.7, genset_check);
    assert!(genset(&mut bench).active);
    wait(&mut bench, 0.1, genset_check);
    assert_eq!(genset(&mut bench).fault, GensetFault::Fuel);
    assert_eq!(genset(&mut bench).fuel_level, 0.0);
    assert!(!genset(&mut bench).active);
    let faults = bench.state().outbox.take_events();
    let told = |wanted: &str| {
        let is = |event: &&Event| matches!(event, Event::Message(message) if message.key == wanted);
        faults.iter().filter(is).count()
    };
    assert_eq!(told("physics.electrics.genset_out_of_fuel"), 1);
    assert_eq!(told("physics.electrics.genset_stopped"), 1);
    // refuelled, it waits for its switch
    assert!(fuel(&mut bench, 40.0));
    wait(&mut bench, 10.0, genset_check);
    assert!(!genset(&mut bench).cranking);
    assert_eq!(genset(&mut bench).fault, GensetFault::Fuel);
    switch(&mut bench, false);
    wait(&mut bench, 1.0, genset_check);
    assert_eq!(genset(&mut bench).fault, GensetFault::None);
    switch(&mut bench, true);
    wait(&mut bench, 1.0, genset_check);
    assert!(genset(&mut bench).cranking);
    wait(&mut bench, 8.0, genset_check);
    assert!(genset(&mut bench).active);
}

#[test]
fn its_tank_emptied_it_stops_as_one_that_ran_dry() {
    let tank = dual().keys("Power", "GensetFuelCapacity=50");
    // cranking
    let mut bench = on_genset(&tank);
    switch(&mut bench, true);
    wait(&mut bench, 2.0, genset_check);
    assert!(fuel(&mut bench, 0.0));
    wait(&mut bench, STEP, genset_check);
    assert_eq!(genset(&mut bench).fault, GensetFault::Fuel);
    assert!(!genset(&mut bench).cranking);
    assert!(fuel(&mut bench, 40.0));
    wait(&mut bench, 10.0, genset_check);
    assert!(!genset(&mut bench).cranking && !genset(&mut bench).active);
    // standing still, it has nothing to stop and no fault
    let mut bench = on_genset(&tank);
    fuel(&mut bench, 0.0);
    switch(&mut bench, true);
    wait(&mut bench, 2.0, genset_check);
    assert!(!genset(&mut bench).cranking);
    assert_eq!(genset(&mut bench).fault, GensetFault::None);
}

#[test]
fn the_tank_takes_what_it_holds() {
    let mut bench = on_genset(&dual().keys("Power", "GensetFuelCapacity=100"));
    for (given, level) in [(30.0, 30.0), (150.0, 100.0), (-3.0, 0.0)] {
        assert!(fuel(&mut bench, given));
        assert_eq!(genset(&mut bench).fuel_level, level);
    }
    // the reserve: a tenth of it
    let set = fitted(&bench);
    for (level, reserve) in [(10.5, false), (9.5, true)] {
        fuel(&mut bench, level);
        assert_eq!(genset(&mut bench).fuel_reserve(&set), reserve);
    }
    // none without a tank or without a genset
    assert!(!fuel(&mut on_genset(&dual()), 10.0));
    assert!(!fuel(&mut Bench::new(&electric(), 0), 10.0));
}

#[test]
fn its_sound_and_its_smoke_follow_the_revolutions_and_the_load() {
    let mut bench = Bench::new(&dual(), 0);
    let set = fitted(&bench);
    let state = genset(&mut bench);
    assert_eq!((state.sound_rpm(), state.sound_share(&set)), (0.0, 0.0));
    state.revolutions = set.idle_revolutions;
    assert_near(state.sound_rpm(), 700.0, 1e-9);
    assert_near(state.sound_share(&set), 0.75 * 700.0 / 1800.0, 1e-9);
    (state.revolutions, state.target) = (set.max_revolutions, set.max_revolutions);
    state.output = 520.0;
    assert_near(state.sound_rpm(), 1800.0, 1e-9);
    assert_near(state.sound_share(&set), 1.0, 1e-9);
    // no smoke unless it runs
    assert_eq!(
        (state.smoke_fill(&set), state.smoke_load(&set), state.rise(&set)),
        (0.0, 0.0, 0.0)
    );
    state.active = true;
    assert_near(state.smoke_fill(&set), 0.7, 1e-9);
    assert_near(state.smoke_load(&set), 1.0, 1e-9);
    // speeding up from idle it is darker
    (state.revolutions, state.output) = (set.idle_revolutions, 0.0);
    assert_near(state.rise(&set), 1.0, 1e-9);
    assert_near(state.smoke_fill(&set), 0.55, 1e-9);

    // the smoke of the vehicle is that of a diesel engine
    let mut bench = started(&dual());
    assert!(bench.state().diesel.engine.fill >= 0.2);
    switch(&mut bench, false);
    wait(&mut bench, 1.0, genset_check);
    assert_eq!(bench.state().diesel.engine.fill, 0.0);
}

#[test]
fn a_genset_which_starts_by_itself_passes_the_switch_on() {
    let car = |keys| dual().set("Cntrl", "GensetStart", keys);
    let mut rig = crate::rig::Rig::new();
    let first = car("Automatic").add_to(&mut rig, "first", 1);
    let second = car("Manual").add_to(&mut rig, "second", 0);
    assert!(rig.join_last(super::tests::EVERYTHING));
    rig.vehicle_mut(first).state.cab.active = 1;
    let mut give = |on: bool, wanted: bool| {
        let done = rig
            .fleet
            .with_turn(first, |turn| genset_switch(turn, on, Scope::Consist));
        assert_eq!(done, Some(Ok(false)));
        assert!(!rig.state(first).electrics.genset.enabled);
        assert_eq!(rig.state(second).electrics.genset.enabled, wanted);
    };
    give(true, true);
    give(false, false);
    assert!(rig.state(second).couplers[End::Front].coupled.is_some());
}
