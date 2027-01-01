// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_induction_braking.cpp, tests/unit/test_induction_brake_energy.cpp, tests/unit/test_resistor_fans.cpp
//! Where the energy of the electrodynamic brake of an induction drive goes: the line, the resistors and their fans, the losses of
//! the drive, and the most force by the setting of the delays. All of it with the keys of the newer original.

use rsz_brakes::{BrakeDelays, HandlePosition};
use rsz_dynamics::induction_motor::{DriveState, InductionMotor};
use rsz_physics::VehicleCommand as C;

use crate::common::{
    Change, WIRE, closed, dragon, hold, hold_alone, notch_up, ready, start_up, state, unblended,
};
use crate::driven::Driven;
use crate::train::{FULL_LEVER, assert_near, changed};

/// `Ph` over the force limit: 3000 kW give 108 kN here \[km/h\].
const SPEED: f64 = 100.0;
/// The line takes everything back \[V\].
const QUIET: f64 = 3000.0;
/// Over `MaxVoltage` of the locomotive, under the overvoltage trip \[V\].
const HIGH: f64 = 4650.0;
/// Next to nothing against the 1000 A of the brake \[A\].
const NONE: f64 = 50.0;

fn drive(driven: &Driven) -> &InductionMotor {
    state(driven)
        .traction
        .induction
        .as_ref()
        .expect("induction motors")
}

/// What the braking settles at with the speed held.
struct Settled {
    /// At the wheels \[kW\], braking positive.
    power: f64,
    /// Of the vehicle from the line \[A\], negative back to it.
    current: f64,
    /// The part of the drive, before the resistors take theirs \[A\].
    motor_current: f64,
}

