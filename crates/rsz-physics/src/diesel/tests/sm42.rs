// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm42.cpp
//! The SM42 (Fablok 6D) the newer original proposes (`docs/sm42_v1/sm42.fiz`), against its physical model
//! (`docs/sm42-physics.md`): the motors by their curve of magnetisation, the characteristic of the generator with their field
//! shunted, the button of the shunting with its current relay, and the passive vigilance device.

use rsz_dynamics::series_motor::SeriesMotor;
use rsz_vehicle_def::fiz::{DieselGenerator, MotorCurve};

use super::bench::{Bench, Fiz, STEP};
use crate::commands::VehicleCommand as C;
use crate::controllers::field_shunting::{Attempt, ButtonStep, ShuntButton, button_step};
use crate::controllers::positions;
use crate::diesel::generator::{
    self, BRUSH_DROP, BalanceInput, GeneratorInput, RAISE_SPEED_BAND, balance_current,
};
use crate::diesel::state::GeneratorState;

fn sm42() -> Option<Fiz> {
    Fiz::proposed("sm42_v1/sm42.fiz")
}

#[track_caller]
fn about(value: f64, wanted: f64, share: f64) {
    // as doctest::Approx has it
    assert!(
        (value - wanted).abs() < share * (1.0 + value.abs().max(wanted.abs())),
        "{value} isn't {wanted}"
    );
}

/// The passive vigilance device pressed or let go.
fn press(bench: &mut Bench, pressed: bool) {
    let security = &mut bench.state_mut().security.protection.security;
    if pressed {
        security.acknowledge_press();
    } else {
        security.acknowledge_release();
    }
}

/// Started, the brakes released, forward, with the vigilance device held all along.
fn started(fiz: &Fiz, speed: f64) -> Bench {
    let mut bench = Bench::new(fiz, speed);
    press(&mut bench, true);
    assert!(bench.start_up(300), "the vehicle didn't get ready");
    bench.release_brakes();
    bench.forward();
    bench
}

/// The controller up to the position, two a second, with the speed held.
fn notch_up(bench: &mut Bench, position: i32, speed: f64) {
    for _ in 0..200 {
        if positions::power_position(bench.definition(), bench.state()) >= position {
            break;
        }
        bench.notch(1);
        bench.hold(speed, 0.5);
    }
}

/// The controller down to the position at once.
fn notch_back(bench: &mut Bench, position: i32) {
    while bench.state().controllers.main > position && bench.notch(-1) {}
    assert_eq!(bench.state().controllers.main, position);
}

fn shunt(bench: &mut Bench) -> bool {
    bench.command(C::IncScndCtrl { speed: 1 })
}

fn stage(bench: &Bench) -> i32 {
    bench.state().controllers.second
}

/// \[kN\]
fn force(bench: &Bench) -> f64 {
    bench.state().traction.force / 1000.0
}

/// \[A\], of a motor of the four.
fn motor_current(bench: &Bench) -> f64 {
    bench.state().traction.motor_current / 4.0
}

fn is_blocked(bench: &Bench) -> bool {
    bench.state().traction.shunt_current_relay.blocked
}

fn step_of(bench: &Bench, begun: bool, refused: bool) -> ButtonStep {
    let attempt = Attempt {
        begun,
        refused,
        ..Attempt::default()
    };
    button_step(bench.definition(), bench.state(), attempt)
}

#[test]
fn the_file_reads_with_every_part_of_the_new_physics() {
    let Some(fiz) = sm42() else { return };
    let definition = fiz.build();
    let electric = &definition.fiz.diesel_electric;
    let generator = &electric.generator;
    assert_eq!(
        (
            definition.fiz.control.main_positions,
            definition.fiz.control.second_positions,
            definition.fiz.wheels.powered_axles
        ),
        (11, 1, 4)
    );
    assert_eq!(
        (electric.positions[0].rpm, electric.positions[11].rpm),
        (496.0, 1000.0)
    );
    assert!(generator::has_tables(generator));
    assert!(generator::has_shunted_tables(generator));
    assert!(generator::has_emergency_tables(generator));
    assert!(generator.shunted_curves[..5].iter().all(Vec::is_empty));
    assert!(generator.motor.is_defined());
    assert_eq!(
        [-1, 0, 1, 5].map(|stage| generator::field_share(generator, stage)),
        [1.0, 1.0, 0.285, 0.285]
    );
    assert_eq!(
        ShuntButton::of(&definition),
        Some(ShuntButton { first: 6, last: 7 })
    );
    assert_eq!(
        (electric.current_relay.block, electric.current_relay.release),
        (272.0, 180.0)
    );
    let bench = Bench::new(&fiz, 0.0);
    assert!(bench.state().security.protection.security.config().passive);
    assert!(electric.security_excitation_off && electric.security_engine_idle);
    assert!(electric.governor.enabled);
}

