// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_mains_before_pantographs.cpp, tests/unit/test_pressure_switch.cpp
//! The line breaker, the pantographs and the pressure switch of the EP05, whose pantographs go up only through the closed line
//! breaker, on the locomotive of the installation.

use std::ops::{Deref, DerefMut};

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::connectors;
use rsz_physics::electrics;
use rsz_physics::types::Operation::{Disable, Enable};
use rsz_physics::types::Relays;

use crate::common::{
    WHOLE, WIRE, circuit, closed, current, main_switch, pantograph, start_up, state, to_zero, wait_for,
};
use crate::driven::Driven;
use crate::train::{FULL_LEVER, assert_near, changed};

/// The pressure in the pipe taken for an emergency application \[bar\]: under the 2.8 bar of the last service position, over
/// what is left in a vented pipe.
const EMERGENCY: (&str, &str, &str) = ("Cntrl.", "EmergencyBrakeMainOff", "2.5");
const PIPE_ALONE: (&str, &str, &str) = ("Engine:", "PressureSwitchBrakeCylinder", "No");
const PANTOGRAPHS_FIRST: (&str, &str, &str) = ("Cntrl.", "PantRequiresMain", "No");
const BREAKER_FIRST: (&str, &str, &str) = ("Cntrl.", "PantRequiresMain", "Yes");
/// Under what the locomotive works on, 1900 V.
const WEAK: f64 = 1000.0;

type Change = (&'static str, &'static str, &'static str);

/// The locomotive with its driver.
struct Loco {
    driven: Driven,
    /// The pressure its main reservoir is kept at \[bar\], unless that is left to the compressor.
    reservoir: Option<f64>,
}

impl Loco {
    /// Goes on without the driver, for a time \[s\].
    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / self.train.dt).round() as u64 {
            if let Some(pressure) = self.reservoir {
                let vehicle = self.driven.train.vehicle_mut(0);
                let volume = vehicle.definition().fiz.air.main_reservoir_volume;
                vehicle.state.air.supply.compressed_volume = pressure * volume;
            }
            self.driven.train.step();
        }
    }
}

impl Deref for Loco {
    type Target = Driven;
    fn deref(&self) -> &Driven {
        &self.driven
    }
}

impl DerefMut for Loco {
    fn deref_mut(&mut self) -> &mut Driven {
        &mut self.driven
    }
}

fn ep05(changes: &[Change]) -> Option<Loco> {
    let mut driven = Driven::alone(changed("pkp/ep05_v2/ep05", changes)?);
    driven.train.rig.voltage = WIRE;
    Some(Loco {
        driven,
        reservoir: None,
    })
}

/// The battery and the cab on, a direction, the relays reset, the pantographs on the air of the main reservoir.
fn prepare(loco: &mut Loco) {
    loco.reservoir = Some(6.0);
    loco.cab(C::PantographsToMainReservoir { on: true });
    loco.cab(C::BatterySwitch {
        on: true,
        scope: WHOLE,
    });
    loco.cab(C::CabActivisation { enforce: false });
    loco.forward();
    loco.run(2.0);
    let relays = Relays(Relays::MAIN_GROUND.0 | Relays::MOTOR_OVERLOAD.0 | Relays::CONVERTER_PRIMARY.0);
    loco.cab(C::RelayReset { relays, scope: WHOLE });
    loco.run(2.0);
}

fn raise(loco: &mut Loco) {
    loco.cab(C::OperatePantographsValve {
        operation: Enable,
        scope: WHOLE,
    });
    pantograph(loco, End::Rear, Enable);
    loco.run(5.0);
}

fn is_up(loco: &Driven) -> bool {
    state(loco).electrics.pantographs[End::Rear].active
}

fn supply(loco: &Driven) -> f64 {
    state(loco).electrics.pantograph_circuit.supply_voltage
}

fn close(loco: &mut Loco) {
    main_switch(loco, true);
    loco.run(2.0);
}

/// What the main reservoir gains over a time \[bar\]: the compressor adds some 0.07 bar a second.
fn gain(loco: &mut Loco, seconds: f64) -> f64 {
    let volume = loco.train.vehicle(0).definition().fiz.air.main_reservoir_volume;
    let before = state(loco).air.supply.compressed_volume;
    loco.run(seconds);
    (state(loco).air.supply.compressed_volume - before) / volume
}

