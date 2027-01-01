// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_auxiliaries.cpp, tests/unit/test_controls.cpp, tests/unit/test_line_contactors.cpp, tests/unit/test_field_shunting.cpp
//! The battery, the air of the pantographs and the heating of the train, and the switches of the SU45, on the vehicles of the
//! installation.

use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::{connectors, positions};
use rsz_physics::electrics::battery::nominal_battery_voltage;
use rsz_physics::electrics::heating_check;
use rsz_physics::electrics::pantograph_air::pantograph_pressure_switch_check;
use rsz_physics::electrics::state::PantographAir;
use rsz_physics::types::LampSet;

use crate::common::{
    WHOLE, circuit, closed, full_power, get_going, main_switch, speed, start_up, state, train_of,
    try_to_start, wait_for,
};
use crate::driven::Driven;
use crate::train::{assert_near, changed, real};

fn eu07() -> Option<Driven> {
    let mut eu07 = train_of(vec![real("4e_v1/4e")?]);
    start_up(&mut eu07);
    Some(eu07)
}

/// The voltage of the battery as a share of what it is made for.
fn battery(driven: &Driven) -> f64 {
    let nominal = nominal_battery_voltage(driven.train.vehicle(0).definition());
    state(driven).electrics.low_voltage.battery_voltage / nominal
}

