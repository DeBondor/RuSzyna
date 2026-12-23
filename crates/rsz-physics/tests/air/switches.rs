// SPDX-License-Identifier: MPL-2.0
//! The switches of the brakes and of the compressor: what each does to its vehicle, and which of the vehicles coupled with it
//! follow.

use std::sync::Arc;

use rsz_brakes::{BrakeStatus, HandlePosition, UniversalButtons};
use rsz_physics::types::Scope;
use rsz_physics::{VehicleCommand, VehicleDefinition};
use rsz_vehicle_def::fiz::{
    BrakePressure, CompressorPreset, CompressorSupply, Couplings, FizDef, HandleKind, LocalBrakeKind, Start,
    TrainKind,
};

use crate::train::{FULL_COUPLING, HOOK_AND_BRAKE_HOSE, Text, Train, assert_near};

/// The wagon of the tests with changes to what was read.
fn with(change: impl FnOnce(&mut FizDef)) -> Arc<VehicleDefinition> {
    let mut fiz = Text::wagon().read().fiz.clone();
    change(&mut fiz);
    VehicleDefinition::new("test", fiz).unwrap()
}

/// Two vehicles of a definition, the first one with its front cab switched on.
fn pair(definition: &Arc<VehicleDefinition>, couplings: Couplings) -> Train {
    let mut train = Train::new();
    train.add(definition.clone(), 0, Couplings::default(), 0.0);
    train.add(definition.clone(), 0, couplings, 0.0);
    train.vehicle_mut(0).state.cab.active = 1;
    train
}

/// The battery of all vehicles, whose voltage lasts till the next step.
fn voltage(train: &mut Train, on: bool) {
    for index in 0..train.ids.len() {
        train.vehicle_mut(index).state.electrics.low_voltage.power_24v = on;
    }
}

fn sprung() -> Arc<VehicleDefinition> {
    with(|fiz| {
        let spring = &mut fiz.brakes.spring;
        spring.present = true;
        spring.volume = 10.0;
        spring.max_force = 4.0;
        spring.max_set_pressure = 5.0;
        spring.reset_pressure = 4.8;
        spring.min_force_pressure = 4.5;
        spring.pressure_on = 3.5;
        spring.pressure_off = 4.0;
        // the flow isn't multiplied by the time of the step: more than this overshoots
        spring.valve_off_area = 0.0005;
        spring.valve_on_area = 0.0005;
        spring.control_couplings = Couplings::CONTROL.0.cast_signed();
        fiz.brakes.max_force = 0.0;
    })
}

/// Keeps the main pipe of a vehicle at 8 bar for a time.
fn run_fed(train: &mut Train, seconds: f64) {
    for _ in 0..(seconds / train.dt).round() as u64 {
        for index in 0..train.ids.len() {
            train.vehicle_mut(index).state.air.main_pipe.reservoir.fill(8.0);
        }
        train.step();
    }
}

#[test]
fn the_spring_brake_is_switched_along_the_train_with_a_voltage_only() {
    let activate = |on| VehicleCommand::SpringBrakeActivate { on };
    for (couplings, follows) in [(FULL_COUPLING, true), (HOOK_AND_BRAKE_HOSE, false)] {
        let mut train = pair(&sprung(), couplings);
        voltage(&mut train, true);
        // one is put down with it on
        assert!(train.command(0, activate(false)));
        assert!(!train.brakes(0).spring.activate);
        assert_eq!(train.brakes(1).spring.activate, !follows);
        voltage(&mut train, false);
        assert!(!train.command(0, activate(true)));
        assert!(!train.brakes(0).spring.activate);
        voltage(&mut train, true);
        assert!(train.command(0, activate(true)));
        assert!(!train.command(0, activate(true)));
        assert!(train.brakes(1).spring.activate);
    }
    // one without its voltage neither does it nor passes it on
    let mut train = pair(&sprung(), FULL_COUPLING);
    train.add(sprung(), 0, FULL_COUPLING, 0.0);
    voltage(&mut train, true);
    train.vehicle_mut(1).state.electrics.low_voltage.power_24v = false;
    assert!(train.command(0, activate(false)));
    let on = [0, 1, 2].map(|index| train.brakes(index).spring.activate);
    assert_eq!(on, [false, true, true]);
}