/// The main circuit has its voltage; the converter, its 110 V and the compressor on it run.
fn auxiliaries(loco: &mut Loco) -> [bool; 4] {
    let powered = loco.train.turn(0, |turn| electrics::main_circuit_powered(turn));
    let state = state(loco);
    let electrics = &state.electrics;
    [
        powered,
        electrics.converter.running,
        electrics.low_voltage.power_110v,
        state.air.supply.compressor.running,
    ]
}

/// Started up as the driver does it, its brakes released until the pressure switch lets go.
fn get_ready(loco: &mut Loco) {
    start_up(loco);
    loco.release_brakes();
    loco.drive(20);
    wait_for(loco, 120, |loco| !circuit(loco).relays.pressure_switch);
    assert!(!circuit(loco).relays.pressure_switch);
    assert!(closed(loco) && is_up(loco));
}

/// The master controller to a position, a notch a second, the camshaft following it.
fn notch_up(loco: &mut Loco, position: i32) {
    while state(loco).controllers.main < position && loco.cab(C::IncMainCtrl { speed: 1 }) {
        loco.drive(1);
    }
    loco.drive(2);
    assert_eq!(state(loco).controllers.main, position);
}

fn under_power(changes: &[Change]) -> Option<Loco> {
    let mut loco = ep05(changes)?;
    get_ready(&mut loco);
    notch_up(&mut loco, 5);
    assert_eq!(state(&loco).controllers.main_actual, 5);
    assert!(circuit(&loco).contactors.closed);
    assert!(current(&loco) > 10.0);
    Some(loco)
}

