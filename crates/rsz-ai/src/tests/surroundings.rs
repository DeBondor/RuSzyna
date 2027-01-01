// SPDX-License-Identifier: MPL-2.0
//! What a driver sees to all the time: how far he needs to stop, how near he draws up, the pantographs, the horn, the vigilance
//! device, the radio, the wheels, the lights.

use rsz_brakes::{BrakeDelays, BrakeStatus};
use rsz_core::{End, VehicleId};
use rsz_physics::VehicleState;
use rsz_physics::commands::WireCommand;
use rsz_physics::types::Horns;
use rsz_vehicle_def::fiz::{
    AiHints, BrakeSystem, CurrentCollector, DistributorKind, EimController, EngineKind, FizDef, HandleKind,
    SourceDetails, SourceKind, TrainKind,
};

use crate::hints::{Hint, Hints};
use crate::orders::Orders;
use crate::testing::{Yard, track};
use crate::told::Told;

const DT: f64 = 1.0;

pub(super) fn own(yard: &mut Yard, id: VehicleId) -> &mut VehicleState {
    &mut yard.vehicles.fleet_mut().vehicle_mut(id).expect("there").state
}

/// A person in a vehicle: his hints tell what the computer would do.
fn person_in(more: &str, change: impl FnOnce(&mut FizDef)) -> (Yard, VehicleId) {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, more));
    let id = yard.put("v", "line", 200.0, change);
    yard.man(id, true);
    yard.with(id, |driver, _| driver.hints = Hints::default());
    (yard, id)
}

/// The steps waiting now, after some work of his.
pub(super) fn hints(
    yard: &mut Yard,
    id: VehicleId,
    work: fn(&mut crate::Driver, &mut crate::Scene<'_, '_>),
) -> Vec<Hint> {
    yard.with(id, |driver, scene| {
        driver.hints = Hints::default();
        work(driver, scene);
        driver.hints.iter().map(|waiting| waiting.hint).collect()
    })
}

#[test]
fn he_draws_up_as_near_as_his_work_asks_for() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.train("t", "line", 200.0, 3, false);
    let margins = |yard: &mut Yard, orders: Orders| {
        yard.with(id, |driver, scene| {
            driver.assignment.list.set_current(orders);
            driver.speeds.desired = 60.0;
            driver.reckon_margins(scene);
            let margins = &driver.margins;
            [margins.nearest, margins.farthest, margins.over, margins.under]
        })
    };
    assert_eq!(margins(&mut yard, Orders::SHUNT), [8.0, 13.0, 2.0, 3.0]);
    assert_eq!(margins(&mut yard, Orders::CONNECT), [2.0, 5.0, 2.0, 1.0]);
    assert_eq!(margins(&mut yard, Orders::DISCONNECT), [1.0, 10.0, 1.0, 0.5]);
    assert_eq!(margins(&mut yard, Orders::LOOSE_SHUNT), [-1.0, 0.0, 2.0, 0.5]);
    assert_eq!(margins(&mut yard, Orders::PREPARE_ENGINE), [5.0, 10.0, 2.0, 5.0]);
    let train = margins(&mut yard, Orders::OBEY_TRAIN);
    assert_eq!(train[2..], [3.0, 3.0]);
    // who helps to push a train stops as one, whatever he did before
    margins(&mut yard, Orders::CONNECT);
    assert_eq!(margins(&mut yard, Orders::BANK), train);
    yard.with(id, |driver, _| driver.flags.late = true);
    assert_eq!(margins(&mut yard, Orders::OBEY_TRAIN)[2..], [5.0, 1.0]);
    yard.with(id, |driver, _| driver.flags.connect = true);
    assert_eq!(margins(&mut yard, Orders::CONNECT), [-1.0, 0.0, 1.0, 0.5]);
    yard.grip = 0.6;
    assert_eq!(margins(&mut yard, Orders::SHUNT), [13.0, 18.0, 2.0, 3.0]);
}

#[test]
fn one_lever_asks_for_more_room_in_shunting() {
    let (mut yard, id) = person_in("", |fiz| fiz.control.eim_controller = EimController::Pace);
    yard.with(id, |driver, scene| {
        driver.assignment.list.set_current(Orders::SHUNT);
        driver.reckon_margins(scene);
        assert_eq!((driver.margins.nearest, driver.margins.farthest), (11.0, 16.0));
    });
}

