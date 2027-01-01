// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakecharge.h, vehicle/brakecharge.cpp
//! A standing train starts only with its brakes charged, as a driver checks before he sets off: the brake pipe and the auxiliary
//! reservoir of every vehicle with a working brake near the working pressure. A train prepared from cold is released at once, its
//! pipe still filling, and has no air to brake with.

use serde::{Deserialize, Serialize};

/// So far under the working pressure the pipe and the reservoir count as charged \[bar\]. The last wagon of a long train stays
/// at 4.6 to 4.7 for good, for what leaks along the pipe.
pub const MARGIN: f64 = 0.5;
/// Under this the pipe is near empty, as after an emergency brake: the next start waits whatever came before \[bar\].
pub const EMPTY: f64 = 2.5;
/// A charge which rises by less than this in [`STALL_TIME`] has stopped, for a leak or a hose: the train goes all the same
/// \[bar\].
pub const STALL_GAIN: f64 = 0.02;
/// See [`STALL_GAIN`] \[s\].
pub const STALL_TIME: f64 = 60.0;
/// The brake of the locomotive alone holds the train with so many times the force of the gradient.
pub const HOLDING_FORCE: f64 = 1.1;
/// The share of the weight of a locomotive its brake can hold with at most, on a wet rail.
pub const ADHESION: f64 = 0.25;
/// How far under the working pressure the pipe is at the full service brake \[bar\].
pub const SERVICE_DROP: f64 = 1.5;

/// How the charge of a standing train rose (`state`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Charge {
    /// The highest one seen while it still rose \[bar\].
    pub best: Option<f64>,
    /// When it was seen \[s\].
    pub best_time: f64,
    /// It stopped rising before the train was charged.
    pub stalled: bool,
    /// The train was let go, and stays so until it is to stand again.
    pub going: bool,
}

/// Whether the train may start, and from then on. `level` is the lowest pressure of the pipes and the auxiliary reservoirs of the
/// working brakes, `reference` what they charge to \[bar\], `supplied` whether there is air to charge with: without any the
/// charge can't rise, and that is no stall.
pub fn charged(state: &mut Charge, level: f64, reference: f64, time: f64, supplied: bool) -> bool {
    if state.going {
        return true;
    }
    if level >= reference - MARGIN {
        *state = Charge {
            going: true,
            ..Charge::default()
        };
        return true;
    }
    if state.best.is_none_or(|best| level > best + STALL_GAIN) || !supplied {
        // the time of a stall counts from when there is something to charge with
        state.best = Some(level);
        state.best_time = time;
        state.stalled = false;
        return false;
    }
    state.stalled = time - state.best_time >= STALL_TIME;
    state.going = state.stalled;
    state.stalled
}

/// What the brake of a locomotive holds with \[N\]: the force of its blocks, but no more than its wheels give to the rails.
pub fn locomotive_brake_force(block_force: f64, weight: f64) -> f64 {
    block_force.min(weight * ADHESION).max(0.0)
}

/// Whether that holds the standing train on its gradient, whichever way it goes. If not, the train brake is applied lightly.
pub fn locomotive_brake_holds(brake_force: f64, grade_force: f64) -> bool {
    brake_force >= HOLDING_FORCE * grade_force.abs()
}

/// What the train charges to \[bar\]: the working pressure, or with its brake applied what the head of the pipe has, but no less
/// than the full service brake leaves: a pipe emptied would count as charged at once.
pub fn reference(head_pipe: f64, working: f64, train_brake_applied: bool) -> f64 {
    if !train_brake_applied {
        return working;
    }
    crate::math::within(head_pipe, working - SERVICE_DROP + MARGIN, working)
}

/// Whether a light application stays on, up to the first position: the train stands on it while it charges.
pub fn holds_application(hold: bool, charged: bool, standing: bool, position: f64) -> bool {
    hold && !charged && standing && position > 0.0 && position <= 1.0
}

/// Whether letting the brakes go waits for the charge: a train not charged keeps the brake of its locomotive. The train brake
/// may come off all the same, for that is what fills the pipe.
pub fn release_waits(charged: bool, standing: bool, train_brake_applied: bool) -> bool {
    !charged && standing && !train_brake_applied
}

/// Whether filling the pipe goes on for the lock of it: locked, with no button which unlocks it, by a position of the handle the
/// driver is at, under the running one (`holds_unlocking`).
pub fn holds_unlocking(
    locked: bool,
    button: bool,
    position: f64,
    unlock_position: f64,
    running: f64,
) -> bool {
    locked && !button && position <= unlock_position && unlock_position < running
}

#[cfg(test)]
mod tests {
    //! The cases of `test_brake_charge.cpp`.

    use super::*;

    fn begin() -> Charge {
        Charge::default()
    }

    #[test]
    fn a_train_charged_to_within_the_margin_may_start() {
        assert!(charged(&mut begin(), 5.0, 5.0, 0.0, true));
        assert!(charged(&mut begin(), 5.0 - MARGIN, 5.0, 0.0, true));
        // the last wagon of a long train
        assert!(charged(&mut begin(), 4.62, 5.0, 0.0, true));
        // the reductor turned down
        assert!(charged(&mut begin(), 4.35, 4.8, 0.0, true));
        assert!(!charged(&mut begin(), 4.25, 4.8, 0.0, true));
    }

    #[test]
    fn a_train_prepared_from_cold_waits_while_its_pipe_fills() {
        let mut state = begin();
        let (mut level, mut time) = (0.0, 0.0);
        while level < 5.0 - MARGIN - 0.05 {
            assert!(!charged(&mut state, level, 5.0, time, true) && !state.stalled);
            level += 0.1;
            time += 5.0;
        }
        assert!(charged(&mut state, 5.0 - MARGIN, 5.0, time, true) && state.going);
    }