/// The motors are cut off: the contactors open and no current.
fn assert_cut_off(loco: &Driven) {
    assert!(!circuit(loco).contactors.closed);
    assert_eq!(current(loco), 0.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn elsewhere_the_line_breaker_needs_the_voltage_of_the_pantographs() {
    let Some(mut loco) = ep05(&[PANTOGRAPHS_FIRST]) else {
        return;
    };
    prepare(&mut loco);
    close(&mut loco);
    assert!(!closed(&loco));
    raise(&mut loco);
    assert!(is_up(&loco));
    assert_near(supply(&loco), WIRE, 1e-5);
    close(&mut loco);
    assert!(closed(&loco));
    // the pantographs stay up with the line breaker open, and it opens without voltage
    main_switch(&mut loco, false);
    loco.run(2.0);
    assert!(is_up(&loco));
    close(&mut loco);
    assert!(closed(&loco));
    pantograph(&mut loco, End::Rear, Disable);
    loco.run(2.0);
    assert!(!closed(&loco));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn here_the_pantographs_rise_only_through_the_closed_line_breaker() {
    let Some(mut loco) = ep05(&[BREAKER_FIRST]) else {
        return;
    };
    prepare(&mut loco);
    raise(&mut loco);
    assert!(!is_up(&loco));
    assert_eq!(supply(&loco), 0.0);
    // it closes without voltage, and the pantograph rises through it
    close(&mut loco);
    assert!(closed(&loco));
    raise(&mut loco);
    assert!(is_up(&loco) && closed(&loco));
    assert_near(supply(&loco), WIRE, 1e-5);
    // opened, it drops the pantograph
    main_switch(&mut loco, false);
    loco.run(2.0);
    assert!(!closed(&loco) && !is_up(&loco));
    assert_eq!(supply(&loco), 0.0);
    // a pantograph lowered leaves it closed
    close(&mut loco);
    raise(&mut loco);
    assert!(is_up(&loco));
    pantograph(&mut loco, End::Rear, Disable);
    loco.run(5.0);
    assert!(!is_up(&loco) && closed(&loco));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn it_still_needs_the_battery_and_the_driver_gets_it_ready() {
    let Some(mut cold) = ep05(&[BREAKER_FIRST]) else {
        return;
    };
    cold.reservoir = Some(6.0);
    cold.run(2.0);
    close(&mut cold);
    assert!(!closed(&cold));
    let mut loco = ep05(&[BREAKER_FIRST]).unwrap();
    start_up(&mut loco);
    assert!(closed(&loco) && loco.is_ready());
    assert_near(supply(&loco), WIRE, 1e-5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_converter_and_the_compressor_wait_for_the_voltage() {
    for way in ["lowered", "dead", "weak"] {
        let Some(mut loco) = ep05(&[BREAKER_FIRST]) else {
            return;
        };
        prepare(&mut loco);
        close(&mut loco);
        assert!(closed(&loco));
        loco.cab(C::ConverterSwitch {
            on: true,
            scope: WHOLE,
        });
        loco.cab(C::CompressorSwitch {
            on: true,
            scope: WHOLE,
        });
        loco.reservoir = None;
        // closed on the battery, the pantographs down: there is nothing to run them on
        assert!(gain(&mut loco, 20.0) < 0.01);
        assert!(closed(&loco));
        assert_eq!(auxiliaries(&mut loco), [false; 4]);
        raise(&mut loco);
        assert!(gain(&mut loco, 10.0) > 0.1);
        assert_eq!(auxiliaries(&mut loco), [true; 4]);
        // the voltage gone they stop, behind the line breaker which stays closed
        match way {
            "lowered" => pantograph(&mut loco, End::Rear, Disable),
            "dead" => loco.train.rig.voltage = 0.0,
            _ => loco.train.rig.voltage = WEAK,
        }
        loco.run(5.0);
        assert!(gain(&mut loco, 10.0) < 0.01, "{way}");
        assert!(closed(&loco));
        assert_eq!(auxiliaries(&mut loco), [false; 4], "{way}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn whatever_the_main_circuit_feeds_waits_for_the_voltage() {
    for (voltage, runs) in [(WEAK, false), (WIRE, true)] {
        let Some(mut loco) = ep05(&[BREAKER_FIRST, ("Brake:", "CompressorPower", "Main")]) else {
            return;
        };
        prepare(&mut loco);
        close(&mut loco);
        loco.cab(C::CompressorSwitch {
            on: true,
            scope: WHOLE,
        });
        loco.cab(C::MotorBlowersSwitch {
            on: true,
            end: End::Front,
            scope: WHOLE,
        });
        loco.train.vehicle_mut(0).state.traction.resistor_fans_forced = true;
        loco.cab(C::HeatingSwitch {
            on: true,
            scope: WHOLE,
        });
        loco.reservoir = None;
        let works = |loco: &Driven| {
            let state = state(loco);
            let traction = &state.traction;
            [
                state.air.supply.compressor.running,
                traction.blowers[End::Front].active,
                traction.resistor_fan_revolutions > 0.0,
                state.electrics.heating.on,
            ]
        };
        assert!(gain(&mut loco, 10.0) < 0.01);
        assert_eq!(works(&loco), [false; 4]);
        loco.train.rig.voltage = voltage;
        raise(&mut loco);
        assert_near(supply(&loco), voltage, 1e-5);
        assert_eq!(gain(&mut loco, 10.0) > 0.1, runs);
        assert!(closed(&loco));
        assert_eq!(works(&loco), [runs; 4], "{voltage} V");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn elsewhere_too_low_a_voltage_opens_the_line_breaker() {
    let Some(mut loco) = ep05(&[PANTOGRAPHS_FIRST]) else {
        return;
    };
    prepare(&mut loco);
    raise(&mut loco);
    close(&mut loco);
    loco.cab(C::ConverterSwitch {
        on: true,
        scope: WHOLE,
    });
    loco.cab(C::CompressorSwitch {
        on: true,
        scope: WHOLE,
    });
    loco.reservoir = None;
    assert!(gain(&mut loco, 10.0) > 0.1);
    assert_eq!(auxiliaries(&mut loco), [true; 4]);
    loco.train.rig.voltage = WEAK;
    loco.run(5.0);
    assert!(!closed(&loco));
    assert_eq!(auxiliaries(&mut loco), [false; 4]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_voltage_gone_the_contactors_open_and_the_start_begins_anew() {
    for back_to in [0, 1] {
        let Some(mut loco) = under_power(&[BREAKER_FIRST]) else {
            return;
        };
        loco.train.rig.voltage = 0.0;
        loco.drive(3);
        assert!(closed(&loco) && is_up(&loco));
        assert!(!circuit(&loco).relays.undervoltage_holds);
        assert_cut_off(&loco);
        // the voltage back, the controller where it was: the camshaft has gone down to zero and stays there
        loco.train.rig.voltage = WIRE;
        loco.drive(10);
        assert_eq!(state(&loco).controllers.main, 5);
        assert!(closed(&loco) && state(&loco).electrics.converter.running);
        assert!(!circuit(&loco).relays.undervoltage_holds);
        assert_eq!(state(&loco).controllers.main_actual, 0);
        assert_cut_off(&loco);
        // back at zero, or at the first position, where the contactors close on a start
        while state(&loco).controllers.main > back_to && loco.cab(C::DecMainCtrl { speed: 1 }) {}
        assert_eq!(state(&loco).controllers.main, back_to);
        loco.drive(2);
        assert!(circuit(&loco).relays.undervoltage_holds);
        assert_eq!(circuit(&loco).contactors.closed, back_to == 1);
        if back_to == 1 {
            assert_eq!(state(&loco).controllers.main_actual, 1);
            continue;
        }
        for _ in 0..3 {
            loco.cab(C::IncMainCtrl { speed: 1 });
            loco.drive(2);
        }
        assert!(circuit(&loco).contactors.closed);
        assert_eq!(state(&loco).controllers.main_actual, 3);
        assert!(current(&loco) > 10.0);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn elsewhere_the_line_breaker_opens_with_the_voltage_and_stays_open() {
    let Some(mut loco) = under_power(&[PANTOGRAPHS_FIRST]) else {
        return;
    };
    loco.train.rig.voltage = 0.0;
    loco.drive(3);
    assert!(!closed(&loco));
    assert_cut_off(&loco);
    loco.train.rig.voltage = WIRE;
    loco.drive(10);
    assert!(!closed(&loco));
    assert_eq!(state(&loco).controllers.main_actual, 0);
    assert_cut_off(&loco);
}

/// The independent brake in full: 3.8 bar in the cylinders of the locomotive.
fn apply_independent(loco: &mut Loco) {
    loco.cab(C::IncLocalBrakeLevel { speed: FULL_LEVER });
    loco.drive(20);
    assert_near(loco.cylinder(0), 3.8, 0.03);
    assert!(loco.train.pipe(0) > 4.8);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pressure_switch_watches_the_cylinders_unless_told_not_to() {
    let lamps = |loco: &Driven| {
        let vehicle = loco.train.vehicle(0);
        connectors::main_circuit_lamps_enabled(vehicle.definition(), &vehicle.state)
    };
    let Some(mut loco) = ep05(&[]) else { return };
    get_ready(&mut loco);
    apply_independent(&mut loco);
    assert!(circuit(&loco).relays.pressure_switch && !lamps(&loco));
    notch_up(&mut loco, 3);
    assert_cut_off(&loco);
    assert!(closed(&loco) && is_up(&loco));

    let mut loco = ep05(&[PIPE_ALONE]).unwrap();
    get_ready(&mut loco);
    apply_independent(&mut loco);
    assert!(!circuit(&loco).relays.pressure_switch && lamps(&loco));
    notch_up(&mut loco, 3);
    assert!(circuit(&loco).contactors.closed);
    assert_eq!(state(&loco).controllers.main_actual, 3);
    println!(
        "{:.0} A with 3.8 bar in the cylinders on position 3",
        current(&loco)
    );
    assert!(current(&loco) > 100.0);
    assert_near(loco.cylinder(0), 3.8, 0.03);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_cylinders_the_pipe_still_cuts_the_motors_off() {
    for (position, seconds, pressures) in [
        (HandlePosition::FullService, 15, 3.0..3.6),
        (HandlePosition::Emergency, 10, 0.0..1.0),
    ] {
        let Some(mut loco) = under_power(&[PIPE_ALONE]) else {
            return;
        };
        loco.brake(position, seconds);
        assert!(
            pressures.contains(&loco.train.pipe(0)),
            "{} bar",
            loco.train.pipe(0)
        );
        assert!(circuit(&loco).relays.pressure_switch);
        assert_cut_off(&loco);
        // nothing else lets go without the other key
        assert!(closed(&loco) && is_up(&loco));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_emergency_brake_under_power_opens_the_line_breaker() {
    // with the handle and with the emergency brake of the train
    for handle in [true, false] {
        let Some(mut loco) = under_power(&[PIPE_ALONE, EMERGENCY]) else {
            return;
        };
        if handle {
            loco.train.handle_to(0, HandlePosition::Emergency);
        } else {
            loco.cab(C::AlarmChainSwitch { on: true });
        }
        loco.drive(10);
        assert!(loco.train.pipe(0) < 2.5);
        assert_eq!(state(&loco).controllers.main, 5);
        assert!(!closed(&loco) && !is_up(&loco));
        assert_eq!(supply(&loco), 0.0);
        assert_cut_off(&loco);
        // it doesn't close again while the controller is where it was
        main_switch(&mut loco, true);
        loco.drive(2);
        assert!(!closed(&loco) && !is_up(&loco));
    }
    // where the pantographs don't hang on it they stay up
    let mut loco = under_power(&[PIPE_ALONE, EMERGENCY, PANTOGRAPHS_FIRST]).unwrap();
    loco.brake(HandlePosition::Emergency, 10);
    assert!(!closed(&loco) && is_up(&loco));
    assert_near(supply(&loco), WIRE, 1e-5);
    assert_cut_off(&loco);
    // and without the key nothing opens
    let mut loco = under_power(&[]).unwrap();
    loco.brake(HandlePosition::Emergency, 10);
    assert!(closed(&loco) && is_up(&loco));
    assert!(circuit(&loco).relays.pressure_switch);
    assert_cut_off(&loco);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_emergency_brake_without_power_or_a_service_one_leaves_it_closed() {
    let Some(mut loco) = under_power(&[PIPE_ALONE, EMERGENCY]) else {
        return;
    };
    to_zero(&mut loco);
    loco.drive(2);
    loco.brake(HandlePosition::Emergency, 10);
    assert!(loco.train.pipe(0) < 1.0);
    assert!(closed(&loco) && is_up(&loco));
    // the controller moved with the pipe empty is the same as the brake applied with it moved
    loco.cab(C::IncMainCtrl { speed: 1 });
    loco.drive(2);
    assert!(!closed(&loco) && !is_up(&loco));

    // the last service position of the FV4a, 2.8 bar in the pipe
    let mut loco = under_power(&[PIPE_ALONE, EMERGENCY]).unwrap();
    loco.train.handle(0, 5.0);
    let mut lowest = loco.train.pipe(0);
    for _ in 0..60 {
        loco.drive(1);
        lowest = lowest.min(loco.train.pipe(0));
    }
    println!("{lowest:.2} bar of the last service position");
    assert!(lowest > 2.5 && lowest < 3.0);
    assert!(closed(&loco) && is_up(&loco));
    assert_cut_off(&loco);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn after_an_emergency_brake_the_driver_gets_it_going_again() {
    let Some(mut loco) = under_power(&[PIPE_ALONE, EMERGENCY]) else {
        return;
    };
    loco.brake(HandlePosition::Emergency, 10);
    assert!(!closed(&loco) && !is_up(&loco));
    assert!(state(&loco).electrics.pantographs[End::Rear].valve.enabled);
    // with the pipe still empty; the pantograph rises with the line breaker
    start_up(&mut loco);
    assert_eq!(state(&loco).controllers.main, 0);
    assert!(closed(&loco) && is_up(&loco));
    assert!(loco.train.pipe(0) < 2.5);
    loco.drive(30);
    assert!(closed(&loco) && is_up(&loco));
    loco.release_brakes();
    for _ in 0..180 {
        if !circuit(&loco).relays.pressure_switch {
            break;
        }
        let on = loco.train.pipe(0) < 3.0;
        loco.cab(C::BrakeReleaser { on });
        loco.drive(1);
    }
    loco.cab(C::BrakeReleaser { on: false });
    assert!(!circuit(&loco).relays.pressure_switch);
    notch_up(&mut loco, 3);
    assert!(closed(&loco) && circuit(&loco).contactors.closed);
    assert!(current(&loco) > 10.0);
}