fn converter(driven: &mut Driven, on: bool) {
    driven.cab(C::ConverterSwitch { on, scope: WHOLE });
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_lights_and_the_small_compressor_drain_the_battery_until_nothing_starts() {
    let Some(mut eu07) = eu07() else { return };
    assert_near(battery(&eu07), 1.0, 1e-5);
    converter(&mut eu07, false);
    for (end, lamps) in [(End::Front, LampSet(1 | 2 | 4)), (End::Rear, LampSet(16))] {
        eu07.cab(C::SetLitLights { end, lamps });
    }
    eu07.cab(C::PantographCompressorSwitch { on: true });
    // quickly at first, then slowly
    eu07.drive(30);
    println!("the battery after 30 s: {:.3}", battery(&eu07));
    assert!(battery(&eu07) < 0.83);
    assert!(closed(&eu07));
    eu07.drive(5000);
    println!("the battery after 5000 s more: {:.3}", battery(&eu07));
    assert!(battery(&eu07) < 1.0 / 1.57);
    assert!(!closed(&eu07));
    // and it doesn't start again
    assert!(!try_to_start(&mut eu07, 300));
    assert!(battery(&eu07) < 1.0 / 1.57);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_converter_charges_the_battery_at_once() {
    let Some(mut eu07) = eu07() else { return };
    converter(&mut eu07, false);
    eu07.drive(10);
    let discharged = battery(&eu07);
    assert!(discharged < 0.83);
    converter(&mut eu07, true);
    eu07.drive(10);
    assert_near(battery(&eu07), 1.0, 1e-5);
    // switched off it falls as far at once, and stays there
    main_switch(&mut eu07, false);
    converter(&mut eu07, false);
    eu07.cab(C::BatterySwitch {
        on: false,
        scope: WHOLE,
    });
    eu07.drive(10);
    assert_near(battery(&eu07), discharged, 0.01);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pantographs_on_their_own_air_drop_the_line_breaker_as_it_leaks() {
    let air = |eu07: &Driven| -> PantographAir { state(eu07).electrics.pantograph_air.clone() };
    let Some(mut eu07) = eu07() else { return };
    eu07.cab(C::PantographsToMainReservoir { on: true });
    eu07.drive(30);
    assert!(air(&eu07).pressure_switch);
    eu07.cab(C::PantographsToMainReservoir { on: false });
    eu07.cab(C::PantographCompressorSwitch { on: false });
    eu07.drive(600);
    let least = eu07
        .train
        .vehicle(0)
        .definition()
        .fiz
        .power
        .engine
        .collector()
        .unwrap()
        .min_pressure;
    println!(
        "the pantographs after 600 s: {:.2} bar of {least} bar",
        air(&eu07).pressure
    );
    assert!(air(&eu07).pressure < least);
    assert!(!air(&eu07).pressure_switch);
    assert!(!closed(&eu07));
    // the small compressor stops at 4.8 bar, and arms the switch
    eu07.cab(C::PantographCompressorSwitch { on: true });
    for _ in 0..60 {
        if !air(&eu07).compressor_running {
            break;
        }
        eu07.drive(10);
    }
    assert!(!air(&eu07).compressor_running);
    assert!(air(&eu07).pressure >= 4.6);
    assert!(air(&eu07).pressure_switch);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_locomotive_heats_its_train() {
    let Some(coach) = real("bdhpumn_v3/bdhpumn") else {
        return;
    };
    let mut train = train_of(vec![real("4e_v1/4e").unwrap(), coach.clone(), coach]);
    start_up(&mut train);
    for (on, seconds) in [(true, 30), (false, 10)] {
        train.cab(C::HeatingSwitch { on, scope: WHOLE });
        train.drive(seconds);
        for index in [0, 2] {
            assert_eq!(train.train.state(index).electrics.heating.on, on, "{index}");
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_lamp_of_the_contactors_of_a_diesel_electric_tells_only_that_they_are_open() {
    let lit = |loco: &Driven| {
        let vehicle = loco.train.vehicle(0);
        connectors::line_contactors_lamp_lit(vehicle.definition(), &vehicle.state)
    };
    let main = |loco: &Driven| {
        let vehicle = loco.train.vehicle(0);
        connectors::main_circuit_lamps_enabled(vehicle.definition(), &vehicle.state)
    };
    let Some(definition) = real("su45_v2/301d") else {
        return;
    };
    let mut loco = train_of(vec![definition]);
    start_up(&mut loco);
    get_going(&mut loco);
    wait_for(&mut loco, 120, |loco| !circuit(loco).relays.pressure_switch);
    assert!(closed(&loco) && !circuit(&loco).relays.pressure_switch);
    assert!(!circuit(&loco).contactors.closed && lit(&loco));
    loco.cab(C::IncMainCtrl { speed: 1 });
    loco.drive(3);
    assert!(circuit(&loco).contactors.closed && !lit(&loco));
    loco.cab(C::DecMainCtrl { speed: 1 });
    loco.drive(3);
    assert!(!circuit(&loco).contactors.closed && lit(&loco));

    // opened by too low a pressure in the pipe, on the second position
    for _ in 0..2 {
        loco.cab(C::IncMainCtrl { speed: 1 });
        loco.drive(2);
    }
    assert!(circuit(&loco).contactors.closed);
    loco.train.hold_pipe(0, 2.5);
    loco.drive(10);
    assert!(circuit(&loco).relays.pressure_switch);
    assert!(!circuit(&loco).contactors.closed);
    assert!(lit(&loco) && !main(&loco));
    // with the pressure back they stay open there, and close only on the first
    loco.train.hold_pipe(0, 5.0);
    loco.drive(60);
    assert!(!circuit(&loco).relays.pressure_switch);
    assert!(!circuit(&loco).contactors.closed && lit(&loco));
    loco.cab(C::DecMainCtrl { speed: 1 });
    loco.drive(3);
    assert!(circuit(&loco).contactors.closed && !lit(&loco));
}

/// The SU45 with a coach, its automatic start switched as these keys have it.
fn su45(keys: &[(&str, &str, &str)]) -> Option<Driven> {
    let loco = changed("pkp/su45_v2/301d", keys)?;
    let mut train = train_of(vec![loco, real("bdhpumn_v3/bdhpumn").unwrap()]);
    start_up(&mut train);
    Some(train)
}

fn second(driven: &Driven) -> i32 {
    state(driven).controllers.second
}

/// Two minutes at full power, over 50 km/h, where its relays let in the third stage.
fn run(su45: &mut Driven) {
    get_going(su45);
    full_power(su45, 120);
    let vehicle = su45.train.vehicle(0);
    assert!(positions::is_max_power(vehicle.definition(), &vehicle.state));
    assert!(circuit(su45).contactors.closed);
    println!("SU45: {:.1} km/h", speed(su45));
    assert!(speed(su45) > 50.0);
    assert_eq!(second(su45), 0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_switch_of_the_field_shunting_lets_the_relays_of_the_su45_work() {
    let keys = [
        ("Cntrl.", "AutoRelay", "Optional"),
        ("Cntrl.", "FieldShuntSwitch", "Yes"),
    ];
    let Some(mut su45) = su45(&keys) else { return };
    let switch = |su45: &mut Driven, on| su45.cab(C::AutoRelaySwitch { on });
    // the driver put it on as he got the locomotive ready
    assert!(state(&su45).controllers.auto_relay);
    assert!(switch(&mut su45, false));
    run(&mut su45);
    assert!(!su45.cab(C::IncScndCtrl { speed: 1 }));
    su45.drive(1);
    assert_eq!(second(&su45), 0);
    assert!(switch(&mut su45, true));
    su45.drive(30);
    assert_eq!(
        second(&su45),
        su45.train.vehicle(0).definition().fiz.control.second_positions
    );
    // off on the way, the shunting drops
    assert!(switch(&mut su45, false));
    su45.drive(1);
    assert_eq!(second(&su45), 0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_that_switch_the_driver_shunts_with_the_automatic_start_off() {
    let Some(mut su45) = su45(&[("Cntrl.", "AutoRelay", "Optional")]) else {
        return;
    };
    assert!(!state(&su45).controllers.auto_relay);
    run(&mut su45);
    assert!(su45.cab(C::IncScndCtrl { speed: 1 }));
    su45.drive(1);
    assert_eq!(second(&su45), 1);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pressure_switch_of_the_pantographs_locks_the_heating_of_a_unit() {
    // in the original since eu07/maszyna#620
    let mut cars = Vec::new();
    for car in ["pkp/elf_v1/21we-a", "pkp/elf_v1/21we-b", "pkp/elf_v1/21we-c"] {
        let Some(definition) = changed(car, &[]) else {
            return;
        };
        cars.push(definition);
    }
    let mut elf = train_of(cars);
    start_up(&mut elf);
    elf.cab(C::HeatingSwitch {
        on: true,
        scope: WHOLE,
    });
    // till the main reservoir is over the 4.6 bar which prime the switch
    elf.train.run(10.0);
    assert!(state(&elf).electrics.heating.on);
    assert!(state(&elf).electrics.pantograph_air.pressure_switch);

    // the air gone, the switch trips
    elf.train.vehicle_mut(0).state.electrics.pantograph_air.pressure = 0.0;
    elf.train.turn(0, |turn| {
        pantograph_pressure_switch_check(turn);
        heating_check(turn, 0.01);
    });
    let electrics = &state(&elf).electrics;
    assert!(electrics.pantograph_air.pressure_lock);
    // its switch stays as the driver left it
    assert_eq!((electrics.heating.on, electrics.heating.allowed), (false, true));

    // the pipe of the main reservoir fills the pantographs again, which takes the lock off
    elf.train.run(1.0);
    assert!(!state(&elf).electrics.pantograph_air.pressure_lock);
    assert!(state(&elf).electrics.heating.on);
}