#[test]
fn the_braking_distance_grows_with_the_square_of_the_speed() {
    let (mut yard, id) = person_in("", |_| {});
    let distance = |yard: &mut Yard, speed: f64| {
        own(yard, id).body.speed = speed;
        yard.with(id, |driver, scene| {
            driver.reckon_braking_distance(scene);
            driver.braking.distance
        })
    };
    // of 0.2 m/s2, and never of less than 2 km/h
    assert!((distance(&mut yard, 60.0) - 3600.0 / 25.92 / 0.2).abs() < 1e-9);
    assert_eq!(distance(&mut yard, 0.0), 4.0 / 25.92 / 0.2);
    own(&mut yard, id).air.brakes.delay_setting = BrakeDelays::G;
    assert!((distance(&mut yard, 60.0) - 3600.0 / 25.92 / 0.2 - 120.0).abs() < 1e-9);
    // before he knows his brake: by his character
    own(&mut yard, id).air.brakes.delay_setting = BrakeDelays::P;
    yard.with(id, |driver, _| driver.braking.threshold = 0.0);
    assert!((distance(&mut yard, 60.0) - 0.06 * 60.0 * 100.0).abs() < 1e-9);
    yard.with(id, |driver, _| driver.train.mass = 1.2e6);
    assert!((distance(&mut yard, 60.0) - 720.0).abs() < 1e-9);
}

/// An engine with two pantographs up, on the way with both of them under the wire.
fn electric(more: &str, ai: AiHints) -> (Yard, VehicleId) {
    dual(|_| {}, more, ai)
}

/// The same with something else in its definition.
pub(super) fn dual(change: fn(&mut FizDef), more: &str, ai: AiHints) -> (Yard, VehicleId) {
    let (mut yard, id) = person_in(more, |fiz| {
        change(fiz);
        fiz.engine.kind = EngineKind::ElectricSeriesMotor;
        fiz.power.engine.kind = SourceKind::CurrentCollector;
        fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
            count: 2,
            min_voltage: 2000.0,
            max_voltage: 4000.0,
            ..CurrentCollector::default()
        });
        fiz.control.ai = ai;
        fiz.control.main_positions = 43;
    });
    let state = own(&mut yard, id);
    state.body.speed = 10.0;
    for end in End::BOTH {
        state.electrics.pantographs[end].valve.active = true;
        state.electrics.pantographs[end].active = true;
        state.electrics.pantograph_circuit.voltage[end] = 3000.0;
    }
    state.electrics.pantograph_circuit.supply_voltage = 3000.0;
    yard.with(id, |driver, scene| {
        driver.take_controls(scene);
        driver.power.voltage = 3000.0;
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
    });
    (yard, id)
}

fn pantographs(yard: &mut Yard, id: VehicleId) -> Vec<Hint> {
    let mut found = hints(yard, id, |driver, scene| driver.control_pantographs(scene));
    // of another matter
    found.retain(|hint| *hint != Hint::PantographAirFromMain);
    found
}

#[test]
fn he_runs_with_the_pantograph_behind() {
    let (mut yard, id) = electric("", AiHints::default());
    assert_eq!(pantographs(&mut yard, id), [Hint::FrontPantographDown]);
    // the other way round the other one, and not before the train runs
    yard.with(id, |driver, _| driver.assignment.direction = -1);
    assert_eq!(pantographs(&mut yard, id), [Hint::RearPantographDown]);
    own(&mut yard, id).body.speed = 4.0;
    assert_eq!(pantographs(&mut yard, id), []);
    // with none up he raises the one behind only
    yard.with(id, |driver, _| driver.assignment.direction = 1);
    let state = own(&mut yard, id);
    for end in End::BOTH {
        state.electrics.pantographs[end].valve.active = false;
        state.electrics.pantograph_circuit.voltage[end] = 0.0;
    }
    assert_eq!(pantographs(&mut yard, id), [Hint::RearPantographUp]);
}

