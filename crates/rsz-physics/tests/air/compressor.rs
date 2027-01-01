// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_compressor.cpp, tests/unit/test_equipment_faults.cpp
//! The compressor: its start some time after its power, its governor, its valve, its switch, its programmer.

use rsz_physics::VehicleCommand;
use rsz_physics::air::compressor_check;
use rsz_physics::types::{Faults, Scope};
use rsz_vehicle_def::fiz::Couplings;

use crate::train::{Text, Train, assert_near};

const STEP: f64 = 0.01;

/// A wagon with a compressor which starts by itself and gets its power from the main circuit, a governor from 6.5 to 8 bar and
/// an empty main reservoir of 1 m3.
fn text(delay: f64) -> Text {
    let text = Text::wagon()
        .set("Brake:", "Vv", 1.0)
        .set("Brake:", "MinCP", 6.5)
        .set("Brake:", "MaxCP", 8.0)
        .set("Brake:", "CompressorSpeed", 0.01)
        .set("Brake:", "CompressorPower", "Main")
        .set("Cntrl.", "CompressorStart", "Automatic");
    if delay > 0.0 {
        text.set("Brake:", "CompressorStartDelay", delay)
    } else {
        text
    }
}

fn put_down(text: &Text) -> Train {
    let mut train = Train::of(text.read());
    let state = &mut train.vehicle_mut(0).state;
    state.air.supply.compressed_volume = 0.0;
    state.body.since_switching = 10.0; // nothing was switched lately
    train
}

/// Lets the compressor alone go on for a time, with the main circuit as it is.
fn run(train: &mut Train, seconds: f64) {
    for _ in 0..(seconds / STEP).round() as u64 {
        train.vehicle_mut(0).state.body.since_switching += STEP;
        train.turn(0, |turn| compressor_check(turn, STEP));
    }
}

fn power(train: &mut Train, on: bool) {
    train.vehicle_mut(0).state.traction.main.line_breaker.closed = on;
}

fn works(train: &Train) -> bool {
    train.air(0).supply.compressor.running
}

fn fill(train: &mut Train, air: f64) {
    train.vehicle_mut(0).state.air.supply.compressed_volume = air;
}

#[test]
fn it_starts_with_its_power() {
    let mut train = put_down(&text(0.0));
    run(&mut train, 1.0);
    assert!(!works(&train));

    power(&mut train, true);
    run(&mut train, STEP);
    assert!(works(&train));
}

#[test]
fn it_starts_the_delay_after_its_power() {
    let mut train = put_down(&text(5.0));
    power(&mut train, true);
    run(&mut train, 4.9);
    assert!(!works(&train));
    assert_near(train.air(0).supply.main_reservoir_pressure, 0.0, 1e-5);

    run(&mut train, 0.2);
    assert!(works(&train));
    run(&mut train, 10.0);
    assert!(train.air(0).supply.main_reservoir_pressure > 0.0);
}

#[test]
fn the_delay_starts_over_once_the_power_is_gone() {
    let mut train = put_down(&text(5.0));
    power(&mut train, true);
    run(&mut train, 10.0);
    assert!(works(&train));

    power(&mut train, false);
    run(&mut train, 1.0);
    assert!(!works(&train));

    power(&mut train, true);
    run(&mut train, 4.9);
    assert!(!works(&train));
    run(&mut train, 0.2);
    assert!(works(&train));
}

#[test]
fn an_engine_stopped_before_the_delay_passed_counts_the_whole_of_it_again() {
    let mut train = put_down(&text(30.0));
    power(&mut train, true);
    run(&mut train, 20.0);
    assert!(!works(&train));

    power(&mut train, false);
    run(&mut train, 1.0);
    power(&mut train, true);
    run(&mut train, 15.0);
    assert!(!works(&train));

    run(&mut train, 15.1);
    assert!(works(&train));
}

#[test]
fn one_on_the_low_voltage_waits_for_that() {
    let mut train = put_down(&text(5.0).without("Brake:", "CompressorPower"));
    power(&mut train, true); // which alone doesn't feed it
    run(&mut train, 10.0);
    assert!(!works(&train));

    train.vehicle_mut(0).state.electrics.low_voltage.power_110v = true;
    run(&mut train, 4.9);
    assert!(!works(&train));
    run(&mut train, 0.2);
    assert!(works(&train));
}

#[test]
fn the_governor_stops_it_over_the_top_and_starts_it_under_the_bottom() {
    let mut train = put_down(&text(0.0));
    power(&mut train, true);
    fill(&mut train, 8.5);
    run(&mut train, STEP);
    assert!(train.air(0).supply.compressor.governor_locked);
    assert!(!works(&train));

    // between the two it stays as it was
    fill(&mut train, 7.0);
    run(&mut train, 1.0);
    assert!(!works(&train));
    fill(&mut train, 6.4);
    run(&mut train, STEP);
    assert!(works(&train));
    fill(&mut train, 7.0);
    run(&mut train, 1.0);
    assert!(works(&train));
}