/// The Dragon with some keys, made ready, its brakes let go and its electrodynamic brake on.
fn braking(changes: &[Change<'_>], delays: BrakeDelays) -> Option<Driven> {
    let mut driven = dragon(changes)?;
    ready(&mut driven);
    driven.cab(C::BrakeDelaySwitch { setting: delays });
    assert_eq!(state(&driven).air.brakes.delay_setting, delays);
    driven.cab(C::DynamicBrakeSwitch { on: true });
    Some(driven)
}

/// The locomotive braked with the train brake, held at a speed \[km/h\] under a wire of a voltage \[V\].
fn brake_with(
    changes: &[Change<'_>],
    speed: f64,
    voltage: f64,
    delays: BrakeDelays,
    handle: HandlePosition,
) -> Option<Settled> {
    let mut driven = braking(changes, delays)?;
    unblended(&mut driven);
    driven.train.handle_to(0, handle);
    driven.train.rig.voltage = voltage;
    hold_alone(&mut driven, speed, 4000);
    assert!(closed(&driven), "the line breaker opened");
    assert!(drive(&driven).force_share < 0.0);
    let state = state(&driven);
    Some(Settled {
        power: -state.traction.force * state.body.velocity / 1000.0,
        current: state.traction.total_current,
        motor_current: drive(&driven).state.line_current,
    })
}

fn brake_at(changes: &[Change<'_>], voltage: f64) -> Option<Settled> {
    brake_with(
        changes,
        SPEED,
        voltage,
        BrakeDelays::P,
        HandlePosition::FullService,
    )
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_keys_the_power_is_the_same_whoever_takes_it() {
    let Some(line) = brake_at(&[], QUIET) else { return };
    let resistor = brake_at(&[], HIGH).unwrap();
    assert_near(line.power, 3000.0, 0.01);
    assert_near(resistor.power, 3000.0, 0.01);
    assert_near(line.current, line.motor_current, 0.01);
    assert!(line.current < -500.0);
    assert!(resistor.current.abs() < NONE);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_power_of_the_resistors_limits_what_they_take_alone() {
    let keys = [("Engine:", "PhRes", "1200")];
    let Some(line) = brake_at(&keys, QUIET) else {
        return;
    };
    let resistor = brake_at(&keys, HIGH).unwrap();
    assert_near(line.power, 3000.0, 0.01);
    assert_near(line.current, line.motor_current, 0.001);
    assert_near(resistor.power, 1200.0, 0.01);
    assert!(resistor.current.abs() < NONE);
    // over the power of the brake it doesn't raise it
    let more = brake_at(&[("Engine:", "PhRes", "5000")], HIGH).unwrap();
    assert_near(more.power, 3000.0, 0.01);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_resistors_the_brake_goes_with_the_line() {
    let keys = [("Engine:", "PhRes", "0")];
    let Some(line) = brake_at(&keys, QUIET) else {
        return;
    };
    assert_near(line.power, 3000.0, 0.01);
    assert_near(line.current, line.motor_current, 0.001);
    let refused = brake_at(&keys, HIGH).unwrap();
    assert!(refused.power < 100.0, "{} kW", refused.power);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_resistors_it_gives_way_without_swinging() {
    let Some(mut driven) = dragon(&[("Engine:", "PhRes", "0")]) else {
        return;
    };
    ready(&mut driven);
    unblended(&mut driven);
    driven.train.handle_to(0, HandlePosition::FullService);
    driven.train.rig.voltage = HIGH;
    hold_alone(&mut driven, SPEED, 2500);
    let (mut least, mut most) = (f64::MAX, f64::MIN);
    for _ in 0..500 {
        hold_alone(&mut driven, SPEED, 1);
        let force = state(&driven).traction.force;
        (least, most) = (least.min(force), most.max(force));
    }
    assert!(closed(&driven));
    assert!(most - least < 500.0, "{least} to {most} N");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_the_recuperation_off_the_resistors_take_it_all() {
    let off = ("Engine:", "RecupOff", "Yes");
    for (keys, power) in [
        (&[off, ("Engine:", "PhRes", "1200")][..], 1200.0),
        (&[off][..], 3000.0),
    ] {
        let Some(braked) = brake_at(keys, QUIET) else {
            return;
        };
        assert_near(braked.power, power, 0.01);
        assert!(braked.current.abs() < NONE);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_voltage_the_line_takes_no_more_from_is_the_vehicles() {
    // over RecupVMax, well under MaxVoltage
    let between = 3900.0;
    let Some(plain) = brake_at(&[], between) else {
        return;
    };
    let early = brake_at(&[("Engine:", "RecupVMax", "3800")], between).unwrap();
    assert_near(plain.current, plain.motor_current, 0.01);
    assert!(early.motor_current < -500.0);
    assert!(early.current.abs() < NONE);
    assert_near(early.power, plain.power, 0.01);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_most_force_goes_by_the_setting_of_the_delays() {
    let levels = [
        ("Cntrl.", "BrakeDelays", "GPR"),
        ("EimEDLevel:", "", "G=120 P=130"),
    ];
    // the power gives 270 kN here
    let slow = 40.0;
    for (delays, handle, force) in [
        (BrakeDelays::G, HandlePosition::FullService, 120.0),
        (BrakeDelays::P, HandlePosition::FullService, 130.0),
        // an emergency application has the same
        (BrakeDelays::P, HandlePosition::Emergency, 130.0),
        // without R the whole of Fh
        (BrakeDelays::R, HandlePosition::FullService, 200.0),
    ] {
        let Some(braked) = brake_with(&levels, slow, QUIET, delays, handle) else {
            return;
        };
        assert_near(braked.power / (slow / 3.6), force, 0.02);
    }
    // with the setting of the force by a logarithm too
    for curve in ["No", "Yes"] {
        let keys = [("Engine:", "eimclf", curve), ("EimEDLevel:", "", "P=120")];
        let braked = brake_with(&keys, 60.0, QUIET, BrakeDelays::P, HandlePosition::FullService).unwrap();
        assert_near(braked.power / (60.0 / 3.6), 120.0, 0.02);
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_air_gives_what_the_level_holds_back() {
    // the lever asks for a deceleration, not for a share of Fh
    let shared = ("Cntrl.", "ScndS", "No");
    let brake = |changes: &[Change<'_>]| {
        let mut driven = braking(changes, BrakeDelays::P)?;
        driven.cab(C::IncLocalBrakeLevel { speed: FULL_LEVER });
        hold(&mut driven, 40.0, 4000);
        let asked = state(&driven)
            .air
            .brakes
            .consist_blending
            .figures()
            .pneumatic_demand;
        Some((-state(&driven).traction.force / 1000.0, asked))
    };
    let Some(whole) = brake(&[shared]) else { return };
    let held = brake(&[shared, ("EimEDLevel:", "", "P=60")]).unwrap();
    assert!(whole.0 > 80.0, "{} kN", whole.0);
    assert_near(held.0, 60.0, 0.02);
    assert!(whole.1.abs() < 1.0, "{} kN of the air", whole.1);
    assert_near(held.0 + held.1, whole.0 + whole.1, 0.02);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_level_holds_the_lever_of_the_electrodynamic_brake_too() {
    let keys = [
        ("Cntrl.", "ScndS", "Yes"),
        ("Cntrl.", "SplitEDPneumaticBrake", "Yes"),
        ("EimEDLevel:", "", "P=130"),
    ];
    // alone, and with the blending as the game runs it for one vehicle too
    for blended in [false, true] {
        let Some(mut driven) = braking(&keys, BrakeDelays::P) else {
            return;
        };
        driven.cab(C::DynamicBrakeLevelSet { position: 1.0 });
        if !blended {
            unblended(&mut driven);
        }
        hold_alone(&mut driven, 40.0, 1500);
        assert_near(-state(&driven).traction.force / 1000.0, 130.0, 0.02);
    }
}

/// Whether the fans of the resistors run in an electrodynamic braking from 80 km/h, which gives back more than so many \[A\].
fn fans_run(changes: &[Change<'_>], voltage: f64, least_current: f64) -> Option<bool> {
    let mut driven = dragon(changes)?;
    ready(&mut driven);
    assert!(!state(&driven).air.brakes.electrodynamic.resistor_fans);
    unblended(&mut driven);
    driven.train.handle_to(0, HandlePosition::FullService);
    driven.train.rig.voltage = voltage;
    hold_alone(&mut driven, 80.0, 1500);
    assert!(closed(&driven));
    let current = drive(&driven).state.line_current;
    assert!(current < -least_current, "{current} A");
    Some(state(&driven).air.brakes.electrodynamic.resistor_fans)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_fans_run_by_the_current_of_the_resistors() {
    // with the most current without them
    let by = |passive: &'static str| {
        [
            ("Engine:", "ResistorFansByCurrent", "Yes"),
            ("Engine:", "Imaxrpc", passive),
        ]
    };
    for (passive, voltage, wanted) in [
        // the line takes all of it
        ("300", 3000.0, false),
        ("300", HIGH, true),
        // just under the overvoltage trip
        ("300", 4790.0, true),
        // a braking of 3000 kW at the wheels, all of it to the resistors: about 490 A
        ("450", 4790.0, true),
        ("550", 4790.0, false),
    ] {
        let Some(run) = fans_run(&by(passive), voltage, 300.0) else {
            return;
        };
        assert_eq!(run, wanted, "{passive} A at {voltage} V");
    }
    // from the first of the current, and none into a line which takes it all
    let weak = [&by("0")[..], &[("Engine:", "PhRes", "1200")]].concat();
    assert_eq!(fans_run(&weak, 3000.0, 300.0), Some(false));
    assert_eq!(fans_run(&weak, HIGH, 200.0), Some(true));
    let bare = [&by("0")[..], &[("Engine:", "PhRes", "0")]].concat();
    assert_eq!(fans_run(&bare, 3000.0, 300.0), Some(false));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_key_the_fans_run_by_the_old_condition() {
    // the power [kW] less the current [A]: some 3000 kW and 1000 A at 3 kV
    for (keys, voltage, wanted) in [
        (&[][..], 3000.0, true),
        (&[("Engine:", "Imaxrpc", "500")][..], 3000.0, true),
        (&[("Engine:", "Imaxrpc", "3000")][..], HIGH, false),
    ] {
        let Some(run) = fans_run(keys, voltage, 300.0) else {
            return;
        };
        assert_eq!(run, wanted, "{keys:?} at {voltage} V");
    }
}

const TYPES: [&str; 3] = [
    "pkp/e186_v2/eu47",
    "pkp/e6act_v2/e6acta",
    "pkp/vectron_v1/wariant_7w",
];
const TRAXX: &str = TYPES[0];
const LOSSES: Change<'static> = ("Engine:", "EDLosses", "Yes");

/// A locomotive at a speed with its electrodynamic brake fully on for a couple of seconds.
struct Braked {
    driven: Driven,
}

impl Braked {
    fn new(path: &str, changes: &[Change<'_>], speed: f64) -> Option<Self> {
        let mut driven = Driven::alone(changed(path, changes)?);
        driven.train.rig.voltage = WIRE;
        start_up(&mut driven);
        driven.forward();
        driven.release_brakes();
        driven.train.run(5.0);
        unblended(&mut driven);
        driven.train.vehicle_mut(0).state.controllers.analog = 1.0;
        hold_alone(&mut driven, speed, 200);
        Some(Self { driven })
    }

    fn state(&self) -> DriveState {
        drive(&self.driven).state
    }

    fn force(&self) -> f64 {
        state(&self.driven).traction.force.abs()
    }

    /// The power the brake takes off the wheels \[kW\].
    fn wheel_power(&self) -> f64 {
        self.force() * state(&self.driven).body.velocity.abs() * 0.001
    }

    /// The voltage drop \[V\] and the current with no load \[A\] of the converter.
    fn converter(&self) -> (f64, f64) {
        let drive = self.driven.train.vehicle(0).definition().drive(0);
        let converter = drive.expect("a drive").converter;
        (converter.voltage_drop, converter.no_load_current)
    }

    /// The power of the current given back, without what the drive draws with no load \[kW\].
    fn returned_power(&self) -> f64 {
        let voltage = state(&self.driven).traction.engine_voltage;
        -(self.state().line_current - self.converter().1) * voltage * 0.001
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_the_losses_the_current_comes_from_the_formula_of_the_driving() {
    for path in TYPES {
        for gear in ["1.0", "0.9"] {
            let Some(braked) = Braked::new(path, &[("Engine:", "TransEff", gear)], 60.0) else {
                return;
            };
            assert!(braked.returned_power() > 0.0, "{path}");
            let (drive, all) = (drive(&braked.driven), state(&braked.driven));
            let (drop, idle) = braked.converter();
            let axles = f64::from(all.controllers.disconnector.powered_axles);
            let values = drive.state;
            let current = values.torque_current * axles * drive.inverter_ratio * values.voltage
                / (all.traction.engine_voltage - drop)
                + idle;
            // to the bit
            assert_eq!(values.line_current, current, "{path}");
            assert_eq!(
                values.efficiency,
                values.mechanical_power / values.electrical_power,
                "{path}"
            );
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn with_the_losses_less_goes_back_than_the_wheels_give() {
    for path in TYPES {
        for speed in [40.0, 60.0, 90.0, 120.0] {
            let Some(braked) = Braked::new(path, &[LOSSES], speed) else {
                return;
            };
            let wheels = braked.wheel_power();
            assert!(wheels > 100.0, "{path}: {wheels} kW");
            // the losses of the motors of these are some 4% of what the wheels give, and those of their slip
            let returned = braked.returned_power() / wheels;
            assert!(returned > 0.9 && returned < 0.97, "{path} at {speed}: {returned}");
            let efficiency = braked.state().efficiency;
            assert!(
                efficiency > 0.5 && efficiency < 1.0,
                "{path} at {speed}: {efficiency}"
            );
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_losses_of_the_gear_help_the_brake() {
    // under the force limit and under the power limit
    for speed in [40.0, 140.0] {
        let Some(lossless) = Braked::new(TRAXX, &[LOSSES], speed) else {
            return;
        };
        let geared = Braked::new(TRAXX, &[LOSSES, ("Engine:", "TransEff", "0.9")], speed).unwrap();
        assert_near(geared.force(), lossless.force(), 0.002);
        // what the wheels give and the gear loses doesn't come to the motors
        assert_near(
            geared.state().torque.abs(),
            0.9 * lossless.state().torque.abs(),
            0.002,
        );
        assert!(geared.returned_power() < lossless.returned_power());
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn driving_the_losses_of_the_gear_come_off_the_force() {
    let pull = |changes: &[Change<'_>]| {
        let mut driven = Driven::alone(changed(TRAXX, changes)?);
        driven.train.rig.voltage = WIRE;
        ready(&mut driven);
        notch_up(&mut driven);
        for _ in 0..500 {
            driven.train.rig.push(40.0 / 3.6);
            driven.train.step();
        }
        Some(state(&driven).traction.force)
    };
    let gear = ("Engine:", "TransEff", "0.9");
    let Some(lossless) = pull(&[]) else { return };
    assert!(lossless > 10000.0);
    let geared = pull(&[gear]).unwrap();
    assert_near(geared, 0.9 * lossless, 0.002);
    assert_eq!(pull(&[gear, LOSSES]), Some(geared));
}
