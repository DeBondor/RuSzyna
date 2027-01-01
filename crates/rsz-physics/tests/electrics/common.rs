// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/scenario.cpp, tests/unit/drive.cpp
//! What the tests on driven trains share.

use std::sync::Arc;

use rsz_core::End;
use rsz_physics::controllers::{check_eimic, check_speed_ctrl, field_shunting, positions, rows};
use rsz_physics::electrics::collector_min_voltage;
use rsz_physics::electrics::train_line::trainset_high_voltage;
use rsz_physics::state::VehicleState;
use rsz_physics::traction::state::MainCircuit;
use rsz_physics::types::{Operation, Relays, Scope};
use rsz_physics::{VehicleCommand as C, VehicleDefinition};
use rsz_vehicle_def::fiz::EngineKind;

use crate::driven::Driven;
use crate::train::{FULL_COUPLING, Train};

/// The voltage of the wire \[V\].
pub const WIRE: f64 = 3000.0;
pub const WHOLE: Scope = Scope::Consist;

/// Vehicles joined by everything there is, standing under the wire, the driver in the first one.
pub fn train_of(definitions: Vec<Arc<VehicleDefinition>>) -> Driven {
    let first = |found: &dyn Fn(&VehicleDefinition) -> bool| {
        definitions
            .iter()
            .position(|definition| found(definition))
            .unwrap_or(0)
    };
    let engine = first(&|definition| definition.power() > 1.0);
    let pantographs = first(&|definition| definition.has_collectors());
    let mut train = Train::new();
    train.rig.voltage = WIRE;
    for (index, definition) in definitions.into_iter().enumerate() {
        train.add(definition, i32::from(index == 0), FULL_COUPLING, 0.0);
    }
    Driven {
        train,
        lead: 0,
        engine,
        pantographs,
    }
}

/// The vehicle with the driver in it, which has the engine too unless the test says otherwise.
pub fn state(driven: &Driven) -> &VehicleState {
    driven.train.state(0)
}

pub fn circuit(driven: &Driven) -> &MainCircuit {
    &state(driven).traction.main
}

/// Whether the line breaker is closed.
pub fn closed(driven: &Driven) -> bool {
    circuit(driven).line_breaker.closed
}

/// The current of the motors \[A\], without a sign.
pub fn current(driven: &Driven) -> f64 {
    state(driven).traction.motor_current.abs()
}

pub fn speed(driven: &Driven) -> f64 {
    state(driven).body.speed
}

pub fn main_switch(driven: &mut Driven, on: bool) -> bool {
    driven.cab(C::MainSwitch { on, scope: WHOLE })
}

/// One pantograph's switch.
pub fn pantograph(driven: &mut Driven, end: End, operation: Operation) {
    driven.cab(C::OperatePantographValve {
        end,
        operation,
        scope: WHOLE,
    });
}

/// The master controller down at once.
pub fn to_zero(driven: &mut Driven) {
    while driven.cab(C::DecMainCtrl { speed: 2 }) {}
    while driven.cab(C::DecMainCtrl { speed: 1 }) {}
}

/// The master controller to a position, a notch at a time without a pause.
pub fn move_to(driven: &mut Driven, position: i32) {
    while state(driven).controllers.main < position && driven.cab(C::IncMainCtrl { speed: 1 }) {}
    while state(driven).controllers.main > position && driven.cab(C::DecMainCtrl { speed: 1 }) {}
    assert_eq!(state(driven).controllers.main, position);
}

/// The line breaker closed: with the controllers at zero, the relays reset first; a mechanical diesel started on the first
/// position which gives it fuel.
fn close_line_breaker(driven: &mut Driven) {
    let engine = driven.engine;
    while driven.train.command(engine, C::DecMainCtrl { speed: 2 }) {}
    driven.train.command(engine, C::DecScndCtrl { speed: 2 });
    let relays = Relays(Relays::MAIN_GROUND.0 | Relays::MOTOR_OVERLOAD.0 | Relays::CONVERTER_PRIMARY.0);
    driven.cab(C::RelayReset { relays, scope: WHOLE });
    let definition = driven.train.vehicle(engine).definition().clone();
    if definition.engine() == EngineKind::DieselEngine {
        let has_fuel = |driven: &Driven| {
            rows::resistors(&definition, driven.train.state(engine).controllers.main).motors != 0
        };
        while !has_fuel(driven) && driven.train.command(engine, C::IncMainCtrl { speed: 1 }) {}
    }
    main_switch(driven, true);
}