#[test]
fn a_vehicle_may_suggest_its_pantographs() {
    // eu07/maszyna#461: an ET41 doesn't shunt with all of its four pantographs up
    let ai = AiHints {
        pantographs: 1,
        shunting_pantographs: 2,
        ..AiHints::default()
    };
    let (mut yard, id) = electric("", ai);
    assert_eq!(pantographs(&mut yard, id), [Hint::RearPantographDown]);
    yard.with(id, |driver, _| driver.assignment.list.set_current(Orders::SHUNT));
    assert_eq!(pantographs(&mut yard, id), [Hint::FrontPantographDown]);
    // one with none for shunting goes by the usual rule there too
    let ai = AiHints {
        pantographs: 3,
        ..AiHints::default()
    };
    let (mut yard, id) = electric("", ai);
    assert_eq!(pantographs(&mut yard, id), []);
}

#[test]
fn he_runs_without_current_or_with_the_pantographs_down_where_the_line_wants_it() {
    let (mut yard, id) = electric("", AiHints::default());
    own(&mut yard, id).controllers.main = 5;
    yard.say(id, "Overhead", [0.0, 0.0]);
    assert!(pantographs(&mut yard, id).contains(&Hint::ControllerToZero));
    yard.say(id, "Overhead", [0.0, 1.0]);
    let down = [
        Hint::ControllerToZero,
        Hint::FrontPantographDown,
        Hint::RearPantographDown,
    ];
    assert_eq!(pantographs(&mut yard, id), down);
    yard.say(id, "Overhead", [0.0, -1.0]);
    assert_eq!(pantographs(&mut yard, id), [Hint::FrontPantographDown]);
    // by the track under the pantographs
    for (word, expected) in [("overhead 0", false), ("overhead 1", true)] {
        let (mut yard, id) = electric(word, AiHints::default());
        own(&mut yard, id).controllers.main = 5;
        let found = pantographs(&mut yard, id);
        assert!(found.contains(&Hint::ControllerToZero), "{word}");
        assert_eq!(found.contains(&Hint::RearPantographDown), expected, "{word}");
    }
}

#[test]
fn a_triple_valve_in_lap_with_empty_cylinders_does_not_hold_the_train() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.put("v", "line", 200.0, |fiz| {
        fiz.brakes.distributor = DistributorKind::W;
    });
    yard.man(id, false);
    // the pipe, the auxiliary reservoir and the cylinders
    let mut goes = |pipe: f64, auxiliary: f64, cylinder: f64| {
        let air = &mut own(&mut yard, id).air;
        air.brake_pipe.pressure = pipe;
        air.brakes.cylinder_pressure = cylinder;
        assert!(!air.brakes.distributor.has_control_reservoir());
        let base = air.brakes.distributor.base_mut();
        base.auxiliary.fill(auxiliary);
        base.status = BrakeStatus::HOLD;
        yard.with(id, |driver, scene| driver.determine_consist_state(scene));
        yard.driver(id).train.ready
    };
    assert!(goes(5.0, 5.0, 0.0), "the ET21 as it is put on the tracks");
    assert!(!goes(5.0, 5.0, 0.3), "there is something in the cylinders");
    assert!(!goes(4.7, 5.0, 0.0), "it is about to brake");
}

#[test]
fn the_computer_brakes_a_train_whose_engine_is_off() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let brake = |fiz: &mut FizDef| {
        fiz.brakes.system = BrakeSystem::Pneumatic;
        fiz.brakes.handle = HandleKind::FV4a;
        fiz.brakes.handle_positions = 6;
        // no air for the main reservoir: the engine can't be got ready
        fiz.air.main_reservoir_volume = 1.0;
    };
    let id = yard.put("engine", "line", 700.0, brake);
    let coach = yard.put("coach", "line", 686.0, brake);
    yard.couple(&[id, coach]);
    yard.man(id, false);
    yard.say(id, "SetVelocity", [100.0, 0.0]);
    let mut handle_after = |stands: bool, person: bool| {
        let body = &mut own(&mut yard, id).body;
        body.velocity = if stands { 0.0 } else { 20.0 };
        body.speed = body.velocity * 3.6;
        yard.with(id, |driver, _| {
            driver.person = person;
            driver.braking.handle = 0.0;
            driver.power.engine_active = false;
        });
        for _ in 0..4 {
            // the end of the track is near
            let handle = yard.with(id, |driver, scene| {
                driver.update(scene, 2.0);
                assert!(!driver.power.engine_active);
                driver.braking.handle
            });
            // no physics here to move the valve
            own(&mut yard, id).air.brakes.levers.handle_smooth = handle;
        }
        yard.driver(id).braking.handle
    };
    assert!(handle_after(false, false) > 0.0);
    assert!(handle_after(false, true) <= 0.0, "a person gets no such step");
}