#[test]
fn the_spring_brakes_without_its_air_until_its_rod_is_pulled() {
    let mut train = Train::of(sprung());
    // the other brakes released, so that the force is that of the spring alone
    train.release_hand_brake(0);
    train.hold_pipe(0, 5.0);
    voltage(&mut train, true);
    train.command(0, VehicleCommand::SpringBrakeActivate { on: false });
    run_fed(&mut train, 60.0);
    let released = train.brakes(0).spring.clone();
    assert!(released.ready && !released.active);
    assert_near(released.pressure, 5.0, 0.01);
    assert_eq!(train.force(0), 0.0);
    assert!(
        !train.command(0, VehicleCommand::SpringBrakeRelease),
        "it has its air"
    );

    voltage(&mut train, true);
    assert!(train.command(0, VehicleCommand::SpringBrakeActivate { on: true }));
    run_fed(&mut train, 10.0);
    assert!(train.brakes(0).spring.active);
    assert!(train.brakes(0).spring.pressure < 0.1);
    let force = train.force(0);
    assert!(force > 1000.0, "{force}");

    // the rod lets it go for good: only new air tensions the spring again
    assert!(train.command(0, VehicleCommand::SpringBrakeRelease));
    assert!(!train.command(0, VehicleCommand::SpringBrakeRelease));
    run_fed(&mut train, 1.0);
    assert_eq!(train.force(0), 0.0);
    voltage(&mut train, true);
    train.command(0, VehicleCommand::SpringBrakeActivate { on: false });
    run_fed(&mut train, 10.0);
    assert!(train.brakes(0).spring.ready);
}

#[test]
fn a_spring_brake_shut_off_gets_no_air() {
    let mut train = Train::of(sprung());
    voltage(&mut train, true);
    train.command(0, VehicleCommand::SpringBrakeActivate { on: false });
    assert!(train.command(0, VehicleCommand::SpringBrakeShutOff { on: true }));
    assert!(!train.command(0, VehicleCommand::SpringBrakeShutOff { on: true }));
    run_fed(&mut train, 10.0);
    assert!(train.brakes(0).spring.pressure < 0.1);
    assert!(train.brakes(0).spring.active);
    assert!(train.command(0, VehicleCommand::SpringBrakeShutOff { on: false }));
    run_fed(&mut train, 10.0);
    assert!(!train.brakes(0).spring.active);
}

/// A vehicle whose compressor has a programmer of two positions: off, and on with half the pressure at twice the speed.
fn programmed() -> Arc<VehicleDefinition> {
    with(|fiz| {
        fiz.air.main_reservoir_volume = 1.0;
        let compressor = &mut fiz.air.compressor;
        compressor.speed = 0.05;
        (compressor.min_pressure, compressor.max_pressure) = (7.0, 8.0);
        compressor.supply = CompressorSupply::MainCircuit;
        compressor.start = Start::Manual;
        let preset = |allow, speed_factor, factor| CompressorPreset {
            allow,
            speed_factor,
            min_factor: factor,
            max_factor: factor,
        };
        compressor.presets = vec![preset(1.0, 1.0, 1.0), preset(2.0, 2.0, 0.5)];
        compressor.preset_positions = 2;
    })
}