/// The pumps and the heater of the water of a diesel, and the pumps of its oil and fuel.
fn prepare_diesel(driven: &mut Driven) {
    let (on, scope) = (true, WHOLE);
    let engine = driven.engine;
    driven.cab(C::OilPumpSwitch { on, scope });
    for command in [
        C::WaterPumpBreakerSwitch { on, scope },
        C::WaterPumpSwitch { on, scope },
        C::WaterHeaterBreakerSwitch { on, scope },
        C::WaterHeaterSwitch { on, scope },
    ] {
        driven.train.command(engine, command);
    }
    driven.cab(C::FuelPumpSwitch { on, scope });
}

/// What runs behind the closed line breaker, and the switch of the field shunting of a diesel-electric which has one.
fn switch_auxiliaries_on(driven: &mut Driven) {
    let scope = WHOLE;
    driven.cab(C::ConverterSwitch { on: true, scope });
    driven.cab(C::CompressorSwitch { on: true, scope });
    let definition = driven.train.vehicle(0).definition().clone();
    if definition.fiz.engine.motor_blowers.speed != 0.0 {
        for end in End::BOTH {
            driven.cab(C::MotorBlowersSwitchOff {
                on: false,
                end,
                scope,
            });
            driven.cab(C::MotorBlowersSwitch { on: true, end, scope });
        }
    }
    if definition.engine() == EngineKind::DieselElectric && field_shunting::has_switch(&definition) {
        driven.cab(C::AutoRelaySwitch { on: true });
    }
}

/// Makes a train of any kind ready to run, an action a second as the driver of the computer does, for so many seconds at most.
/// Whether it got ready.
pub fn try_to_start(driven: &mut Driven, seconds: u32) -> bool {
    let engine = driven.engine;
    let definition = driven.train.vehicle(engine).definition().clone();
    let diesel = matches!(
        definition.engine(),
        EngineKind::DieselEngine | EngineKind::DieselElectric
    );
    let collector = driven
        .train
        .vehicle(driven.pantographs)
        .definition()
        .has_collectors();
    let is_closed = |driven: &Driven| driven.train.state(engine).traction.main.line_breaker.closed;
    let mut auxiliaries = false;
    for _ in 0..seconds {
        driven.cab(C::BatterySwitch {
            on: true,
            scope: WHOLE,
        });
        driven.cab(C::CabActivisation { enforce: false });
        if diesel {
            prepare_diesel(driven);
        }
        if definition.fiz.control.starts.pantographs_require_line_breaker && !is_closed(driven) {
            driven.forward();
            close_line_breaker(driven);
        }
        if collector {
            driven.raise_pantographs();
        }
        let own = driven
            .train
            .state(engine)
            .electrics
            .pantograph_circuit
            .supply_voltage;
        let voltage = driven
            .train
            .turn(engine, |turn| trainset_high_voltage(turn))
            .max(own);
        // by the supply system it is set to, of a vehicle which has them
        let least = collector_min_voltage(&definition, driven.train.state(engine));
        if !collector || voltage > least {
            // a direction first: the relays are reset only with one set
            driven.forward();
            if is_closed(driven) {
                switch_auxiliaries_on(driven);
                auxiliaries = true;
            } else {
                close_line_breaker(driven);
            }
        }
        driven.drive(1);
        if auxiliaries && driven.is_ready() {
            return true;
        }
    }
    false
}

/// Makes a train ready to run.
#[track_caller]
pub fn start_up(driven: &mut Driven) {
    let ready = try_to_start(driven, 300);
    let main = &driven.train.state(driven.engine).traction.main;
    assert!(ready, "it didn't get ready: {main:?}");
}

/// The driver attends to the vigilance device and the cab signal.
pub fn attend(driven: &mut Driven) {
    if state(driven).security.protection.security.is_cab_signal_lit() {
        driven.cab(C::CabSignalReset);
    }
    if state(driven).security.protection.security.is_blinking() {
        driven.cab(C::SecuritySystemReset);
    }
}

