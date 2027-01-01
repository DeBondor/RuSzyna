// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/enginelessbraking.h
//! The brakes of a train whose engine doesn't run: neither the pedal nor the brake valve of the driver needs it.

/// Slower than this a vehicle stands \[km/h\].
const STANDING: f64 = 0.05;
/// The pipe is filled to 5 bar. Filling it after a release takes about 0.8 bar with a heavy train \[bar\].
const RESERVE: f64 = 6.0;
/// One application of the electropneumatic brake of a multiple unit takes about 0.1 bar \[bar\].
const RESERVE_OF_WIRE: f64 = 5.3;
/// A slow brake isn't let go this near to a stop \[m\].
const LAST_STRETCH: f64 = 100.0;

/// Whether the computer works the brakes of a vehicle though its engine doesn't run (`DriverBrakes`). `drives`: it has orders to
/// drive by, a train being only prepared has none yet. One which stands is left with the brakes it stands on until the engine runs:
/// let off with the wish to go, it would roll down a slope.
pub fn driver_brakes(computer: bool, drives: bool, slips: bool, speed: f64) -> bool {
    computer && drives && !slips && speed > STANDING
}

/// What the driver of such a train looks at before he lets the brake go (`release_conditions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conditions {
    /// What is in the main reservoir \[bar\].
    pub main_reservoir: f64,
    /// Not so with a vehicle which has a brake of its own only, and no main reservoir.
    pub worked_by_air: bool,
    /// The brake worked by the wire: the pipe stays filled.
    pub electropneumatic: bool,
    /// The brake set to G: a release takes the better part of a minute.
    pub slow: bool,
    /// The train is to stop at the next place.
    pub stop_ahead: bool,
    /// How far that is \[m\].
    pub distance: f64,
}

/// Whether the brake is kept once it is on (`KeepsBrake`).
///
/// No compressor gives back the air which a release takes from the main reservoir, so the last of it isn't spent on one: the
/// train comes to a stand and waits. Nor is a slow brake let go right before a stop, to be put on again too late to act.
pub fn keeps_brake(state: &Conditions) -> bool {
    let reserve = if state.electropneumatic {
        RESERVE_OF_WIRE
    } else {
        RESERVE
    };
    state.worked_by_air
        && (state.main_reservoir < reserve
            || (state.slow && state.stop_ahead && state.distance < LAST_STRETCH))
}

#[cfg(test)]
mod tests {
    //! The cases of `test_engineless_braking.cpp`. That of a bus with its engine stopped is driven from `tests/engineless.rs`.

    use super::*;

    const FULL: Conditions = Conditions {
        main_reservoir: 8.0,
        worked_by_air: true,
        electropneumatic: false,
        slow: false,
        stop_ahead: false,
        distance: 1000.0,
    };

    #[test]
    fn he_brakes_a_rolling_vehicle_and_leaves_one_which_stands() {
        for (computer, drives, slips, speed, brakes) in [
            (true, true, false, 18.0, true),
            (true, true, false, 0.5, true),
            (true, true, false, 0.0, false),
            (true, true, false, 0.04, false),
            // not driven yet, slipping wheels, a person
            (true, false, false, 60.0, false),
            (true, true, true, 18.0, false),
            (false, true, false, 18.0, false),
        ] {
            assert_eq!(
                driver_brakes(computer, drives, slips, speed),
                brakes,
                "{drives} {speed}"
            );
        }
    }

    #[test]
    fn the_last_of_the_air_isnt_spent_on_a_release() {
        let with = |main_reservoir, electropneumatic| Conditions {
            main_reservoir,
            electropneumatic,
            ..FULL
        };
        assert!(keeps_brake(&with(5.9, false)) && !keeps_brake(&with(6.1, false)));
        assert!(keeps_brake(&with(5.2, true)) && !keeps_brake(&with(5.4, true)));
    }

    #[test]
    fn a_brake_without_air_is_let_go_whatever_is_in_the_reservoir() {
        let empty = Conditions {
            main_reservoir: 0.0,
            worked_by_air: false,
            ..FULL
        };
        assert!(!keeps_brake(&empty));
        assert!(!keeps_brake(&Conditions {
            slow: true,
            stop_ahead: true,
            distance: 90.0,
            ..empty
        }));
    }

    #[test]
    fn a_slow_brake_isnt_let_go_right_before_a_stop() {
        for (slow, stop_ahead, distance, keeps) in [
            (true, true, 90.0, true),
            (true, true, 110.0, false),
            (true, false, 90.0, false),
            (false, true, 90.0, false),
        ] {
            let state = Conditions {
                slow,
                stop_ahead,
                distance,
                ..FULL
            };
            assert_eq!(keeps_brake(&state), keeps, "{slow} {stop_ahead} {distance}");
        }
    }
}