/// The book gives 130.4 kN at 10.2 km/h and 112.4 kN at 12.5 km/h.
#[test]
fn on_the_last_position_the_force_and_the_current_at_speed_are_those_of_the_model() {
    let Some(fiz) = sm42() else { return };
    for (speed, wanted, current) in [
        (10.2, 132.8, 1248.0),
        (12.5, 112.7, 1109.0),
        (20.0, 74.5, 842.0),
        (30.0, 50.4, 665.0),
    ] {
        let mut bench = started(&fiz, speed);
        bench.hold(speed, 20.0);
        notch_up(&mut bench, 11, speed);
        bench.hold(speed, 60.0);
        let mut sum = 0.0;
        bench.hold_with(speed, 10.0, |bench, _| sum += force(bench));
        about(sum / 1000.0, wanted, 0.03);
        about(4.0 * motor_current(&bench), current, 0.03);
        about(bench.rpm(), 1000.0, 0.02);
        assert!(!bench.state().traction.fuse_blown);
    }
}

#[test]
fn standing_on_the_last_position_it_has_the_current_of_the_short_circuit_of_the_book() {
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 0.0);
    // the wheels kept from slipping, as on a rig
    bench.rig.track.friction = 0.6;
    bench.hold(0.5, 60.0);
    for _ in 0..11 {
        bench.notch(1);
        bench.hold(0.5, 1.0);
    }
    bench.hold(0.5, 60.0);
    about(4.0 * motor_current(&bench), 1878.0, 0.03);
    about(force(&bench), 225.0, 0.04);
    assert!(!bench.state().traction.fuse_blown);
}

#[test]
fn the_button_shunts_on_its_positions_only_and_the_field_stays_shunted_up_to_the_last_one() {
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 40.0);
    bench.hold(40.0, 20.0);
    notch_up(&mut bench, 11, 40.0);
    bench.hold(40.0, 20.0);
    let full = force(&bench);
    // on 11 the button does nothing: its circuit goes through the contacts of positions 6 and 7
    assert!(!shunt(&mut bench));
    assert_eq!(stage(&bench), 0);
    assert_eq!(step_of(&bench, false, false), ButtonStep::NotchBack(7));
    notch_back(&mut bench, 7);
    bench.hold(40.0, 1.0);
    assert!(shunt(&mut bench));
    assert_eq!(stage(&bench), 1);
    assert_eq!(step_of(&bench, false, false), ButtonStep::None);
    notch_up(&mut bench, 11, 40.0);
    bench.hold(40.0, 60.0);
    assert_eq!(stage(&bench), 1);
    about(full, 27.9, 0.03);
    about(force(&bench), 36.0, 0.05);
    about(motor_current(&bench), 243.0, 0.03);
    assert!(!is_blocked(&bench));
}

#[test]
fn the_current_relay_takes_the_field_back_to_full_and_keeps_the_button_from_shunting_again() {
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 10.0);
    bench.hold(10.0, 20.0);
    notch_up(&mut bench, 7, 10.0);
    bench.hold(10.0, 20.0);
    about(motor_current(&bench), 208.0, 0.04);
    assert!(shunt(&mut bench));
    let mut most = 0.0_f64;
    bench.hold_with(10.0, 5.0, |bench, _| most = most.max(motor_current(bench)));
    assert!(most >= 272.0, "{most}");
    assert_eq!(stage(&bench), 0);
    // over 180 A the relay stays picked up
    assert!(is_blocked(&bench));
    assert!(!shunt(&mut bench));
    assert_eq!(stage(&bench), 0);
}

