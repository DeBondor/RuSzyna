// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_line_contactors_interlock.cpp
//! The line contactors interlocked with the fans of the motors, on the locomotives of the installation. What each kind of
//! interlock asks for is tested in `src/controllers/tests.rs`.

use rsz_brakes::HandlePosition;
use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::connectors;

use crate::common::{
    WHOLE, WIRE, circuit, closed, current, speed, start_up, state, to_zero, train_of, wait_for,
};
use crate::driven::Driven;
use crate::train::{assert_near, changed};

/// An EU07 which waits for its fans, which start with the speed and run on for a while.
fn eu07(start: &str) -> Option<Driven> {
    let definition = changed(
        "pkp/4e_v1/4e",
        &[
            ("Cntrl.", "LineContactorsInterlock", "MotorBlowers"),
            ("Cntrl.", "MotorBlowersStart", start),
            ("Engine:", "MotorBlowersStartVelocity", "5"),
            ("Engine:", "MotorBlowersSustainTime", "10"),
        ],
    )?;
    let blowers = &definition.fiz.engine.motor_blowers;
    assert_near(blowers.min_start_velocity.into(), 5.0, 1e-9);
    assert_near(blowers.sustain_time.into(), 10.0, 1e-9);
    Some(train_of(vec![definition]))
}

fn blowers_run(driven: &Driven) -> bool {
    let blowers = &state(driven).traction.blowers;
    blowers[End::Front].active && blowers[End::Rear].active
}

/// The brakes released, and the cylinders empty enough for the pressure switch to allow a start.
fn release(driven: &mut Driven) {
    driven.release_brakes();
    wait_for(driven, 90, |driven| {
        driven.cylinder(0) <= 0.1 && driven.train.pipe(0) >= 4.8
    });
}

/// The first power position, held until the line contactors close. Whether they did.
fn close_contactors(driven: &mut Driven) -> bool {
    driven.cab(C::IncMainCtrl { speed: 1 });
    wait_for(driven, 30, |driven| circuit(driven).contactors.closed);
    circuit(driven).contactors.closed
}