#[test]
fn he_sounds_the_horn_before_the_train_sets_off() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let id = yard.put("v", "line", 200.0, |fiz| fiz.control.main_positions = 10);
    yard.man(id, false);
    let look = |yard: &mut Yard| yard.with(id, |driver, scene| driver.control_horns(scene));
    yard.with(id, |driver, _| {
        driver.flags.start_horn = true;
        driver.train.ready = true;
    });
    yard.say(id, "SetVelocity", [40.0, -1.0]);
    assert!(yard.driver(id).flags.start_horn_now);
    look(&mut yard);
    assert!(
        own(&mut yard, id).cab.horns.is_none(),
        "not before he gives power"
    );
    own(&mut yard, id).controllers.main = 1;
    look(&mut yard);
    assert_eq!(own(&mut yard, id).cab.horns, Horns(1));
    let driver = yard.driver(id);
    assert_eq!((driver.timers.warning, driver.flags.start_horn_done), (0.3, true));
    // for as long as it is to sound
    yard.with(id, |driver, scene| driver.update_timers(scene, 0.5));
    look(&mut yard);
    assert!(own(&mut yard, id).cab.horns.is_none());
}

#[test]
fn wheels_which_slip_get_sand_and_less_power() {
    let (mut yard, id) = electric("", AiHints::default());
    let look = |yard: &mut Yard| hints(yard, id, |driver, scene| driver.control_wheelslip(scene));
    let state = own(&mut yard, id);
    state.controllers.main = 5;
    state.traction.force = 40_000.0;
    state.body.wheels.slipping = true;
    state.body.sand.amount = 100.0;
    state.body.speed = 60.0;
    assert_eq!(look(&mut yard), [Hint::SandOn, Hint::PowerLess]);
    assert_eq!(yard.driver(id).character.fails, 1);
    // setting off, sand stays on until the train runs, with a step less a second
    own(&mut yard, id).body.speed = 2.0;
    assert_eq!(look(&mut yard), [Hint::SandOn, Hint::PowerLess]);
    assert_eq!(look(&mut yard), [Hint::SandOn]);
    assert!(yard.driver(id).power.sanded_start);
    own(&mut yard, id).body.wheels.slipping = false;
    yard.with(id, |driver, scene| driver.control_wheelslip(scene));
    assert!(yard.driver(id).power.sanded_start);
    let state = own(&mut yard, id);
    state.body.speed = 60.0;
    state.body.sand.dosing = true;
    assert_eq!(look(&mut yard), [Hint::SandOff]);
    assert!(!yard.driver(id).power.sanded_start);
}

#[test]
fn he_acknowledges_what_asks_for_it() {
    let (mut yard, id) = person_in("", |fiz| {
        fiz.control.security.vigilance = true;
        fiz.control.security.cab_signal = true;
        fiz.control.security.separate_acknowledge = true;
    });
    let look = |yard: &mut Yard| {
        hints(yard, id, |driver, scene| {
            driver.control_security_system(scene, DT)
        })
    };
    assert!(!look(&mut yard).contains(&Hint::AcknowledgeAlerter));
    let state = own(&mut yard, id);
    let values = [999.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0];
    assert!(state.security.protection.security.restore(&values));
    let found = look(&mut yard);
    assert!(
        found.contains(&Hint::AcknowledgeAlerter) && found.contains(&Hint::AcknowledgeCabSignal),
        "{found:?}"
    );
    assert!(!found.contains(&Hint::DirectionForward));
    // with the reverser in neutral it has to be moved, but not in an electric multiple unit
    for (kind, moves) in [(TrainKind::Generic, true), (TrainKind::Emu, false)] {
        let (mut yard, id) = person_in("", |fiz| fiz.body.kind = kind);
        let state = own(&mut yard, id);
        assert!(state.security.protection.security.restore(&values));
        state.controllers.direction = 0;
        let found = hints(&mut yard, id, |driver, scene| {
            driver.control_security_system(scene, DT)
        });
        assert!(found.contains(&Hint::AcknowledgeAlerter), "{found:?}");
        assert_eq!(found.contains(&Hint::DirectionForward), moves, "{kind:?}");
    }
}