/// From 11 the engine still turns at 1000 rpm when the controller is back on 7, and the generator gives more than the voltage
/// of the position.
#[test]
fn pressed_at_once_the_button_trips_the_relay_and_after_the_wait_of_the_driver_it_does_not() {
    let Some(fiz) = sm42() else { return };
    for at_once in [true, false] {
        let mut bench = started(&fiz, 33.0);
        bench.hold(33.0, 20.0);
        notch_up(&mut bench, 11, 33.0);
        bench.hold(33.0, 40.0);
        assert_eq!(step_of(&bench, false, false), ButtonStep::NotchBack(7));
        notch_back(&mut bench, 7);
        assert_eq!(step_of(&bench, false, false), ButtonStep::Wait);
        if at_once {
            assert!(shunt(&mut bench));
            bench.hold(33.0, 2.0);
            assert_eq!(stage(&bench), 0);
            continue;
        }
        let (mut tripped, mut most) = (false, 0.0_f64);
        let mut run = |bench: &mut Bench, seconds: f64| {
            bench.hold_with(33.0, seconds, |bench, _| {
                tripped |= is_blocked(bench);
                most = most.max(motor_current(bench));
            });
        };
        for _ in 0..2000 {
            if step_of(&bench, false, false) != ButtonStep::Wait {
                break;
            }
            run(&mut bench, STEP);
        }
        assert_eq!(step_of(&bench, false, false), ButtonStep::Press);
        assert!(bench.rpm() <= 712.0 + RAISE_SPEED_BAND);
        assert!(shunt(&mut bench));
        run(&mut bench, 5.0);
        for _ in 0..4 {
            bench.notch(1);
            run(&mut bench, 1.0);
        }
        run(&mut bench, 60.0);
        assert!(!tripped && most < 272.0, "{most}");
        assert_eq!((bench.state().controllers.main, stage(&bench)), (11, 1));
    }
}

#[test]
fn the_steps_of_the_driver_go_by_the_position_and_the_speed() {
    use ButtonStep::{None, NotchBack, Press, Wait};
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 40.0);
    bench.hold(40.0, 20.0);
    notch_up(&mut bench, 5, 40.0);
    assert_eq!(step_of(&bench, false, false), None);
    bench.notch(1);
    assert_eq!(step_of(&bench, false, false), Press);
    notch_up(&mut bench, 9, 40.0);
    assert_eq!(step_of(&bench, false, false), None);
    notch_up(&mut bench, 11, 40.0);
    assert_eq!(step_of(&bench, false, false), NotchBack(7));
    bench.hold(30.0, 5.0);
    assert_eq!(step_of(&bench, false, false), None);
    bench.hold(40.0, 5.0);
    assert_eq!(step_of(&bench, false, false), NotchBack(7));
    // having begun he goes on down to 0.9 of the speed
    notch_back(&mut bench, 7);
    bench.hold(32.0, 0.5);
    assert_eq!(step_of(&bench, true, false), Wait);
    assert_eq!(step_of(&bench, false, false), None);
    bench.hold(30.0, 10.0);
    assert_eq!(step_of(&bench, true, false), Press);
    bench.hold(29.0, 1.0);
    assert_eq!(step_of(&bench, true, false), None);
    notch_up(&mut bench, 11, 32.0);
    assert_eq!(step_of(&bench, true, false), None);
    // refused by the relay, only from 1.1 of it
    bench.hold(35.0, 5.0);
    assert_eq!(step_of(&bench, false, false), NotchBack(7));
    assert_eq!(step_of(&bench, false, true), None);
    bench.hold(37.0, 5.0);
    assert_eq!(step_of(&bench, false, true), NotchBack(7));
    notch_back(&mut bench, 7);
    bench.hold(33.0, 10.0);
    assert_eq!(step_of(&bench, true, true), Press);
    bench.hold(32.0, 1.0);
    assert_eq!(step_of(&bench, true, true), None);
    assert_eq!(step_of(&bench, true, false), Press);
}