#[test]
fn the_programmer_of_the_compressors_works_them_along_the_unit() {
    let mut train = pair(&programmed(), FULL_COUPLING);
    let set = |change, scope| VehicleCommand::ChangeCompressorPreset { change, scope };
    let presets = |train: &Train| [0, 1].map(|index| train.air(index).supply.compressor.preset);
    assert_eq!(presets(&train), [1, 1]);
    // held within its positions, here and there
    assert!(train.command(0, set(7, Scope::Unit)));
    assert_eq!(presets(&train), [2, 2]);
    assert!(!train.command(0, set(2, Scope::Local)));
    assert!(train.command(0, set(-3, Scope::Local)));
    assert_eq!(presets(&train), [0, 2]);

    // the position allows it, whatever its switch says, and moves its governor
    let mut train = pair(&programmed(), FULL_COUPLING);
    let state = &mut train.vehicle_mut(0).state;
    state.air.supply.compressed_volume = 1.0;
    let run = |train: &mut Train, seconds: f64| {
        for _ in 0..(seconds / 0.01) as u64 {
            let state = &mut train.vehicle_mut(0).state;
            state.traction.main.line_breaker.closed = true;
            state.body.since_switching += 0.01;
            train.turn(0, |turn| rsz_physics::air::compressor_check(turn, 0.01));
        }
    };
    let on = VehicleCommand::CompressorSwitch {
        on: true,
        scope: Scope::Local,
    };
    assert!(train.command(0, on));
    run(&mut train, 5.0);
    assert!(!train.air(0).supply.compressor.running);
    train.command(0, set(2, Scope::Local));
    run(&mut train, 60.0);
    let supply = &train.air(0).supply;
    assert!(supply.compressor.governor_locked && !supply.compressor.running);
    assert!(
        (3.5..4.01).contains(&supply.main_reservoir_pressure),
        "{}",
        supply.main_reservoir_pressure
    );
}

#[test]
fn the_universal_buttons_ask_for_what_the_definition_gives_them() {
    let buttons = |actions: [i32; 3]| {
        with(|fiz| {
            fiz.brakes.universal_buttons = actions;
            fiz.brakes.handle = HandleKind::FV4a;
        })
    };
    let press = |train: &mut Train, button, on| {
        assert!(train.command(0, VehicleCommand::UniversalBrakeButton { button, on }));
    };
    let asked = |train: &Train| {
        let brakes = train.brakes(0);
        let asked = brakes.handle.base().buttons;
        assert_eq!(asked, brakes.distributor.base().buttons);
        assert_eq!(asked, brakes.independent_handle.base().buttons);
        asked
    };
    // the unlocking of the pipe, the high pressure with the overcharge, and the releaser on one button only
    let mut train = Train::of(buttons([2, 12, 1]));
    press(&mut train, 0, true);
    assert_eq!(asked(&train), UniversalButtons::NONE, "without a voltage");
    assert!(!train.brakes(0).pipe_lock.unlock_pressed);
    voltage(&mut train, true);
    press(&mut train, 1, true);
    let all = UniversalButtons::UNLOCK_PIPE | UniversalButtons::HIGH_PRESSURE | UniversalButtons::OVERLOAD;
    assert_eq!(asked(&train), all);
    assert!(train.brakes(0).pipe_lock.unlock_pressed);
    press(&mut train, 0, false);
    press(&mut train, 1, false);
    assert!(!train.brakes(0).pipe_lock.unlock_pressed);
    press(&mut train, 2, true);
    assert_eq!(asked(&train), UniversalButtons::RELEASE);
    let releases = |train: &Train| {
        let status = train.brakes(0).distributor.base().status;
        status.contains(BrakeStatus::RELEASER)
    };
    assert!(!releases(&train), "only one of the three has it");
    let none = VehicleCommand::UniversalBrakeButton { button: 3, on: true };
    assert!(train.rig.fleet.command(train.ids[0], none).is_err());

    // all three have it: each of them pulls the releaser
    let mut train = Train::of(buttons([1, 3, 1]));
    voltage(&mut train, true);
    press(&mut train, 1, true);
    assert!(releases(&train));
    press(&mut train, 1, false);
    assert!(!releases(&train));
}