fn accelerate(driven: &mut Driven) {
    for _ in 0..6 {
        driven.cab(C::IncMainCtrl { speed: 1 });
        driven.drive(2);
    }
    wait_for(driven, 60, |driven| speed(driven) >= 10.0);
    assert!(speed(driven) >= 10.0);
    assert!(blowers_run(driven));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_fans_starting_with_the_speed_it_starts_from_a_standstill() {
    for start in ["Converter", "Battery", "Manual"] {
        let Some(mut eu07) = eu07(start) else { return };
        start_up(&mut eu07);
        release(&mut eu07);
        // standing, the fans don't run; the contactors close all the same
        assert!(speed(&eu07) < 0.1);
        assert!(!blowers_run(&eu07));
        assert!(close_contactors(&mut eu07), "{start}");
        assert!(current(&eu07) > 0.5);
        accelerate(&mut eu07);
        assert!(circuit(&eu07).contactors.closed);

        // a stop longer than the fans run on for
        to_zero(&mut eu07);
        eu07.train.handle_to(0, HandlePosition::FullService);
        wait_for(&mut eu07, 120, |eu07| speed(eu07) <= 0.1);
        assert!(speed(&eu07) <= 0.1);
        eu07.drive(15);
        assert!(!blowers_run(&eu07));
        assert!(!circuit(&eu07).contactors.closed);

        // and off again
        release(&mut eu07);
        assert!(close_contactors(&mut eu07), "{start}");
        assert!(current(&eu07) > 0.5);
        accelerate(&mut eu07);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_fan_switched_off_on_the_way_opens_the_contactors() {
    let Some(mut eu07) = eu07("Manual") else { return };
    start_up(&mut eu07);
    release(&mut eu07);
    assert!(close_contactors(&mut eu07));
    let switch_off = |eu07: &mut Driven, on| {
        eu07.cab(C::MotorBlowersSwitchOff {
            on,
            end: End::Rear,
            scope: WHOLE,
        })
    };
    assert!(switch_off(&mut eu07, true));
    eu07.drive(2);
    assert!(!circuit(&eu07).contactors.closed);
    assert!(current(&eu07) < 0.5);
    to_zero(&mut eu07);
    eu07.drive(2);
    assert!(!close_contactors(&mut eu07));

    assert!(switch_off(&mut eu07, false));
    to_zero(&mut eu07);
    eu07.drive(2);
    assert!(close_contactors(&mut eu07));
    assert!(current(&eu07) > 0.5);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_half_of_an_et42_with_its_fans_off_doesnt_start() {
    let key = [("Cntrl.", "LineContactorsInterlock", "Converter")];
    let Some(front) = changed("pkp/et42_v2/112e-a", &key) else {
        return;
    };
    let rear = changed("pkp/et42_v2/112e-b", &key).unwrap();
    let mut et42 = train_of(vec![front, rear]);
    start_up(&mut et42);
    let running = |et42: &Driven, half: usize| et42.train.state(half).electrics.converter.running;
    let contactors =
        |et42: &Driven| [0, 1].map(|half| et42.train.state(half).traction.main.contactors.closed);
    let held = |et42: &Driven| {
        let vehicle = et42.train.vehicle(1);
        connectors::held_by_local_converter_switch(vehicle.definition(), &vehicle.state)
    };
    assert!(running(&et42, 0) && running(&et42, 1) && !held(&et42));

    // the converter of the rear half off by its own switch; the 110 V of the front one still reaches it
    assert!(et42.train.command(1, C::ConverterLocalSwitch { on: false }));
    et42.drive(2);
    assert!(!running(&et42, 1) && held(&et42));
    assert!(et42.train.state(1).electrics.low_voltage.power_110v);
    et42.release_brakes();
    et42.forward();
    et42.drive(20);
    et42.cab(C::IncMainCtrl { speed: 1 });
    wait_for(&mut et42, 90, |et42| contactors(et42)[0]);
    assert_eq!(contactors(&et42), [true, false]);

    et42.train.command(1, C::ConverterLocalSwitch { on: true });
    et42.drive(10);
    assert!(running(&et42, 1));
    assert_eq!(contactors(&et42), [true, true]);

    et42.train.command(1, C::ConverterLocalSwitch { on: false });
    et42.drive(2);
    assert_eq!(contactors(&et42), [true, false]);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_louvres_of_the_et22_open_with_the_air() {
    for (keys, opens) in [
        (&[][..], 5.0),
        (&[("Cntrl.", "LouvresOpenPressure", "4.0")][..], 4.0),
    ] {
        let Some(definition) = changed("pkp/et22_v3/201e-w", keys) else {
            return;
        };
        let mut et22 = Driven::alone(definition);
        for pressure in [opens - 0.1, opens] {
            let vehicle = et22.train.vehicle_mut(0);
            vehicle.state.air.supply.main_reservoir_pressure = pressure;
            let is_closed = connectors::louvres_closed(vehicle.definition(), &vehicle.state);
            assert_eq!(is_closed, pressure < opens, "{pressure} bar");
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_tripped_converter_opens_the_line_breaker_until_its_relay_is_reset() {
    let Some(definition) = changed("pkp/ep05_v2/ep05", &[]) else {
        return;
    };
    let mut ep05 = Driven::alone(definition);
    ep05.train.rig.voltage = WIRE;
    start_up(&mut ep05);
    assert!(closed(&ep05) && state(&ep05).electrics.converter.running);
    let local = rsz_physics::types::Scope::Local;
    ep05.cab(C::ConverterOverload);
    ep05.cab(C::MainSwitch {
        on: false,
        scope: local,
    });
    assert!(!closed(&ep05));
    ep05.drive(5);
    ep05.cab(C::MainSwitch {
        on: true,
        scope: local,
    });
    assert!(!closed(&ep05));
    // reset with the converter switched off, it closes again
    ep05.cab(C::ConverterSwitch {
        on: false,
        scope: local,
    });
    ep05.drive(1);
    let relays = rsz_physics::types::Relays::CONVERTER_PRIMARY;
    assert!(ep05.cab(C::RelayReset { relays, scope: local }));
    assert!(!state(&ep05).electrics.converter.overloaded);
    assert!(ep05.cab(C::MainSwitch {
        on: true,
        scope: local
    }));
    assert!(closed(&ep05));
}