#[test]
fn without_a_governor_the_air_over_the_top_is_let_out() {
    let mut train = put_down(&text(0.0).set("Brake:", "MinCP", 8.0));
    power(&mut train, true);
    fill(&mut train, 8.5);
    run(&mut train, STEP);
    assert!(works(&train));
    assert!(train.air(0).supply.compressed_volume < 8.5 * 0.81);
}

#[test]
fn the_delay_holds_one_switched_on_by_hand_too() {
    let mut train = put_down(&text(30.0).set("Cntrl.", "CompressorStart", "Manual"));
    let switch = |on| VehicleCommand::CompressorSwitch {
        on,
        scope: Scope::Consist,
    };
    assert!(train.command(0, switch(true)));
    assert!(!train.command(0, switch(true)));
    power(&mut train, true);
    run(&mut train, 29.9);
    assert!(!works(&train));
    run(&mut train, 0.2);
    assert!(works(&train));

    assert!(train.command(0, switch(false)));
    run(&mut train, STEP);
    assert!(!works(&train));
}

#[test]
fn one_which_starts_by_itself_has_no_switch() {
    let mut train = put_down(&text(0.0));
    let on = VehicleCommand::CompressorSwitch {
        on: true,
        scope: Scope::Consist,
    };
    assert!(!train.command(0, on));
    assert!(!train.air(0).supply.compressor.allowed);
}

#[test]
fn the_delay_is_read_from_the_section_of_the_brake() {
    let delay = |section: &str| {
        let definition = Text::wagon().set(section, "CompressorStartDelay", 30).read();
        definition.fiz.air.compressor.start_delay
    };
    assert_near(delay("Brake:"), 30.0, 1e-5);
    assert_near(delay("Cntrl."), 0.0, 1e-5);
}

#[test]
fn a_fault_moves_its_pressures_out_of_reach_and_back() {
    let mut train = put_down(&text(0.0));
    power(&mut train, true);
    let set = |faults| VehicleCommand::SetEquipmentFaults { faults };
    train.command(0, set(Faults::COMPRESSOR));
    run(&mut train, 1.0);
    assert!(!works(&train));
    train.command(0, set(Faults::default()));
    run(&mut train, STEP);
    assert!(works(&train));
}

#[test]
fn a_main_reservoir_lets_the_air_over_its_valve_out() {
    let text = text(0.0)
        .set("Brake:", "MaxEVP", 8.0)
        .set("Brake:", "MinEVP", 7.5)
        .set("Brake:", "EVArea", 0.001);
    let mut train = put_down(&text);
    fill(&mut train, 9.0);
    // the pressure it opens by is that of the step before
    run(&mut train, 2.0 * STEP);
    assert!(train.brakes(0).emergency_valve.open);
    run(&mut train, 60.0);
    assert!(!train.brakes(0).emergency_valve.open);
    let left = train.air(0).supply.compressed_volume;
    assert!(left < 7.5 && left > 7.4, "{left}");
}

#[test]
fn the_compressors_of_a_unit_stop_with_the_governor_of_the_next_one() {
    let mut train = put_down(&text(0.0));
    train.add(
        text(0.0).read(),
        0,
        Couplings::COUPLER.with(Couplings::PERMANENT),
        0.0,
    );
    power(&mut train, true);
    fill(&mut train, 7.0);
    train.vehicle_mut(1).state.air.supply.compressor.governor_locked = true;
    run(&mut train, 1.0);
    assert!(!works(&train));
    train.vehicle_mut(1).state.air.supply.compressor.governor_locked = false;
    run(&mut train, STEP);
    assert!(works(&train));
}

// the second compressor of MinCP2: tests/unit/test_second_compressor.cpp

/// A governor from 8.3 to 10.2 bar and a second compressor, or none (0).
fn two(second: f64) -> Text {
    text(0.0)
        .set("Brake:", "MinCP", 8.3)
        .set("Brake:", "MaxCP", 10.2)
        .set("Brake:", "CompressorSpeed", 0.03)
        .set("Brake:", "MinCP2", second)
}

/// It put down with so much in the reservoir and its power on.
fn two_at(text: &Text, pressure: f64) -> Train {
    let mut train = put_down(text);
    power(&mut train, true);
    fill(&mut train, pressure);
    train
}

fn second_works(train: &Train) -> bool {
    train.air(0).supply.compressor.second_running
}