/// Goes on until something is so, for so many seconds at most.
pub fn wait_for(driven: &mut Driven, seconds: u32, done: impl Fn(&Driven) -> bool) {
    for _ in 0..seconds {
        if done(driven) {
            return;
        }
        driven.drive(1);
    }
}

/// Lets the brakes go, sets the reverser forward and waits for the air.
pub fn get_going(driven: &mut Driven) {
    driven.release_brakes();
    driven.forward();
    driven.drive(20);
}

/// Up to full power, a notch a second, and then so many seconds more. A driver waits first until every pressure switch of the
/// train lets the motors start.
pub fn full_power(driven: &mut Driven, seconds: u32) {
    let trains = driven.train.ids.len();
    wait_for(driven, 120, |driven| {
        (0..trains).all(|index| !driven.train.state(index).traction.main.relays.pressure_switch)
    });
    let engine = driven.engine;
    driven.train.command(engine, C::IncMainCtrl { speed: 1 });
    wait_for(driven, 90, |driven| {
        driven.train.state(engine).traction.main.contactors.closed
    });
    for _ in 0..60 {
        let vehicle = driven.train.vehicle(engine);
        if positions::is_max_power(vehicle.definition(), &vehicle.state) {
            break;
        }
        driven.train.command(engine, C::IncMainCtrl { speed: 1 });
        driven.drive(1);
    }
    driven.drive(seconds);
}

/// A key of a definition changed: its section, the key and the value.
pub type Change<'a> = (&'a str, &'a str, &'a str);

/// The Dragon 2 of the installation with keys changed: the locomotive the original tries its induction drives on.
pub fn dragon(changes: &[Change<'_>]) -> Option<Driven> {
    let mut dragon = Driven::alone(crate::train::changed("pkp/e6act_v2/e6acta", changes)?);
    dragon.train.rig.voltage = WIRE;
    Some(dragon)
}

/// Ready to run with its brakes let go and the reservoir of its distributor full again (`await_release`).
#[track_caller]
pub fn ready(driven: &mut Driven) {
    start_up(driven);
    driven.release_brakes();
    let released = |driven: &Driven| {
        let distributor = &driven.train.brakes(0).distributor;
        distributor.electrodynamic_pressure() <= 0.05 && distributor.base().auxiliary_pressure() >= 4.95
    };
    wait_for(driven, 300, released);
    assert!(released(driven), "the brakes don't let go");
}

/// The master controller to its full power position at once.
pub fn notch_up(driven: &mut Driven) {
    for _ in 0..60 {
        let vehicle = driven.train.vehicle(0);
        if positions::is_max_power(vehicle.definition(), &vehicle.state) {
            break;
        }
        driven.cab(C::IncMainCtrl { speed: 1 });
    }
}

/// So many steps with the speed held \[km/h\].
pub fn hold(driven: &mut Driven, speed: f64, steps: u32) {
    for step in 0..steps {
        driven.train.rig.push(speed / 3.6);
        driven.train.step();
        if step % 100 == 0 {
            attend(driven);
        }
    }
}

/// Goes on without the blending of the train, which runs for the vehicle with the driver alone: as the tests of the original do,
/// which step the vehicle by itself. What it has set goes with it.
pub fn unblended(driven: &mut Driven) {
    let state = &mut driven.train.vehicle_mut(0).state;
    state.driver = None;
    state.controllers.analog = 0.0;
    state.controllers.shunt_mode_allowed = false;
}

/// What the vehicle with the driver counts in a frame, but for the blending: what it knows of the pipe of its train is its own,
/// and what the controller asks of the motors (`test::vehicle::step`).
pub fn count_alone(driven: &mut Driven) {
    let (pipe, dt) = (driven.train.pipe(0), driven.train.dt);
    driven.train.turn(0, |turn| {
        turn.state_mut().air.brakes.equivalent_pipe_pressure = pipe;
        check_eimic(turn, dt);
        check_speed_ctrl(turn, dt);
        let controllers = &mut turn.state_mut().controllers;
        let demand = controllers.integrated.demand;
        controllers.integrated.effective = demand.min(controllers.speed_control.limit);
    });
}

/// So many steps of it with the speed held \[km/h\].
pub fn hold_alone(driven: &mut Driven, speed: f64, steps: u32) {
    for _ in 0..steps {
        count_alone(driven);
        hold(driven, speed, 1);
    }
}