    #[test]
    fn a_charge_which_stops_rising_lets_the_train_go() {
        let mut state = begin();
        assert!(!charged(&mut state, 3.2, 5.0, 100.0, true));
        assert!(!charged(&mut state, 3.21, 5.0, 130.0, true));
        assert!(!charged(&mut state, 3.21, 5.0, 100.0 + STALL_TIME - 0.1, true));
        assert!(charged(&mut state, 3.21, 5.0, 100.0 + STALL_TIME, true) && state.stalled);
        assert!(charged(&mut state, 3.2, 5.0, 300.0, true));
    }

    #[test]
    fn a_train_let_go_stays_so_until_it_is_to_stand_again() {
        let mut state = begin();
        assert!(!charged(&mut state, 4.3, 5.0, 0.0, true));
        assert!(charged(&mut state, 4.3, 5.0, STALL_TIME, true));
        assert!(charged(&mut state, 4.35, 5.0, STALL_TIME + 1.0, true));
        assert!(charged(&mut state, 4.4, 5.0, STALL_TIME + 2.0, true));
        state.going = false;
        assert!(!charged(&mut state, 4.42, 5.0, STALL_TIME + 3.0, true));
        assert!(charged(&mut state, 4.6, 5.0, STALL_TIME + 4.0, true));
    }

    #[test]
    fn nothing_to_charge_with_is_no_stall() {
        let mut state = begin();
        for look in 0..120 {
            assert!(!charged(&mut state, 0.0, 5.0, 5.0 * f64::from(look), false));
        }
        assert!(!state.stalled && !state.going);
        let start = 10.0 * STALL_TIME;
        assert!(!charged(&mut state, 0.0, 5.0, start, true));
        assert!(!charged(&mut state, 0.0, 5.0, start + STALL_TIME - 10.0, true));
        assert!(!charged(&mut state, 2.0, 5.0, start + STALL_TIME + 10.0, true));
        assert!(charged(&mut state, 4.6, 5.0, start + STALL_TIME + 60.0, true));
    }

    #[test]
    fn a_slow_charge_is_no_stall() {
        let mut state = begin();
        for look in 0..20 {
            let (level, time) = (2.0 + 0.03 * f64::from(look), 50.0 * f64::from(look));
            assert!(!charged(&mut state, level, 5.0, time, true));
        }
        assert!(!state.stalled);
    }

    #[test]
    fn the_brake_of_the_locomotive_holds_the_train_with_a_margin() {
        for (brake, grade, holds) in [
            (100_000.0, 17_000.0, true),
            (100_000.0, -30_000.0, true),
            (110_001.0, 100_000.0, true),
            (100_000.0, 100_000.0, false),
            (0.0, 1000.0, false),
            (0.0, 0.0, true),
        ] {
            assert_eq!(locomotive_brake_holds(brake, grade), holds, "{brake} {grade}");
        }
    }

    #[test]
    fn it_holds_with_no_more_than_the_rails_take() {
        let weight = 116_000.0 * 9.81;
        for (blocks, force) in [
            (1_031_000.0, 284_490.0),
            (50_000.0, 50_000.0),
            (0.0, 0.0),
            (-1.0, 0.0),
        ] {
            assert!((locomotive_brake_force(blocks, weight) - force).abs() < 1.0);
        }
    }

    #[test]
    fn only_the_brake_of_the_locomotive_waits_for_the_charge() {
        assert!(release_waits(false, true, false));
        for (charged, standing, applied) in [
            (true, true, false),
            (false, false, false),
            (true, false, false),
            (false, true, true),
        ] {
            assert!(!release_waits(charged, standing, applied));
        }
    }

    #[test]
    fn a_braked_train_charges_to_the_head_of_the_pipe_but_not_to_an_empty_one() {
        assert_eq!(reference(4.7, 5.0, false), 5.0);
        assert_eq!(reference(4.65, 5.0, true), 4.65);
        assert_eq!(reference(0.02, 5.0, true), 4.0);
        assert!(!charged(
            &mut begin(),
            0.02,
            reference(0.02, 5.0, true),
            0.0,
            true
        ));
        assert_eq!(reference(5.4, 5.0, true), 5.0);
    }

    #[test]
    fn filling_goes_on_until_the_handle_has_unlocked_the_pipe() {
        // the 6Dg: HandlePipeUnlockPos=-0.5, filling at -1, running at 0
        assert!(holds_unlocking(true, false, -1.0, -0.5, 0.0));
        for (locked, button, position, unlock) in [
            (false, false, -1.0, -0.5),
            (true, true, -1.0, -0.5),
            (true, false, 0.0, -0.5),
            // the running position unlocks it too, or none does
            (true, false, -1.0, 0.0),
            (true, false, -1.0, -3.0),
        ] {
            assert!(!holds_unlocking(locked, button, position, unlock, 0.0));
        }
    }

    #[test]
    fn the_light_application_of_a_charging_train_stays_on() {
        assert!(holds_application(true, false, true, 1.0) && holds_application(true, false, true, 0.75));
        for (hold, charged, standing, position) in [
            (true, true, true, 1.0),
            (true, false, false, 1.0),
            (false, false, true, 1.0),
            (true, false, true, 2.0),
            (true, false, true, 0.0),
        ] {
            assert!(!holds_application(hold, charged, standing, position));
        }
    }
}
