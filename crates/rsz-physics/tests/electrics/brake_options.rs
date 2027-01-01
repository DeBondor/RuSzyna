// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_electrodynamic_brake_options.cpp, tests/unit/heldlocomotive.h
//! What only the newer original lets a file say of an induction drive: the electrodynamic brake with inverters out, by a curve, with
//! a limit of the driver and in an emergency braking, and the power by the voltage of the wire. All of it on the Dragon 2 given six
//! inverters and a lever of the brake: 200 kN and 3000 kW.

use rsz_brakes::HandlePosition;
use rsz_dynamics::induction_motor::InductionMotor;
use rsz_physics::VehicleCommand as C;

use crate::common::{Change, WIRE, dragon, hold_alone, notch_up, ready, state, unblended};
use crate::driven::Driven;
use crate::train::assert_near;

const BASE: [Change<'_>; 3] = [
    ("Engine:", "InvNo", "6"),
    ("Cntrl.", "SplitEDPneumaticBrake", "Yes"),
    ("Cntrl.", "DBPN", "10"),
];
const PROPORTIONAL: Change<'_> = ("Engine:", "EDInverterLoss", "Proportional");

/// The locomotive ready to run, its speed held as on a roller rig.
struct Held(Driven);

impl Held {
    fn new(changes: &[Change<'_>]) -> Option<Self> {
        let mut driven = dragon(&[&BASE, changes].concat())?;
        driven.train.rig.track.friction = 0.15;
        ready(&mut driven);
        unblended(&mut driven);
        let mut held = Self(driven);
        // the train brake lets go in half a minute, and the motors brake until it has
        held.hold(0.0, 60.0);
        assert!(held.cylinders() < 0.1, "{} bar", held.cylinders());
        Some(held)
    }

    /// So many seconds at a speed \[km/h\].
    fn hold(&mut self, speed: f64, seconds: f64) {
        hold_alone(&mut self.0, speed, (seconds * 100.0).round() as u32);
    }

    /// The same under a wire of a voltage \[V\].
    fn hold_under(&mut self, voltage: f64, speed: f64, seconds: f64) {
        self.0.train.rig.voltage = voltage;
        self.hold(speed, seconds);
        self.0.train.rig.voltage = WIRE;
    }

    fn motor(&self) -> &InductionMotor {
        let motor = state(&self.0).traction.induction.as_ref();
        motor.expect("induction motors")
    }

    /// At the wheels, forward \[kN\].
    fn force(&self) -> f64 {
        state(&self.0).traction.force / 1000.0
    }

    fn cylinders(&self) -> f64 {
        state(&self.0).air.brakes.cylinder_pressure
    }

    fn pipe(&self) -> f64 {
        state(&self.0).air.brake_pipe.pressure
    }

    /// The lever of the electrodynamic brake, with the controller at 0.
    fn lever(&mut self, position: f64) {
        while self.0.cab(C::DecMainCtrl { speed: 1 }) {}
        assert!(self.0.cab(C::DynamicBrakeLevelSet { position }));
    }

    fn full_power(&mut self) {
        assert!(self.0.cab(C::DynamicBrakeLevelSet { position: 0.0 }));
        notch_up(&mut self.0);
    }

    /// The inverters past the first ones switched off, the others on.
    fn keep_inverters(&mut self, count: u8) {
        for index in 0..6 {
            let on = index < count;
            self.0.cab(C::SwitchInverter { index, on });
        }
    }

    fn button(&mut self, button: u8, on: bool) {
        self.0.cab(C::UniversalBrakeButton { button, on });
    }

    /// The force of the brake with the lever all the way \[kN\].
    fn braking(&mut self, speed: f64) -> f64 {
        self.lever(1.0);
        self.hold(speed, 8.0);
        -self.force()
    }

    /// The motors \[kN\] and the cylinders \[bar\] in a full service braking at 60 km/h.
    fn service_braking(&mut self) -> (f64, f64) {
        self.0.train.handle_to(0, HandlePosition::FullService);
        self.hold(60.0, 40.0);
        (-self.force(), self.cylinders())
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_inverters_out_the_others_brake_only_with_the_key() {
    for loss in ["", "Off", "Proportional"] {
        let key = ("Engine:", "EDInverterLoss", loss);
        let keys: &[_] = if loss.is_empty() { &[] } else { &[key] };
        let Some(mut held) = Held::new(keys) else { return };
        // under the limit of the power, 54 km/h, and over it
        for speed in [40.0, 90.0] {
            held.keep_inverters(6);
            let full = held.braking(speed);
            assert_near(full, f64::min(200.0, 3000.0 * 3.6 / speed), 0.01);
            for working in [5, 3, 1, 0] {
                held.keep_inverters(working);
                let share = match loss {
                    "Proportional" => f64::from(working) / 6.0,
                    _ => 0.0,
                };
                let force = held.braking(speed);
                let wanted = full * share;
                assert!(
                    (force - wanted).abs() < 0.2,
                    "{loss} {speed} {working}: {force}, not {wanted}"
                );
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_air_makes_up_for_the_inverters_out() {
    let brake = |keys: &[Change<'_>], inverters| {
        let mut held = Held::new(keys)?;
        held.keep_inverters(inverters);
        Some(held.service_braking())
    };
    let Some(all) = brake(&[], 6) else { return };
    let cut = brake(&[], 3).unwrap();
    // with every inverter the key changes nothing
    assert_eq!(brake(&[PROPORTIONAL], 6).unwrap(), all);
    let half = brake(&[PROPORTIONAL], 3).unwrap();
    assert!(cut.0.abs() < 1e-9, "{} kN", cut.0);
    assert_near(half.0, 0.5 * all.0, 0.01);
    assert!(
        half.1 > all.1 + 0.5 && half.1 < cut.1 - 0.5,
        "{all:?}, {half:?}, {cut:?}"
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_curve_limits_the_brake_by_the_speed() {
    let curve = ("EDFList:", "", "Size=3\n20 150\n60 150\n120 60\nEND-EDF");
    let Some(mut held) = Held::new(&[curve]) else {
        return;
    };
    // level before the first point and between the two of 150 kN, straight down to 60 kN, level past the last one
    for (speed, force) in [
        (15.0, 150.0),
        (45.0, 150.0),
        (75.0, 127.5),
        (100.0, 90.0),
        (125.0, 60.0),
    ] {
        assert_near(held.braking(speed), force, 0.001);
    }
    // half the lever is half of the 200 kN, under the curve until it falls to it
    held.lever(0.5);
    held.hold(60.0, 8.0);
    assert_near(-held.force(), 100.0, 0.001);
    held.hold(110.0, 8.0);
    assert_near(-held.force(), 75.0, 0.001);

    // a curve over what the drive can do
    let mut held = Held::new(&[("EDFList:", "", "Size=1\n0 1000\nEND-EDF")]).unwrap();
    assert_near(held.braking(30.0), 200.0, 0.001);
    assert_near(held.braking(90.0), 120.0, 0.001);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_driver_switches_his_limit_of_the_brake_over() {
    let button = ("Brake:", "UBB3", "64");
    let Some(mut held) = Held::new(&[("Engine:", "EDLimitPN", "102"), PROPORTIONAL, button]) else {
        return;
    };
    assert_near(held.braking(40.0), 200.0, 0.001);
    held.button(2, true);
    held.button(2, false);
    assert_near(held.braking(40.0), 102.0, 0.001);
    // it is that of the whole vehicle: half of the inverters give their 100 kN, five of them 102
    for (inverters, force) in [(3, 100.0), (5, 102.0), (6, 102.0)] {
        held.keep_inverters(inverters);
        assert_near(held.braking(40.0), force, 0.001);
    }
    // held, the button switches once; the other ones don't switch it
    held.button(2, true);
    held.button(2, true);
    held.button(0, true);
    held.button(0, false);
    assert!(!held.motor().braking_limited);
    held.button(2, false);
    assert!(!held.motor().braking_limited);
    assert_near(held.braking(40.0), 200.0, 0.001);

    // it does nothing where there is no limit
    let mut held = Held::new(&[button]).unwrap();
    held.button(2, true);
    held.button(2, false);
    assert!(!held.motor().braking_limited);
    assert_near(held.braking(40.0), 200.0, 0.001);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_emergency_braking_goes_by_the_air_alone_with_the_key() {
    for off in [false, true] {
        let key = [("Engine:", "EDEmergencyOff", "3.0")];
        let Some(mut held) = Held::new(if off { &key } else { &[] }) else {
            return;
        };
        // a full service braking leaves over 3 bar in the pipe, so the motors brake
        let (motors, service) = held.service_braking();
        assert!(held.pipe() > 3.0 && motors > 100.0);
        held.0.train.handle_to(0, HandlePosition::Emergency);
        held.hold(60.0, 20.0);
        assert!(held.pipe() < 1.0);
        if off {
            assert!(held.force().abs() < 1e-9, "{} kN", held.force());
            let most = held
                .0
                .train
                .vehicle(0)
                .definition()
                .fiz
                .brakes
                .max_cylinder_pressure
                .local;
            assert!(held.cylinders() > 0.95 * most, "{} bar", held.cylinders());
            // nor by the lever
            assert!(held.braking(60.0).abs() < 1e-9);
        } else {
            assert!(-held.force() > 100.0);
            assert!(held.cylinders() < service + 1.0);
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_power_follows_the_voltage_of_the_wire() {
    // the most current out of the way, so that the table alone sets the power
    let (high, low) = (("Engine:", "Imax", "5000"), ("Power:", "MinV", "1500"));
    let table = (
        "PvsU:",
        "",
        "Size=5\n2000 0\n2700 0.9\n3000 1\n3600 1\n4000 0.5\nEND-PVU",
    );
    let Some(mut plain) = Held::new(&[high, low]) else {
        return;
    };
    let mut held = Held::new(&[high, low, table]).unwrap();
    plain.full_power();
    held.full_power();
    let power = |held: &Held| held.motor().state.power_limit;
    for (voltage, share) in [
        (3000.0, 1.0),
        (3300.0, 1.0),
        (3800.0, 0.75),
        (2700.0, 0.9),
        (2350.0, 0.45),
    ] {
        plain.hold_under(voltage, 90.0, 10.0);
        held.hold_under(voltage, 90.0, 10.0);
        assert_near(state(&held.0).traction.engine_voltage, voltage, 0.02);
        assert_near(power(&plain), 5100.0, 0.001);
        assert_near(power(&held), 5100.0 * share, 0.03);
        assert!(plain.force() > 100.0, "{} kN", plain.force());
        assert_near(held.force(), plain.force() * share, 0.03);
    }
    // it follows the voltage in a second or two, not at once
    held.hold_under(3000.0, 90.0, 10.0);
    held.hold_under(2350.0, 90.0, 0.1);
    assert!(power(&held) > 0.8 * 5100.0, "{} kW", power(&held));
    held.hold_under(2350.0, 90.0, 4.0);
    assert_near(power(&held), 5100.0 * 0.45, 0.03);
    // the electrodynamic brake doesn't
    plain.lever(1.0);
    held.lever(1.0);
    plain.hold_under(2700.0, 90.0, 10.0);
    held.hold_under(2700.0, 90.0, 10.0);
    assert_near(held.force(), plain.force(), 1e-5);

    // the current of the motors still limits the power under the table
    let weak = ("Engine:", "Imax", "1000");
    let mut plain = Held::new(&[weak, low]).unwrap();
    let mut held = Held::new(&[weak, low, table]).unwrap();
    plain.full_power();
    held.full_power();
    plain.hold(90.0, 10.0);
    held.hold(90.0, 10.0);
    assert!(power(&held) < 5100.0 * 0.7);
    assert_near(held.force(), plain.force(), 1e-5);
}
