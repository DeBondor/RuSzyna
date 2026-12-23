// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakereleaser.h, vehicle/brakereleaser.cpp
//! When he works the releaser of his locomotive: to set off sooner, to fill an empty brake pipe, to press the buffers.

use crate::state::NO_ACCELERATION;

/// Under this the brake pipe has to be filled \[bar\].
const EMPTY_PIPE: f64 = 3.0;
/// Over this it has too much already \[bar\].
const FULL_PIPE: f64 = 5.2;

/// What it depends on (`conditions`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Situation {
    /// The acceleration he wants \[m/s2\].
    pub acceleration: f64,
    /// The pressure in the brake pipe \[bar\].
    pub pipe_pressure: f64,
    /// In the cylinders of the locomotive \[bar\].
    pub cylinder_pressure: f64,
    /// In the control reservoir of its distributor \[bar\].
    pub control_pressure: f64,
    /// Its speed \[km/h\].
    pub speed: f64,
    /// It starts uphill, and the train brake is held on purpose.
    pub uphill_start: bool,
    /// He presses the buffers ([`crate::state::DrivingFlags::press`]).
    pub pressing: bool,
    /// He pushes towards the vehicle to be uncoupled.
    pub compressing_buffers: bool,
    /// The train charges its brakes before its first start, with the handle where the pipe can be unlocked.
    pub charging_standing: bool,
}

/// What he does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    /// The releaser goes on, else off.
    pub actuate: bool,
    /// The handle goes to the position which unlocks the pipe.
    pub fill_pipe: bool,
}

/// Whether he pulls the releaser to set off (`wanted_to_start`).
fn wants_for_start(now: &Situation) -> bool {
    if now.pipe_pressure < EMPTY_PIPE {
        return true;
    }
    // a locomotive released by itself starts sooner. Not at speed: just after an application it would empty the control reservoir
    // of one which may have to brake again before the pipe has filled it. Uphill the train brake stays on, and its share in the
    // locomotive has to go for the power to come
    if now.cylinder_pressure > 0.4 && (now.control_pressure > 4.9 || now.uphill_start) && now.speed < 1.0 {
        return true;
    }
    now.pressing && now.cylinder_pressure > 0.1
}

/// What he does with the releaser (`decide`).
pub fn decide(now: &Situation) -> Decision {
    let mut decision = Decision::default();
    if now.acceleration > NO_ACCELERATION {
        decision.fill_pipe = now.pipe_pressure < EMPTY_PIPE;
        decision.actuate = wants_for_start(now);
    } else if now.charging_standing {
        // a train put down cold charges as it stands: only the pipe is filled
        decision.fill_pipe = now.pipe_pressure < EMPTY_PIPE;
        decision.actuate = decision.fill_pipe;
    }
    // to uncouple, the locomotive has to push out the play whatever its table says: the train is held by its own brakes
    if now.compressing_buffers && now.cylinder_pressure > 0.1 {
        decision.actuate = true;
    }
    if now.pipe_pressure > FULL_PIPE {
        decision.actuate = false;
    }
    decision
}

#[cfg(test)]
mod tests {
    //! The cases of `test_brake_releaser.cpp`.

    use super::*;

    fn compressing(acceleration: f64) -> Situation {
        Situation {
            acceleration,
            pipe_pressure: 3.8,
            cylinder_pressure: 1.5,
            control_pressure: 5.0,
            pressing: true,
            compressing_buffers: true,
            ..Situation::default()
        }
    }

    fn standing(acceleration: f64) -> Situation {
        Situation {
            acceleration,
            pipe_pressure: 5.0,
            cylinder_pressure: 1.0,
            control_pressure: 5.0,
            ..Situation::default()
        }
    }

    fn decided(now: Situation) -> (bool, bool) {
        let Decision { actuate, fill_pipe } = decide(&now);
        (actuate, fill_pipe)
    }

    #[test]
    fn pressing_the_buffers_releases_the_locomotive_whatever_he_wants() {
        for acceleration in [0.3, 0.0, -0.05, -0.2, -0.9] {
            assert_eq!(
                decided(compressing(acceleration)),
                (true, false),
                "{acceleration}"
            );
        }
        for acceleration in [0.3, -0.9] {
            let released = Situation {
                cylinder_pressure: 0.05,
                ..compressing(acceleration)
            };
            assert!(!decided(released).0);
        }
    }

    #[test]
    fn pressing_at_any_other_time_needs_him_to_speed_up() {
        for (acceleration, actuate) in [(0.3, true), (-0.05, false), (-0.9, false)] {
            let now = Situation {
                compressing_buffers: false,
                ..compressing(acceleration)
            };
            assert_eq!(decided(now).0, actuate, "{acceleration}");
        }
    }

    #[test]
    fn setting_off_releases_a_braked_locomotive_which_stands() {
        assert!(decided(standing(0.3)).0 && !decided(standing(-0.05)).0);
        let moving = Situation {
            speed: 1.0,
            ..standing(0.3)
        };
        let lightly = Situation {
            cylinder_pressure: 0.4,
            ..standing(0.3)
        };
        let uncharged = Situation {
            control_pressure: 4.9,
            ..standing(0.3)
        };
        assert!(!decided(moving).0 && !decided(lightly).0 && !decided(uncharged).0);
        let uphill = Situation {
            uphill_start: true,
            ..uncharged
        };
        assert!(decided(uphill).0);
    }

    #[test]
    fn an_empty_pipe_is_filled_and_a_full_one_left_alone() {
        let empty = |acceleration| Situation {
            pipe_pressure: 2.9,
            cylinder_pressure: 0.0,
            ..standing(acceleration)
        };
        assert_eq!(decided(empty(0.3)), (true, true));
        assert_eq!(decided(empty(-0.2)), (false, false));
        for full in [standing(0.3), compressing(-0.9)] {
            let full = Situation {
                pipe_pressure: 5.3,
                ..full
            };
            assert!(!decided(full).0);
        }
    }

    #[test]
    fn a_train_charging_as_it_stands_gets_its_pipe_filled() {
        let charging = |pipe_pressure| Situation {
            pipe_pressure,
            charging_standing: true,
            ..standing(-0.2)
        };
        assert_eq!(decided(charging(1.5)), (true, true));
        assert_eq!(decided(charging(3.5)), (false, false));
    }
}