#[test]
fn slowing_down_shunted_the_relay_puts_the_field_back_which_the_driver_takes_for_a_refusal() {
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 33.0);
    bench.hold(33.0, 20.0);
    notch_up(&mut bench, 7, 33.0);
    bench.hold(33.0, 20.0);
    assert_eq!(step_of(&bench, false, false), ButtonStep::Press);
    assert!(shunt(&mut bench));
    notch_up(&mut bench, 11, 33.0);
    bench.hold(33.0, 40.0);
    assert_eq!((bench.state().controllers.main, stage(&bench)), (11, 1));
    let mut attempt = Attempt::default();
    attempt.leave(true);
    for tenths in 0..=30 {
        bench.hold(33.0 - 0.1 * f64::from(tenths), 1.0);
    }
    // with the full field the current is under the 180 A the relay drops out at
    assert_eq!(stage(&bench), 0);
    assert!(!is_blocked(&bench));
    let closed = bench.state().traction.main.contactors.closed;
    assert!(closed);
    attempt.look(stage(&bench) > 0, closed);
    assert!(attempt.refused);
}

#[test]
fn the_vigilance_device_let_go_brakes_after_its_time_with_the_engine_idling_and_no_excitation() {
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 20.0);
    bench.hold(20.0, 20.0);
    notch_up(&mut bench, 11, 20.0);
    bench.hold(20.0, 10.0);
    assert!(force(&bench) > 50.0);
    let brakes = |bench: &Bench| bench.state().security.protection.security.is_braking();
    // held, nothing happens however long
    bench.hold(20.0, 60.0);
    assert!(!brakes(&bench));
    press(&mut bench, false);
    // nobody answers it now, so no `hold`
    let run = |bench: &mut Bench, steps: i32| {
        for _ in 0..steps {
            bench.set_speed(20.0);
            bench.step();
        }
    };
    run(&mut bench, 600);
    assert!(!brakes(&bench));
    run(&mut bench, 100);
    assert!(brakes(&bench));
    run(&mut bench, 1500);
    about(60.0 * bench.state().diesel.governor.set_revolutions, 496.0, 1e-5);
    about(force(&bench), 0.0, 1e-5);
    assert!(bench.rpm() < 600.0, "{}", bench.rpm());
    let pipe = bench.state().air.brake_pipe.pressure;
    assert!(pipe < 2.0, "{pipe}");
    press(&mut bench, true);
    run(&mut bench, 10);
    assert!(!brakes(&bench));
}

#[test]
fn in_neutral_the_vigilance_device_needs_no_hand() {
    let Some(fiz) = sm42() else { return };
    let mut bench = Bench::new(&fiz, 0.0);
    press(&mut bench, true);
    assert!(bench.start_up(300));
    for _ in 0..3 {
        if bench.state().controllers.direction > 0 {
            bench.command(C::DirectionBackward);
        }
    }
    assert_eq!(bench.state().controllers.direction, 0);
    press(&mut bench, false);
    bench.rig.run(60.0);
    let security = &bench.state().security.protection.security;
    assert!(!security.is_blinking() && !security.is_braking());
}

#[test]
fn on_two_motors_there_is_no_shunting_and_the_generator_has_the_table_of_it() {
    let Some(fiz) = sm42() else { return };
    let mut bench = started(&fiz, 20.0);
    bench.hold(20.0, 20.0);
    assert!(bench.command(C::EmergencyMotorsSwitch { on: true }));
    assert_eq!(bench.state().controllers.disconnector.powered_axles, 2);
    notch_up(&mut bench, 7, 20.0);
    assert!(!shunt(&mut bench));
    notch_up(&mut bench, 11, 20.0);
    bench.hold(20.0, 20.0);
    about(bench.state().traction.motor_current, 410.0, 0.03);
    about(force(&bench), 36.0, 0.04);
    assert_eq!(stage(&bench), 0);
}

