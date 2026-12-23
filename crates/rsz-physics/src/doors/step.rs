// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/doors.cpp (door_data::Update and what it calls)
//! The doors in a step: the lock, the requests, the movement of the doors and of their steps, the timers.

use rsz_vehicle_def::fiz::{DoorControl, DoorKind, Doors};

use super::fold::{self, FoldTimes, Rocking};
use super::state::{Door, DoorState};
use crate::types::DoorClosure;

/// What the doors need to know of the vehicle in the step (`door_data::StepInputs`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DoorInputs {
    /// How fast it goes \[km/h\].
    pub speed: f64,
    /// The doors have the voltage they work on.
    pub powered: bool,
    /// The steps fold only once the door has closed.
    pub multiple_unit: bool,
    /// The passengers get in or out: the doors which close after a while stay open.
    pub exchanging_load: bool,
}

/// Who may work the doors now.
#[derive(Clone, Copy)]
struct Controls {
    local_open: bool,
    remote_open: bool,
    local_close: bool,
    remote_close: bool,
}

/// A step of the doors (`door_data::Update`). `rocking` draws how the wings of a folding door rock in its next hold; it is only
/// asked for a door which holds.
pub fn step(
    config: &Doors,
    doors: &mut DoorState,
    inputs: &DoorInputs,
    dt: f64,
    mut rocking: impl FnMut() -> Rocking,
) {
    if config.range == 0.0 {
        // the way of the original to tell the vehicles with doors
        return;
    }
    let local = |control| {
        !doors.remote_only && matches!(control, DoorControl::Passenger | DoorControl::Mixed)
    };
    let controls = Controls {
        local_open: local(config.open_control),
        remote_open: config.open_control.is_remote(),
        local_close: local(config.close_control),
        remote_close: config.close_control.is_remote(),
    };
    doors.locked = config.has_lock && doors.lock_enabled && inputs.speed >= config.lock_speed;

    let switches = Switches {
        locked: doors.locked,
        step_enabled: doors.step_enabled,
        remote_only: doors.remote_only,
    };
    for door in &mut doors.sides.0 {
        update_requests(config, door, inputs, &controls, &switches);
        move_door(config, door, inputs, dt, &mut rocking);
    }
    if doors.sides.0.iter().any(|door| door.open) && config.auto_duration > 0.0 {
        for door in doors.sides.0.iter_mut().filter(|door| door.open) {
            update_timer(config, door, inputs, dt);
        }
    }
}

/// The switches of the cab the doors of both sides go by.
struct Switches {
    locked: bool,
    step_enabled: bool,
    remote_only: bool,
}

/// The permit, the state and the requests of a door, and whether it and its step open or close (`UpdateRequests`).
fn update_requests(
    config: &Doors,
    door: &mut Door,
    inputs: &DoorInputs,
    controls: &Controls,
    switches: &Switches,
) {
    // the permit is taken back only by the lock or by the closing from the cab, and only with a switch of the presets
    door.open_permit =
        door.open_permit && (config.permit_presets.is_empty() || (!switches.locked && !door.remote_close));

    let step_out = if config.step_range != 0.0 { 1.0 } else { 0.0 };
    door.open = door.position >= config.range && (!switches.step_enabled || door.step_position >= step_out);
    door.closed = door.position <= 0.0 && door.step_position <= 0.0;
    door.door_closed = door.position <= 0.0;

    let permitted = !config.permit_needed || door.open_permit;
    door.local_open = door.local_open && !door.open && permitted;
    door.remote_open = (door.remote_open || switches.remote_only) && !door.open && permitted;
    door.local_close = door.local_close && !door.closed && (!controls.remote_open || !door.remote_open);
    door.remote_close = door.remote_close && !door.closed && (!controls.local_open || !door.local_open);

    let open_request = (controls.local_open && door.local_open)
        || (controls.remote_open && door.remote_open)
        || (config.open_control == DoorControl::Automatic && permitted && !door.open);
    let close_request = close_requested(config, door, inputs, controls);

    door.opening = !door.open
        && inputs.powered
        && !close_request
        && (door.opening || (open_request && !switches.locked));
    door.closing = !door.closed && inputs.powered && !open_request && (door.closing || close_request);
    door.step_unfolding = config.step_range != 0.0
        && switches.step_enabled
        && !switches.locked
        && door.step_position < 1.0
        && door.opening;
    door.step_folding = step_folds(config, door, switches);
    if door.opening {
        door.auto_timer = open_duration(config, door, controls);
    }
}