#[test]
fn under_its_pressure_the_second_compressor_helps_the_first_one() {
    for (pressure, times) in [(7.4, 2.0), (7.6, 1.0)] {
        // the pressure gained over a second
        let gain = |second: f64| {
            let mut train = two_at(&two(second), pressure);
            run(&mut train, STEP);
            let before = train.air(0).supply.compressed_volume;
            run(&mut train, 1.0);
            let gained = train.air(0).supply.compressed_volume - before;
            (gained, second_works(&train))
        };
        let (single, alone) = gain(0.0);
        assert!(single > 0.0 && !alone);
        let (both, helps) = gain(7.5);
        assert!((both / single - times).abs() < 0.1, "{both} and {single}");
        assert_eq!(helps, times > 1.5);
    }
}

#[test]
fn both_compressors_work_until_the_governor_stops_them() {
    let mut train = two_at(&two(7.5), 7.0);
    run(&mut train, STEP);
    for _ in 0..60_000 {
        if !works(&train) {
            break;
        }
        assert!(second_works(&train));
        run(&mut train, STEP);
    }
    assert_near(train.air(0).supply.main_reservoir_pressure, 10.2, 0.01);
    assert!(!second_works(&train));
    // then one starts again
    fill(&mut train, 8.0);
    run(&mut train, STEP);
    assert!(works(&train) && !second_works(&train));
}

#[test]
fn the_second_compressor_stops_over_the_top_where_the_first_one_goes_on() {
    // one driven by the engine, and one without a hysteresis
    for (supply, least) in [("Engine", 8.3), ("Main", 10.2)] {
        let text = two(7.5)
            .set("Brake:", "CompressorPower", supply)
            .set("Brake:", "MinCP", least);
        let mut train = two_at(&text, 7.0);
        run(&mut train, STEP);
        assert!(second_works(&train), "{supply}");
        fill(&mut train, 10.3);
        run(&mut train, STEP);
        assert!(!second_works(&train), "{supply}");
        fill(&mut train, 8.0);
        run(&mut train, STEP);
        assert!(works(&train) && !second_works(&train), "{supply}");
    }
}

/// A vehicle whose compressor runs from the 110 V of the converter, which starts with the main circuit after a while of its own.
fn on_the_converter(converter_delay: f64, compressor_delay: f64) -> Train {
    let text = Text::wagon()
        .set("Param.", "PWR", 370)
        .set("Light:", "Light", "Generator")
        .set("Light:", "LMaxVoltage", 110)
        .set("Brake:", "Vv", 0.6)
        .set("Brake:", "MinCP", 6.5)
        .set("Brake:", "MaxCP", 8.0)
        .set("Brake:", "CompressorSpeed", 0.003)
        .set("Brake:", "CompressorPower", "Converter")
        .set("Brake:", "CompressorStartDelay", compressor_delay)
        .set("Cntrl.", "CompressorStart", "Automatic")
        .set("Cntrl.", "ConverterStart", "Automatic")
        .set("Cntrl.", "ConverterStartDelay", converter_delay);
    Train::of(text.read())
}

fn has_110v(train: &Train) -> bool {
    train.state(0).electrics.low_voltage.power_110v
}

#[test]
fn on_the_converter_it_waits_for_that_to_start() {
    let mut train = on_the_converter(30.0, 0.0);
    train.run(1.0);
    assert!(!has_110v(&train));
    power(&mut train, true);
    train.run(25.0);
    assert!(!has_110v(&train) && !works(&train));
    train.run(10.0);
    assert!(has_110v(&train) && works(&train));
}

#[test]
fn on_the_converter_its_own_delay_counts_from_the_voltage() {
    let mut train = on_the_converter(20.0, 10.0);
    train.run(1.0);
    power(&mut train, true);
    train.run(25.0);
    assert!(has_110v(&train) && !works(&train));
    train.run(10.0);
    assert!(works(&train));
}

#[test]
fn a_fault_holds_where_the_pressures_follow_the_cab_too() {
    let by_cab = text(0.0)
        .set("Brake:", "MinCP_B", 7.0)
        .set("Brake:", "MaxCP_B", 9.0);
    let mut train = put_down(&by_cab);
    power(&mut train, true);
    let set = |faults| VehicleCommand::SetEquipmentFaults { faults };
    train.vehicle_mut(0).state.cab.active = 1;
    run(&mut train, STEP);
    assert_eq!(train.air(0).supply.compressor.max_pressure, 8.0);
    train.command(0, set(Faults::COMPRESSOR));
    for cab in [1, 0, -1] {
        train.vehicle_mut(0).state.cab.active = cab;
        run(&mut train, 1.0);
        assert!(!works(&train), "{cab}");
    }
    // repaired, it works at the pressures of the cab again
    train.command(0, set(Faults::default()));
    run(&mut train, STEP);
    let compressor = &train.air(0).supply.compressor;
    assert!(compressor.running);
    assert_eq!((compressor.min_pressure, compressor.max_pressure), (7.0, 9.0));
}