/// What it says of a definition changed, by the parser.
#[test]
fn a_button_or_a_motor_the_definition_cannot_have_is_none() {
    let Some(fiz) = sm42() else { return };
    let button = |fiz: Fiz| ShuntButton::of(&fiz.build());
    assert_eq!(button(sm42().unwrap().engine(&[("ShuntButtonLast", "5")])), None);
    assert_eq!(button(sm42().unwrap().set("Cntrl", "AutoRelay", "Yes")), None);
    assert_eq!(button(sm42().unwrap().set("Cntrl", "CoupledCtrl", "Yes")), None);
    let generator = |fiz: Fiz| fiz.build().fiz.diesel_electric.generator.clone();
    let share = generator(sm42().unwrap().set("DEMotor", "FieldShare1", "1.5"));
    assert_eq!(generator::field_share(&share, 1), 1.0);
    assert!(
        !generator(fiz.set("DEMotor", "Resistance", "0"))
            .motor
            .is_defined()
    );
}

fn curve() -> MotorCurve {
    MotorCurve {
        mfi: 18.031,
        m_isat: 81.9,
        fi: 1500.0,
        isat: 17.471,
        ..MotorCurve::default()
    }
}

#[test]
fn the_shunted_table_is_taken_where_the_position_has_one_and_the_emergency_one_first() {
    let mut generator = DieselGenerator {
        curves: vec![Vec::new(); 6],
        shunted_curves: vec![Vec::new(); 6],
        emergency_curves: vec![Vec::new(); 6],
        ..DieselGenerator::default()
    };
    generator.curves[3] = vec![(0.0, 200.0), (1000.0, 100.0)];
    generator.shunted_curves[5] = vec![(0.0, 400.0), (1000.0, 300.0)];
    generator.curves[5] = vec![(0.0, 350.0), (1000.0, 250.0)];
    generator.emergency_curves[5] = vec![(0.0, 150.0), (1000.0, 100.0)];
    let motor = curve();
    let mut state = GeneratorState::default();
    let mut voltage = |position, shunted, emergency| {
        let input = GeneratorInput {
            position,
            circuit_closed: false,
            engine_speed_ratio: 1.0,
            excited: true,
            towards_minimum: false,
            emergency,
            shunted,
            field_share: 1.0,
            at_set_speed: false,
            speed_shortfall: 0.0,
            set_power: 0.0,
            motor: &motor,
            motors: 1,
            motor_resistance: 0.0,
            efficiency: 1.0,
            motor_omega: 0.0,
            dt: 0.01,
        };
        let voltage = state.update(&generator, &input).voltage;
        assert_eq!(state.shunted, shunted);
        voltage
    };
    assert_eq!(voltage(3, true, false), 200.0);
    assert_eq!(voltage(5, true, false), 400.0);
    assert_eq!(voltage(5, false, false), 350.0);
    assert_eq!(voltage(5, true, true), 150.0);
}

/// The motor by its own curve: what the generator gives meets its electromotive force and the drop on its circuit.
#[test]
fn the_balance_with_the_motor_of_the_definition_meets_its_electromotive_force() {
    let motor = SeriesMotor {
        flux_saturation: 13.371,
        flux_knee: 192.84,
        flux_slope: 0.005_262,
        resistance: 0.2088,
        resistance_temperature: 75.0,
        field_share: 0.0,
        brush_drop: 0.0,
        idle_loss: 3406.0,
        iron_loss_share: 0.0,
        rated_speed: 475.0,
        rated_current: 272.5,
        ..SeriesMotor::default()
    };
    let table = [(0.0, 765.0), (633.0, 721.3), (1267.0, 377.5), (1900.0, 0.0)];
    let omega = 40.0 / 3.6 / 0.55 * 75.0 / 17.0;
    let mut currents = Vec::new();
    for share in [1.0, 0.285] {
        let result = balance_current(&BalanceInput {
            table: &table,
            voltage_scale: 1.0,
            motor: &curve(),
            motors: 4,
            motor_resistance: 0.0522,
            brush_drop: BRUSH_DROP,
            efficiency: 0.97,
            motor_omega: omega,
            series_motor: Some(&motor),
            field_share: share,
        });
        let current = result.current / 4.0;
        about(
            result.voltage,
            motor.flux(current, share) * omega + 0.2088 * current,
            1e-6,
        );
        about(
            result.motor_moment,
            motor.moment(current, omega, share) * 0.97,
            1e-12,
        );
        currents.push(current);
    }
    assert!(currents[1] > currents[0]);
}