/// Whether the door is asked to close: by the passengers, from the cab, or by itself, over the speed, after its time or with its
/// permit taken back (`CloseRequest`).
fn close_requested(config: &Doors, door: &Door, inputs: &DoorInputs, controls: &Controls) -> bool {
    let too_fast = config.auto_velocity != -1.0 && inputs.speed > f64::from(config.auto_velocity);
    let time_over = door.auto_timer != -1.0 && door.auto_timer <= 0.0;
    let by_itself = too_fast || time_over || (config.permit_needed && !door.open_permit);
    (door.remote_close && controls.remote_close)
        || (door.local_close && controls.local_close)
        || (by_itself && door.open)
}

/// Whether the unfolded step folds: without the permission to stay out, or with the door closing, once it is about to close or
/// closed (`StepFolding`).
fn step_folds(config: &Doors, door: &Door, switches: &Switches) -> bool {
    let unfolded = door.step_position > 0.0;
    let may_fold = !switches.step_enabled
        || if config.permit_needed {
            !door.open_permit
        } else {
            door.closing
        };
    unfolded && may_fold && (door.close_delay > config.close_delay || door.position <= 0.0)
}

/// How long the opening door stays open \[s\], -1 until somebody closes it (`OpenDuration`).
fn open_duration(config: &Doors, door: &Door, controls: &Controls) -> f32 {
    let counts = (controls.local_open && door.local_open)
        || (controls.remote_open && door.remote_open && config.auto_include_remote);
    if counts { config.auto_duration } else { -1.0 }
}

/// Moves a door and its step as they open or close (`Move`).
fn move_door(
    config: &Doors,
    door: &mut Door,
    inputs: &DoorInputs,
    dt: f64,
    rocking: &mut impl FnMut() -> Rocking,
) {
    if door.opening {
        // the door waits for a step which slides out, not for one which turns
        if !door.step_unfolding || !config.step_shifts {
            door.open_delay += dt as f32;
            if door.open_delay > config.open_delay {
                door.position = if config.kind == DoorKind::Fold {
                    move_fold(config, door, true, dt, rocking)
                } else {
                    let moved = f64::from(door.position) + f64::from(config.open_rate) * dt;
                    config.range.min(moved as f32)
                };
            }
        }
        door.close_delay = 0.0;
    }
    if door.closing {
        door.close_delay += dt as f32;
        if door.close_delay > config.close_delay {
            door.position = if config.kind == DoorKind::Fold {
                move_fold(config, door, false, dt, rocking)
            } else {
                let moved = f64::from(door.position) - f64::from(config.close_rate) * dt;
                (moved as f32).max(0.0)
            };
        }
        door.open_delay = 0.0;
    }
    let step = f64::from(config.step_rate) * dt;
    if door.step_unfolding {
        door.step_position = 1.0_f32.min((f64::from(door.step_position) + step) as f32);
    }
    // multiple units fold the step only after the door has closed
    if door.step_folding && (!inputs.multiple_unit || door.position <= 0.0) {
        door.step_position = 0.0_f32.max((f64::from(door.step_position) - step) as f32);
    }
}

/// The position of a folding door after a step of its move (`moveFold`).
fn move_fold(
    config: &Doors,
    door: &mut Door,
    opening: bool,
    dt: f64,
    rocking: &mut impl FnMut() -> Rocking,
) -> f32 {
    if !door.fold.begun || door.fold.opening != opening {
        let times = FoldTimes::of(
            config.range,
            config.open_rate,
            config.close_rate,
            config.fold_hold,
        );
        let rocking = if !opening && times.hold > 0.0 {
            rocking()
        } else {
            Rocking::default()
        };
        fold::begin(
            &mut door.fold,
            door.position,
            config.range,
            opening,
            &times,
            &rocking,
        );
    }
    fold::advance(&mut door.fold, door.position, config.range, dt as f32)
}