#[test]
fn the_stabiliser_takes_the_pressure_over_as_the_handle_passes_the_filling_positions() {
    let mut train = Train::of(with(|fiz| {
        fiz.brakes.handle = HandleKind::FV4a;
        fiz.brakes.handle_positions = 6;
        let entry = |pipe| BrakePressure {
            pipe,
            ..fiz.brakes.pressure_table[&-2].clone()
        };
        fiz.brakes.pressure_table = [(-2, -1.0), (-1, 7.0), (0, 5.0), (1, 4.6), (2, 4.4)]
            .map(|(position, pipe)| (position, entry(pipe)))
            .into();
    }));
    let put_down = train.brakes(0).pipe_limiter_pressure;
    let marked = 4.25;
    train.vehicle_mut(0).state.air.brake_pipe.pressure = marked;
    // put down cut off and not moved, it hasn't looked at the table yet, and so the first time nothing is taken over
    train.handle(0, -2.0);
    assert_eq!(train.brakes(0).levers.table_pressure, 0.0);
    train.handle(0, 1.0);
    assert_eq!(train.brakes(0).pipe_limiter_pressure, put_down);
    assert_eq!(train.brakes(0).levers.table_pressure, 4.6);
    train.handle(0, -2.0);
    assert_eq!(train.brakes(0).levers.table_pressure, -1.0);
    // out of the cut off position to the filling one: the position left has no pressure
    train.handle(0, -1.0);
    assert_eq!(train.brakes(0).pipe_limiter_pressure, put_down);
    assert_eq!(train.brakes(0).levers.table_pressure, 7.0);
    // the same further at once passes positions which have one
    train.handle(0, -2.0);
    train.handle(0, 1.0);
    assert_eq!(train.brakes(0).pipe_limiter_pressure, marked);
    // and between those with one nothing is taken
    train.vehicle_mut(0).state.air.brake_pipe.pressure = 3.0;
    train.handle(0, 2.0);
    train.handle(0, 0.0);
    assert_eq!(train.brakes(0).pipe_limiter_pressure, marked);
    assert_eq!(train.brakes(0).levers.table_pressure, 5.0);
}

/// The most pressure the independent valve has after so many seconds from being put on fully.
fn independent_after(kind: TrainKind, seconds: f64) -> f64 {
    let mut train = Train::of(with(|fiz| {
        fiz.body.kind = kind;
        fiz.air.main_reservoir_volume = 1.0;
        fiz.brakes.handle = HandleKind::FV4a;
        fiz.brakes.handle_positions = 6;
        fiz.brakes.independent_handle = HandleKind::FD1;
        fiz.brakes.local = LocalBrakeKind::Pneumatic;
        fiz.brakes.max_cylinder_pressure.local = 3.8;
    }));
    train.hold_reservoir(0, 8.0);
    train.handle_to(0, HandlePosition::CutOff);
    train.command(0, VehicleCommand::IncLocalBrakeLevel { speed: 10.0 });
    train.run(seconds);
    train.brakes(0).independent_handle.control_pressure()
}

#[test]
fn the_independent_valve_of_an_electric_unit_is_the_quick_one() {
    let locomotive = independent_after(TrainKind::Generic, 1.0);
    let railcar = independent_after(TrainKind::Dmu, 1.0);
    let unit = independent_after(TrainKind::Emu, 1.0);
    assert!(locomotive > 0.05);
    assert_eq!(railcar, locomotive);
    assert!(unit > 2.0 * locomotive, "{unit} and {locomotive}");
}

#[test]
fn without_an_active_cab_some_switches_still_reach_the_vehicle_behind() {
    // 0 as a direction is that of the front cab: out of the rear end
    let mut train = pair(&sprung(), FULL_COUPLING);
    train.vehicle_mut(0).state.cab.active = 0;
    voltage(&mut train, true);
    assert!(train.command(0, VehicleCommand::SpringBrakeActivate { on: false }));
    assert!(!train.brakes(1).spring.activate);
    // the releaser and the delay ask for a cab
    let releases = |train: &Train, index| {
        let status = train.brakes(index).distributor.base().status;
        status.contains(BrakeStatus::RELEASER)
    };
    let release = |on| VehicleCommand::BrakeReleaser { on };
    assert!(train.command(0, release(true)));
    assert_eq!([0, 1].map(|index| releases(&train, index)), [true, false]);
    assert!(train.command(0, release(false)));
    train.vehicle_mut(0).state.cab.active = 1;
    assert!(train.command(0, release(true)));
    assert_eq!([0, 1].map(|index| releases(&train, index)), [true, true]);
}
