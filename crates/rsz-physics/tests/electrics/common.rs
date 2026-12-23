// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/scenario.cpp
//! What the tests on driven trains share.

use rsz_core::End;
use rsz_physics::VehicleCommand as C;
use rsz_physics::controllers::positions;
use rsz_physics::state::VehicleState;
use rsz_physics::traction::state::MainCircuit;
use rsz_physics::types::{Operation, Scope};

use crate::driven::Driven;

/// The voltage of the wire \[V\].
pub const WIRE: f64 = 3000.0;
pub const WHOLE: Scope = Scope::Consist;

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
    wait_for(driven, 90, |driven| driven.train.state(engine).traction.main.contactors.closed);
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
