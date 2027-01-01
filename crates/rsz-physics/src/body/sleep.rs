// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/body.cpp (accelerating, wake_for_brake, brakes_changed_asleep, switch_physics, ComputeTotalForce)
//! A vehicle at rest isn't stepped: when it falls asleep and what wakes it.

use rsz_core::End;

use super::state::SleepingBrakes;
use crate::event::Event;
use crate::fleet::Turn;
use crate::load;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::types::WakeCause;

/// A speed under this is a standstill \[km/h\].
const STANDSTILL: f64 = 0.0001;
/// How long a vehicle stays awake after something was switched \[s\].
const AWAKE_AFTER_SWITCHING: f64 = 5.0;
/// A brake cylinder changing faster than this isn't settled \[bar/s\]: less than a distributor moves it when it applies or
/// releases, and more than the leaks take.
const SETTLED_RATE: f64 = 0.05;

/// Whether the vehicle accelerates (`accelerating`). One standing and held by its brakes and the resistance, against the
/// slope and the couplers, doesn't, whatever acceleration it still has.
pub fn accelerating(state: &VehicleState, settings: &Settings) -> bool {
    let body = &state.body;
    if body.acceleration.abs() <= 0.0001 {
        return false;
    }
    // a vehicle whose cylinders still fill or release isn't held yet: asleep it would keep the brake force it fell asleep with
    let held = settings.rest_when_held
        && body.speed <= STANDSTILL
        && body.forces.resisting.abs() > body.forces.driving.abs()
        && state.air.brakes.cylinder_pressure_rate <= SETTLED_RATE;
    !held
}

/// Whether the brakes changed since the vehicle fell asleep (`brakes_changed_asleep`): the cylinders or the spring brake by
/// more than 0.05 bar, the hand brake by a notch, the independent brake by 1 percent.
fn brakes_changed(state: &VehicleState) -> bool {
    const PRESSURE_CHANGE: f64 = 0.05; // [bar]
    let brakes = &state.air.brakes;
    let then = &state.body.sleeping_brakes;
    !state.body.awake
        && ((brakes.cylinder_pressure - then.cylinder).abs() > PRESSURE_CHANGE
            || (brakes.spring.pressure - then.spring).abs() > PRESSURE_CHANGE
            || brakes.levers.hand_brake != then.hand
            || (brakes.levers.independent - then.independent).abs() > 0.01)
}

/// Wakes the vehicle or puts it to sleep (`switch_physics`). Returns whether that changed anything.
pub fn switch_physics(turn: &mut Turn<'_, '_>, awake: bool, cause: WakeCause) -> bool {
    let state = turn.state_mut();
    if state.body.awake == awake {
        return false;
    }
    state.body.awake = awake;
    if awake {
        state.body.since_switching = 0.0;
        turn.emit(Event::Woke(cause));
    } else {
        let brakes = &state.air.brakes;
        state.body.sleeping_brakes = SleepingBrakes {
            cylinder: brakes.cylinder_pressure,
            spring: brakes.spring.pressure,
            hand: brakes.levers.hand_brake,
            independent: brakes.levers.independent,
        };
    }
    true
}

/// Wakes the vehicle as its brake is worked by hand (`wake_for_brake`).
pub fn wake_for_brake(turn: &mut Turn<'_, '_>) {
    if turn.settings().rest_when_held {
        switch_physics(turn, true, WakeCause::Command);
    }
}

/// Whether the vehicle nearest to an end moves or is about to.
fn neighbour_moves(turn: &Turn<'_, '_>, end: End) -> bool {
    turn.neighbour(end).is_some_and(|other| {
        other.state.body.speed > STANDSTILL || accelerating(other.state, turn.settings())
    })
}

/// Decides whether the vehicle is worth stepping, at the start of [`crate::step::compute_total_force`]. Returns whether it is.
pub fn decide(turn: &mut Turn<'_, '_>) -> bool {
    if brakes_changed(turn.state()) {
        // the new force goes into the resistance within the seconds after the switching, and it sleeps again if still held
        switch_physics(turn, true, WakeCause::Other);
    }
    let state = turn.state();
    let moves = state.body.speed > STANDSTILL;
    let accelerates = accelerating(state, turn.settings());
    let active = state.cab.active != 0
        || moves
        || accelerates
        || state.body.since_switching < AWAKE_AFTER_SWITCHING
        || turn.definition().is_multiple_unit()
        // till the end of the exchange (MaSzyna-EU07/maszyna#1346)
        || load::exchanging_by_command(state)
        // a boiler goes on standing still too: its fire burns, its pump takes steam
        || turn.definition().steam.is_some();
    let awake = active || neighbour_moves(turn, End::Front) || neighbour_moves(turn, End::Rear);
    let cause = match (moves, accelerates, active) {
        (true, _, _) => WakeCause::Speed,
        (_, true, _) => WakeCause::Acceleration,
        (_, _, true) => WakeCause::Active,
        _ => WakeCause::Neighbour,
    };
    switch_physics(turn, awake, cause);
    awake
}
