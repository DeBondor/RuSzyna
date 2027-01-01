// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/banking.h, vehicle/banking.cpp
//! How the driver of a bank engine, in a train another driver leads, works his power controller: his part of the force, the rest
//! is the leader's.

/// What he goes by (`view`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// The speed of the train \[km/h\].
    pub velocity: f64,
    /// The lowest speed limit over the train and the one of the bank engine \[km/h\].
    pub limit: f64,
    /// The leading driver has the power on.
    pub leader_pulls: bool,
    /// The pressure in the brake cylinders of the bank engine \[bar\].
    pub cylinder: f64,
    /// How far the brake pipe is below its running pressure \[bar\].
    pub pipe_drop: f64,
    /// The force the bank engine presses on the train with, under 0 when the train drags it \[N\].
    pub push: f64,
    /// The most of it ([`allowed_push`]) \[N\].
    pub push_allowed: f64,
}

/// What to do with the power controller (`action`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// To zero at once.
    PowerOff,
    /// A step back.
    Ease,
    /// Leave it where it is.
    Hold,
    /// A step up.
    Push,
}

/// Whether the leading engine pulls, by the force on its wheels \[N\] and its velocity \[m/s\], both along the axis of the vehicle
/// (`leader_pulls`). A force against the motion is that of its electrodynamic brake, but for a train barely moving, which may roll
/// back a little as it starts.
pub fn leader_pulls(force: f64, velocity: f64) -> bool {
    /// Less is no pull to follow \[N\].
    const PULLS: f64 = 5000.0;
    /// \[m/s\]
    const STARTING: f64 = 1.5;
    force.abs() > PULLS && (velocity.abs() < STARTING || force * velocity > 0.0)
}

/// What to do now (`decide`).
pub fn decide(view: &View) -> Action {
    /// In the cylinders; less is what is left of a release \[bar\].
    const BRAKES_ON: f64 = 0.2;
    /// The leader brakes, the cylinders fill in a moment \[bar\].
    const PIPE_FALLS: f64 = 0.3;
    /// Below the limit by this the power comes off, step by step \[km/h\].
    const MARGIN: f64 = 5.0;
    /// Near the force allowed the controller is left alone, for the steps not to go back and forth.
    const ENOUGH: f64 = 0.85;
    // the leader brakes, or doesn't pull: a push would run the wagons up against him
    if view.cylinder > BRAKES_ON
        || view.pipe_drop > PIPE_FALLS
        || !view.leader_pulls
        || view.velocity >= view.limit
    {
        Action::PowerOff
    } else if view.velocity > view.limit - MARGIN || view.push > view.push_allowed {
        Action::Ease
    } else if view.push > ENOUGH * view.push_allowed {
        Action::Hold
    } else {
        Action::Push
    }
}

/// The most a bank engine should press on the train with \[N\]: its share of the force the train needs, so that the leader keeps
/// pulling his own part and the wagons aren't pushed off him (`allowed_push`).
///
/// - `mass`: of the whole train \[kg\];
/// - `gradient`: the acceleration the slope takes from it, over 0 uphill \[m/s²\];
/// - `power`, `leader_power`: the rated ones, in the same unit;
/// - `strength`: the force the buffers bear \[N\].
pub fn allowed_push(mass: f64, gradient: f64, power: f64, leader_power: f64, strength: f64) -> f64 {
    /// To gain speed, about what a heavy train starts with \[m/s²\].
    const GAIN: f64 = 0.1;
    if power <= 0.0 {
        return 0.0;
    }
    let needed = mass.max(0.0) * (gradient.max(0.0) + GAIN);
    // half of what the buffers bear leaves room for the slack running in
    (needed * power / (power + leader_power.max(0.0))).min(0.5 * strength.max(0.0))
}

#[cfg(test)]
mod tests {
    //! The cases of `test_banking.cpp`.

    use super::*;

    /// A train on the move with the leader pulling and nothing in the way of a push.
    const PUSHING: View = View {
        velocity: 30.0,
        limit: 60.0,
        leader_pulls: true,
        cylinder: 0.0,
        pipe_drop: 0.0,
        push: 50e3,
        push_allowed: 100e3,
    };

    #[test]
    fn he_pushes_while_the_leader_pulls_and_starts_with_him() {
        assert_eq!(decide(&PUSHING), Action::Push);
        let standing = View {
            velocity: 0.0,
            push: 0.0,
            ..PUSHING
        };
        assert_eq!(decide(&standing), Action::Push);
        let alone = View {
            leader_pulls: false,
            ..standing
        };
        assert_eq!(decide(&alone), Action::PowerOff);
    }

    #[test]
    fn the_leader_pulls_by_the_force_and_not_by_his_electrodynamic_brake() {
        for (force, velocity, pulls) in [
            (100e3, 10.0, true),
            (-100e3, -10.0, true),
            (-100e3, 10.0, false),
            (100e3, -10.0, false),
            (1e3, 10.0, false),
            // at the start, and rolling back in it
            (100e3, 0.0, true),
            (100e3, -0.3, true),
        ] {
            assert_eq!(leader_pulls(force, velocity), pulls, "{force} {velocity}");
        }
    }

    #[test]
    fn the_power_goes_off_with_the_brake_of_the_train() {
        for (pipe_drop, cylinder, action) in [
            // the pipe falls before the cylinders fill
            (0.5, 0.0, Action::PowerOff),
            (0.0, 1.0, Action::PowerOff),
            // the rest of a release
            (0.0, 0.1, Action::Push),
        ] {
            let view = View {
                pipe_drop,
                cylinder,
                ..PUSHING
            };
            assert_eq!(decide(&view), action, "{pipe_drop} {cylinder}");
        }
    }

    #[test]
    fn the_power_comes_off_before_a_limit_and_by_the_force_allowed() {
        let at = |limit| decide(&View { limit, ..PUSHING });
        assert_eq!([at(33.0), at(30.0)], [Action::Ease, Action::PowerOff]);
        let with = |push| decide(&View { push, ..PUSHING });
        assert_eq!(
            [with(90e3), with(101e3), with(-20e3)],
            [Action::Hold, Action::Ease, Action::Push]
        );
    }

    #[test]
    fn the_push_allowed_is_his_share_of_what_the_train_needs() {
        for (gradient, power, leader, strength, push) in [
            // 2000 t up 10 per mille, two engines alike
            (0.098, 2000.0, 2000.0, 1.0e6, 198e3),
            // a weaker one takes less
            (0.098, 1000.0, 3000.0, 1.0e6, 99e3),
            // downhill what is left is the gain of speed
            (-0.2, 2000.0, 2000.0, 1.0e6, 100e3),
            // never more than half of what the buffers bear
            (0.098, 2000.0, 2000.0, 200e3, 100e3),
            (0.098, 0.0, 2000.0, 1.0e6, 0.0),
        ] {
            let allowed = allowed_push(2.0e6, gradient, power, leader, strength);
            assert!((allowed - push).abs() < 1.0, "{allowed} {push}");
        }
    }
}