/// The timer of an open door which closes after a while, started anew while the load is exchanged (`UpdateTimers`).
fn update_timer(config: &Doors, door: &mut Door, inputs: &DoorInputs, dt: f64) {
    if door.auto_timer > 0.0 {
        door.auto_timer -= dt as f32;
    }
    if door.auto_timer != -1.0 && inputs.exchanging_load {
        door.auto_timer = config.auto_duration;
    }
}

/// The state of the doors for the signal of their closing (`door_data::Closure`): open while a door isn't fully closed, released
/// while the closed ones could be opened, locked otherwise. Doors the crew doesn't close aren't told of.
pub fn closure(config: &Doors, doors: &DoorState) -> DoorClosure {
    let sides = &doors.sides.0;
    if config.range == 0.0 || config.close_control == DoorControl::Automatic {
        DoorClosure::None
    } else if sides.iter().any(|door| !door.closed) {
        DoorClosure::Open
    } else if doors.locked || (config.permit_needed && !sides.iter().any(|door| door.open_permit)) {
        DoorClosure::Locked
    } else {
        DoorClosure::Released
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::types::Side;

    // The first four cases are those of tests/unit/test_door_component.cpp.

    /// A door one metre wide, opened and closed from the cab at a metre a second, without a step or a lock.
    fn from_the_cab() -> Doors {
        Doors {
            open_control: DoorControl::Driver,
            close_control: DoorControl::Driver,
            range: 1.0,
            ..Doors::default()
        }
    }

    const STANDING: DoorInputs = DoorInputs {
        speed: 0.0,
        powered: true,
        multiple_unit: false,
        exchanging_load: false,
    };

    fn run(config: &Doors, doors: &mut DoorState, inputs: &DoorInputs, seconds: f64) {
        let mut time = 0.0;
        while time < seconds {
            step(config, doors, inputs, 0.05, Rocking::default);
            time += 0.05;
        }
    }

    #[test]
    fn a_door_opens_at_its_rate_and_closes() {
        let config = from_the_cab();
        let mut doors = DoorState::default();
        doors.sides[Side::Left].remote_open = true;
        run(&config, &mut doors, &STANDING, 0.5);
        let left = &doors.sides[Side::Left];
        assert!(left.position > 0.0 && left.position < 1.0 && !left.closed);
        run(&config, &mut doors, &STANDING, 1.0);
        assert!(doors.sides[Side::Left].open);
        assert_eq!(doors.sides[Side::Left].position, 1.0);
        assert!(doors.sides[Side::Right].closed);
        doors.sides[Side::Left].remote_close = true;
        run(&config, &mut doors, &STANDING, 1.5);
        assert!(doors.sides[Side::Left].closed);
        assert_eq!(doors.sides[Side::Left].position, 0.0);
    }

    #[test]
    fn without_its_voltage_a_door_doesnt_move() {
        let mut doors = DoorState::default();
        doors.sides[Side::Left].remote_open = true;
        let dead = DoorInputs {
            powered: false,
            ..STANDING
        };
        run(&from_the_cab(), &mut doors, &dead, 2.0);
        assert!(doors.sides[Side::Left].closed);
    }

    #[test]
    fn the_lock_holds_the_doors_over_its_speed() {
        let config = Doors {
            has_lock: true,
            ..from_the_cab()
        };
        let mut doors = DoorState::default();
        doors.sides[Side::Left].remote_open = true;
        let fast = DoorInputs {
            speed: config.lock_speed + 5.0,
            ..STANDING
        };
        run(&config, &mut doors, &fast, 2.0);
        assert!(doors.locked && doors.sides[Side::Left].closed);
        assert_eq!(closure(&config, &doors), DoorClosure::Locked);
    }

    #[test]
    fn doors_close_after_a_while_unless_the_passengers_get_in() {
        let config = Doors {
            auto_duration: 1.0,
            auto_include_remote: true,
            ..from_the_cab()
        };
        let mut doors = DoorState::default();
        doors.sides[Side::Left].remote_open = true;
        run(&config, &mut doors, &STANDING, 1.5);
        assert!(doors.sides[Side::Left].open);
        let exchanging = DoorInputs {
            exchanging_load: true,
            ..STANDING
        };
        run(&config, &mut doors, &exchanging, 3.0);
        assert!(doors.sides[Side::Left].open);
        run(&config, &mut doors, &STANDING, 3.0);
        assert!(doors.sides[Side::Left].closed);
    }

    #[test]
    fn a_door_waits_for_a_step_which_slides_out() {
        for step_shifts in [true, false] {
            let config = Doors {
                step_range: 1.0,
                step_shifts,
                ..from_the_cab()
            };
            let mut doors = DoorState::default();
            doors.sides[Side::Right].remote_open = true;
            run(&config, &mut doors, &STANDING, 1.0);
            // the step takes two seconds
            assert_eq!(doors.sides[Side::Right].position == 0.0, step_shifts);
            run(&config, &mut doors, &STANDING, 3.0);
            assert!(doors.sides[Side::Right].open);
        }
    }

    #[test]
    fn a_unit_folds_its_step_after_the_door() {
        for multiple_unit in [true, false] {
            let config = Doors {
                step_range: 1.0,
                ..from_the_cab()
            };
            let inputs = DoorInputs {
                multiple_unit,
                ..STANDING
            };
            let mut doors = DoorState::default();
            doors.sides[Side::Right].remote_open = true;
            run(&config, &mut doors, &inputs, 4.0);
            doors.sides[Side::Right].remote_close = true;
            run(&config, &mut doors, &inputs, 0.5);
            let door = &doors.sides[Side::Right];
            assert!(door.position > 0.0);
            assert_eq!(door.step_position == 1.0, multiple_unit);
            run(&config, &mut doors, &inputs, 4.0);
            assert!(doors.sides[Side::Right].closed);
        }
    }

    #[test]
    fn a_folding_door_draws_its_rocking_once_a_closing() {
        let config = Doors {
            kind: DoorKind::Fold,
            range: 80.0,
            open_rate: 32.0,
            close_rate: 80.0 / 1.5,
            fold_hold: 3.3,
            ..from_the_cab()
        };
        let mut doors = DoorState::default();
        let mut drawn = 0;
        for _ in 0..2 {
            for remote_open in [true, false] {
                let door = &mut doors.sides[Side::Left];
                door.remote_open = remote_open;
                door.remote_close = !remote_open;
                for _ in 0..100 {
                    step(&config, &mut doors, &STANDING, 0.05, || {
                        drawn += 1;
                        Rocking::default()
                    });
                }
                let door = &doors.sides[Side::Left];
                assert_eq!((door.open, door.closed), (remote_open, !remote_open));
            }
        }
        assert_eq!(drawn, 2);
    }

    proptest! {
        #[test]
        fn a_door_stays_within_its_range(
            requests in proptest::collection::vec((any::<[bool; 6]>(), 0.0..200.0_f64, 0.0..0.5_f64), 1..200),
            kind in 0_usize..4,
            flags in any::<[bool; 6]>(),
        ) {
            let config = Doors {
                open_control: if flags[0] { DoorControl::Mixed } else { DoorControl::Automatic },
                close_control: if flags[1] { DoorControl::Mixed } else { DoorControl::Automatic },
                kind: [DoorKind::Rotate, DoorKind::Shift, DoorKind::Fold, DoorKind::Plug][kind],
                range: 80.0,
                open_rate: 32.0,
                close_rate: 53.0,
                fold_hold: 1.0,
                step_range: if flags[2] { 1.0 } else { 0.0 },
                has_lock: flags[3],
                permit_needed: flags[4],
                auto_duration: if flags[5] { 2.0 } else { -1.0 },
                auto_velocity: 5.0,
                ..Doors::default()
            };
            let mut doors = DoorState::default();
            for (asked, speed, dt) in requests {
                let door = &mut doors.sides[if asked[0] { Side::Left } else { Side::Right }];
                door.local_open = asked[1];
                door.remote_close = asked[2];
                door.open_permit |= asked[3];
                doors.remote_only = asked[4];
                let inputs = DoorInputs { speed, powered: asked[5], ..STANDING };
                step(&config, &mut doors, &inputs, dt, Rocking::default);
                for door in &doors.sides.0 {
                    prop_assert!((0.0..=80.0).contains(&door.position), "{door:?}");
                    prop_assert!((0.0..=1.0).contains(&door.step_position), "{door:?}");
                    prop_assert!(!(door.opening && door.closing), "{door:?}");
                }
            }
        }
    }
}
