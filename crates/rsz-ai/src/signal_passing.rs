// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/signalpassing.cpp, vehicle/signalpassing.h
//! When a place of the speed table, a signal above all, counts as passed by the train: for the report of a signal passed at
//! danger, and for the record of the signals passed.

/// How far behind the head a place found by a moving train may be and still count as one it had ahead \[m\]. The search goes
/// in steps of a metre, so a signal just ahead may come out a little behind.
pub const MOVING_TOLERANCE: f64 = 5.0;

/// Whether a place found so far ahead of the head \[m\] counts as one the head had ahead.
///
/// A standing train passes nothing: what is found behind its head was passed before, and counts only once an update finds
/// it ahead.
pub fn seen_ahead_when_found(distance: f64, standing: bool) -> bool {
    distance >= if standing { 0.0 } else { -MOVING_TOLERANCE }
}

/// Whether the head had the place ahead, after an update finds it so far ahead \[m\].
pub fn seen_ahead_on_update(distance: f64, seen_ahead: bool) -> bool {
    seen_ahead || distance >= 0.0
}

/// Whether an update tells of the place as passed: it came behind the head just now, and the head had it ahead.
pub fn passed_now(was_behind: bool, is_behind: bool, seen_ahead: bool) -> bool {
    is_behind && !was_behind && seen_ahead
}

#[cfg(test)]
mod tests {
    //! The cases of `test_signal_passing.cpp`.
    use super::*;

    /// A place of the table: found by the search, then updated as the head moves on.
    struct Place {
        distance: f64,
        seen_ahead: bool,
        behind: bool,
        passes: u32,
    }

    const STANDING: bool = true;
    const MOVING: bool = false;

    impl Place {
        fn found(distance: f64, standing: bool) -> Self {
            let seen_ahead = seen_ahead_when_found(distance, standing);
            let mut place = Self {
                distance,
                seen_ahead,
                behind: false,
                passes: 0,
            };
            place.go(0.0);
            place
        }

        fn go(&mut self, metres: f64) {
            self.distance -= metres;
            let before = self.behind;
            self.behind |= self.distance < 0.0;
            self.seen_ahead = seen_ahead_on_update(self.distance, self.seen_ahead);
            self.passes += u32::from(passed_now(before, self.behind, self.seen_ahead));
        }

        fn run(&mut self, metres: f64) {
            let mut moved = 0.0;
            while moved < metres {
                self.go(1.0);
                moved += 1.0;
            }
        }
    }

    #[test]
    fn a_train_standing_past_a_signal_hasnt_passed_it() {
        for behind in [0.5, 1.0, 2.0, 3.0, 4.0, 4.9, 20.0] {
            let mut signal = Place::found(-behind, STANDING);
            assert!(!signal.seen_ahead, "{behind}");
            for _ in 0..10 {
                signal.go(0.0);
            }
            signal.run(200.0);
            assert_eq!(signal.passes, 0, "{behind}");
        }
    }

    #[test]
    fn a_train_standing_short_of_a_signal_passes_it_when_it_moves_on() {
        for ahead in [0.0, 0.5, 10.0, 150.0] {
            let mut signal = Place::found(ahead, STANDING);
            assert!(signal.seen_ahead);
            signal.go(0.0);
            assert_eq!(signal.passes, 0);
            signal.run(ahead + 50.0);
            assert_eq!(signal.passes, 1, "{ahead}");
        }
    }

    #[test]
    fn a_moving_train_passes_a_signal_found_just_behind_its_head() {
        for behind in [0.5, 3.0, MOVING_TOLERANCE] {
            let mut signal = Place::found(-behind, MOVING);
            assert!(signal.seen_ahead);
            assert_eq!(signal.passes, 1, "{behind}");
            signal.run(100.0);
            assert_eq!(signal.passes, 1, "{behind}");
        }
    }

    #[test]
    fn a_signal_found_farther_behind_a_moving_train_wasnt_passed_by_it() {
        let mut signal = Place::found(-(MOVING_TOLERANCE + 0.5), MOVING);
        assert!(!signal.seen_ahead);
        signal.run(100.0);
        assert_eq!(signal.passes, 0);
    }

    #[test]
    fn a_train_which_overruns_a_signal_and_stops_past_it_passes_it_once() {
        let mut approach = Place::found(150.0, MOVING);
        approach.run(153.0);
        assert_eq!(approach.passes, 1);
        let mut found_again = Place::found(-3.0, STANDING);
        found_again.run(50.0);
        assert_eq!(found_again.passes, 0);
    }

    #[test]
    fn a_pass_is_told_only_as_the_place_comes_behind() {
        assert!(passed_now(false, true, true));
        assert!(!passed_now(true, true, true));
        assert!(!passed_now(false, false, true));
        assert!(!passed_now(false, true, false));
    }
}