#[test]
fn stopped_by_radio_he_waits_and_switches_it_off_and_on() {
    let (mut yard, id) = person_in("", |fiz| {
        fiz.brakes.handle = HandleKind::FV4a;
        fiz.brakes.handle_positions = 6;
        fiz.brakes.system = BrakeSystem::Pneumatic;
        fiz.control.security.radio_stop = true;
        fiz.control.security.given = true;
    });
    let state = own(&mut yard, id);
    (state.cab.radio, state.cab.radio_fuse) = (false, true);
    state.electrics.low_voltage.power_24v = true;
    // it isn't heard with the radio off
    yard.act(|around, drivers| drivers.radio_stop(around, id));
    assert_eq!(yard.told(), []);
    own(&mut yard, id).cab.radio = true;
    yard.act(|around, drivers| drivers.radio_stop(around, id));
    assert_eq!(yard.told(), [Told::RadioStop]);
    let state = own(&mut yard, id);
    assert_eq!(state.pending_command.command, Some(WireCommand::EmergencyBrake));
    // the vehicle does it in its next step, if its radio has power
    assert!(state.security.protection.radio_stop(true));
    let look = |yard: &mut Yard| {
        hints(yard, id, |driver, scene| {
            driver.control_security_system(scene, DT)
        })
    };
    let waited = (0..20)
        .take_while(|_| !look(&mut yard).contains(&Hint::RadioOff))
        .count();
    assert_eq!(waited, 6);
}

#[test]
fn the_radio_is_switched_on_again_after_a_while() {
    let (mut yard, id) = person_in("", |_| {});
    let state = own(&mut yard, id);
    (state.cab.radio, state.cab.radio_fuse) = (false, false);
    yard.with(id, |driver, _| driver.timers.radio = 5.0);
    let look = |yard: &mut Yard| {
        hints(yard, id, |driver, scene| {
            driver.control_security_system(scene, DT)
        })
    };
    let waited = (0..20)
        .take_while(|_| look(&mut yard) != [Hint::RadioFuseOn, Hint::RadioOn])
        .count();
    assert_eq!(waited, 6);
}

#[test]
fn the_compartments_are_lit_in_the_dark() {
    let (mut yard, id) = person_in("", |_| {});
    let look = |yard: &mut Yard| hints(yard, id, |driver, scene| driver.control_compartment_lights(scene));
    for (brightness, on, expected) in [
        (0.3, false, &[Hint::TrainLightsOn][..]),
        (0.37, false, &[]),
        (0.37, true, &[]),
        (0.3, true, &[]),
        (0.5, true, &[Hint::TrainLightsOff]),
    ] {
        yard.brightness = brightness;
        own(&mut yard, id).electrics.lights.compartments.enabled = on;
        assert_eq!(look(&mut yard), expected, "{brightness} {on}");
    }
}

#[test]
fn the_clocks_go_on_and_the_time_he_stands_with_them() {
    let (mut yard, id) = person_in("", |_| {});
    yard.with(id, |driver, scene| {
        driver.wait(10.0);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        for _ in 0..4 {
            driver.update_timers(scene, 0.5);
        }
        assert_eq!(
            (driver.timers.stop, driver.timers.idle, driver.timers.elapsed),
            (-8.0, 2.0, 2.0)
        );
    });
    own(&mut yard, id).body.speed = 10.0;
    yard.with(id, |driver, scene| {
        driver.update_timers(scene, 0.5);
        assert_eq!(driver.timers.idle, 0.0);
    });
}
