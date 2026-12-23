// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_door_closure.cpp
//! The signalling of the closed doors of a train: the state of each vehicle's doors and that of the whole train, the most
//! severe of its vehicles. A door alone has its tests in `rsz_physics::doors`.

use rsz_physics::VehicleCommand as C;
use rsz_physics::doors::{closure_of, door_closure_lamp, door_closure_lamp_lit};
use rsz_physics::types::{DoorClosure, Scope, Side};

use crate::driven::Driven;
use crate::train::{Text, Train};

const STATES: [DoorClosure; 4] = [
    DoorClosure::None,
    DoorClosure::Locked,
    DoorClosure::Released,
    DoorClosure::Open,
];

fn closure(train: &Train, index: usize) -> DoorClosure {
    closure_of(train.vehicle(index).definition(), train.state(index))
}

/// Of the whole train, as its driver gathers it.
fn of_all(train: &Train) -> DoorClosure {
    let all = (0..train.ids.len()).map(|index| closure(train, index));
    all.max().unwrap_or(DoorClosure::None)
}

fn permit(side: Side, on: bool) -> C {
    C::PermitDoors {
        side,
        on,
        scope: Scope::Consist,
    }
}

fn operate(side: Side, open: bool, scope: Scope) -> C {
    C::OperateDoors { side, open, scope }
}

fn started(paths: &[&str]) -> Option<Driven> {
    let mut driven = Driven::new(paths, 0.0)?;
    driven.start_up();
    Some(driven)
}

#[test]
fn the_lamp_is_lit_for_locked_doors_blinks_for_released_ones_and_is_dark_for_open_ones() {
    for lit in [true, false] {
        let lamps = STATES.map(|state| door_closure_lamp(state, lit));
        assert_eq!(lamps, [false, true, lit, false]);
    }
    // a train takes the most severe state of its vehicles
    assert!(STATES.is_sorted());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_unit_with_permits_is_locked_released_and_open_in_any_of_its_cars() {
    let Some(mut unit) = started(&["elf_v1/21we-a", "elf_v1/21we-b", "elf_v1/21we-c"]) else {
        return;
    };
    // closed with no permit: no door can be opened
    for index in 0..3 {
        assert_eq!(closure(&unit.train, index), DoorClosure::Locked);
    }

    unit.cab(permit(Side::Left, true));
    unit.drive(2);
    assert_eq!(closure(&unit.train, 2), DoorClosure::Released);
    assert_eq!(of_all(&unit.train), DoorClosure::Released);

    // the last car opens its own door; the cab's own stay closed, the train is open all the same
    unit.train.command(2, operate(Side::Left, true, Scope::Local));
    unit.drive(5);
    assert_eq!(closure(&unit.train, 0), DoorClosure::Released);
    assert_eq!(closure(&unit.train, 2), DoorClosure::Open);
    assert_eq!(of_all(&unit.train), DoorClosure::Open);

    // closed, the steps stay out under the permit, and a step out isn't a closed door
    unit.train.command(2, operate(Side::Left, false, Scope::Local));
    unit.cab(operate(Side::Left, false, Scope::Consist));
    unit.drive(10);
    assert!(unit.train.state(2).doors.sides[Side::Left].position <= 0.0);
    assert_eq!(of_all(&unit.train), DoorClosure::Open);

    unit.cab(permit(Side::Left, false));
    unit.drive(10);
    assert_eq!(of_all(&unit.train), DoorClosure::Locked);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_doors_of_a_unit_without_permits_are_released_at_a_standstill() {
    let cars = ["en57_v1/5bgaiii_led_spot", "en57_v1/6ba_840", "en57_v1/5bgb"];
    let Some(mut unit) = Driven::new(&cars, 0.0) else {
        return;
    };
    // its doors need no more than the battery and a cab, and these three cars make no unit which could run
    unit.cab(C::BatterySwitch {
        on: true,
        scope: Scope::Consist,
    });
    assert!(unit.cab(C::CabActivisation { enforce: false }));
    unit.drive(5);
    let needs = |unit: &Driven, index: usize| unit.train.vehicle(index).definition().fiz.doors.permit_needed;
    assert!(!needs(&unit, 0) && needs(&unit, 1));
    // the door lock engages only once the train runs, till then the end cars' doors can be opened
    assert_eq!(closure(&unit.train, 0), DoorClosure::Released);
    assert_eq!(closure(&unit.train, 1), DoorClosure::Locked);
    assert_eq!(of_all(&unit.train), DoorClosure::Released);
    unit.cab(operate(Side::Right, true, Scope::Consist));
    unit.drive(10);
    assert_eq!(of_all(&unit.train), DoorClosure::Open);
    unit.cab(operate(Side::Right, false, Scope::Consist));
    unit.drive(10);
    assert_eq!(of_all(&unit.train), DoorClosure::Released);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_locomotive_has_no_doors_to_signal_its_coach_does() {
    let Some(mut train) = started(&["4e_v1/4e", "bdhpumn_v3/bdhpumn"]) else {
        return;
    };
    assert_eq!(closure(&train.train, 0), DoorClosure::None);
    train.cab(permit(Side::Right, true));
    train.cab(operate(Side::Right, true, Scope::Consist));
    train.drive(10);
    assert_eq!(closure(&train.train, 1), DoorClosure::Open);
    assert_eq!(of_all(&train.train), DoorClosure::Open);
}

#[test]
fn without_the_signalling_the_lamp_shows_the_lock_of_the_vehicles_own_doors() {
    for signalled in [false, true] {
        let mut text = Text::wagon();
        if signalled {
            text = text.set("Doors:", "DoorClosureSignal", "Yes");
        }
        let train = Train::of(text.read());
        let definition = train.vehicle(0).definition();
        assert_eq!(definition.fiz.doors.closure_signal, signalled);
        let mut state = train.state(0).clone();
        for locked in [true, false] {
            state.doors.locked = locked;
            for (consist, lit) in STATES
                .into_iter()
                .flat_map(|state| [(state, true), (state, false)])
            {
                let wanted = if signalled {
                    door_closure_lamp(consist, lit)
                } else {
                    locked
                };
                assert_eq!(
                    door_closure_lamp_lit(definition, &state, consist, lit),
                    wanted,
                    "{consist:?}"
                );
            }
        }
    }
}
