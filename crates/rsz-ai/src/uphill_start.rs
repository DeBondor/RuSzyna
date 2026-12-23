// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/uphillstart.h, vehicle/uphillstart.cpp
//! Starting uphill: the train brake holds the train until the power does. The brake of the locomotive comes off only once that of
//! the rest holds the train by itself; until then the train brake is applied further, a step at a time.

use serde::{Deserialize, Serialize};

/// A force which holds a train uphill, as a multiple of the force of the gradient.
pub const HOLDING_FORCE: f64 = 1.1;
/// The farthest position the train brake is applied to for it: full service.
pub const TOP_UP_POSITION: f64 = 4.0;
/// A step which adds less than this, as a multiple of the force of the gradient, is the last one.
pub const TOP_UP_GAIN: f64 = 0.02;
/// After so long a locomotive which can't hold the train gets the brake off all the same \[s\].
pub const HOLD_TIME: f64 = 45.0;
/// The power stays on against the releasing brake for no longer: a hand brake doesn't come off \[s\].
pub const RELEASE_TIME: f64 = 60.0;
/// A train which rolls back faster as a whole gives the start up \[km/h\].
pub const ROLLBACK_SPEED: f64 = -0.5;
/// Faster than this the head is under way \[km/h\].
pub const MOVING_SPEED: f64 = 1.0;

/// What a start goes by (`situation`). Everything is seen the way the train goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Situation {
    /// The head of the train stands.
    pub standing: bool,
    /// The speed of the head \[km/h\].
    pub speed: f64,
    /// That of the whole train by the masses \[km/h\]: with its own brake off the locomotive runs back into the play of a train
    /// which stands.
    pub train_speed: f64,
    /// He is to speed up.
    pub speed_up: bool,
    /// There is a speed to go at.
    pub speed_asked: bool,
    /// The handle of the train brake is past running.
    pub brake_applied: bool,
    /// The pull of the train \[N\].
    pub pull: f64,
    /// The force of the gradient on it \[N\].
    pub grade_force: f64,
    /// Its brakes are off, those which hold it for the start not counted.
    pub released: bool,
    /// Its brakes are charged to what the pipe has: else the brake which holds it has no air.
    pub charged: bool,
}

impl Default for Situation {
    fn default() -> Self {
        Self {
            standing: false,
            speed: 0.0,
            train_speed: 0.0,
            speed_up: false,
            speed_asked: false,
            brake_applied: false,
            pull: 0.0,
            grade_force: 0.0,
            released: false,
            charged: true,
        }
    }
}

/// Whether a start begins: the whole train stands on its brake, charged, and is to go.
pub fn begins(now: &Situation) -> bool {
    now.standing
        && now.train_speed > ROLLBACK_SPEED
        && now.speed_up
        && now.speed_asked
        && now.brake_applied
        && now.charged
}

/// Whether the train rolls back all the same: the start is given up.
pub fn rolls_back(now: &Situation) -> bool {
    now.train_speed < ROLLBACK_SPEED
}

/// Whether the power holds the train, and the brake can be let go. `hold_time`: since the start began, or the last step \[s\].
pub fn power_holds(now: &Situation, hold_time: f64) -> bool {
    now.speed > MOVING_SPEED || now.pull > HOLDING_FORCE * now.grade_force || hold_time > HOLD_TIME
}

/// Whether the release is over: the brakes are off, or don't come off. `release_time`: since it began \[s\].
pub fn is_released(now: &Situation, release_time: f64) -> bool {
    now.released || release_time > RELEASE_TIME
}

/// Whether there may be more power: against the releasing brake what holds the train is enough.
pub fn may_add_power(releasing: bool, pull: f64, holding: f64) -> bool {
    !releasing || pull < HOLDING_FORCE * holding
}

/// What is done to apply the train brake further.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopUpAction {
    /// The brake holds the train, or can't: the start goes on.
    None,
    /// The cylinders still fill after the last step.
    Wait,
    /// One step further.
    Step,
}

/// Whether the train brake is applied further (`brake_top_up`): by the force of the brakes of the wagons and that of the gradient
/// \[N\], the position of the handle, how long it has been there and how long the brake takes to apply \[s\].
pub fn top_up(
    state: &mut TopUp,
    brake: f64,
    holding: f64,
    handle: f64,
    held: f64,
    application_time: f64,
) -> TopUpAction {
    if state.done || brake >= HOLDING_FORCE * holding || handle >= TOP_UP_POSITION {
        return TopUpAction::None;
    }
    if held < application_time {
        return TopUpAction::Wait;
    }
    if state
        .last_force
        .is_some_and(|last| brake - last < TOP_UP_GAIN * holding)
    {
        // brakes cut out, or a load setting too low: it goes without
        state.done = true;
        return TopUpAction::None;
    }
    state.last_force = Some(brake);
    TopUpAction::Step
}

/// Where a start has got to (`Phase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// No start uphill.
    #[default]
    None,
    /// The train brake holds the train until the power does.
    Holding,
    /// The power holds it, and the train brake is let go.
    Releasing,
}

/// What was done to apply the train brake further in one start (`top_up`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TopUp {
    /// The brake force as the last step was given \[N\].
    pub last_force: Option<f64>,
    /// A step added next to nothing: no more of them.
    pub done: bool,
}

/// A start uphill (`Progress`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// Where it has got to.
    pub phase: Phase,
    /// In this step the train brake is applied further, before the one of the locomotive comes off.
    pub topping_up: bool,
    /// What was done for it.
    pub top_up: TopUp,
    /// When the start began, or the train brake last held the train \[s\].
    pub start_time: f64,
    /// When the release began \[s\].
    pub release_time: f64,
    /// The pull of the train the way it goes \[N\].
    pub pull: f64,
    /// The force of the gradient on it \[N\].
    pub holding_force: f64,
}

impl Progress {
    /// A start is under way.
    pub fn is_active(&self) -> bool {
        self.phase != Phase::None
    }

    /// The power holds the train, and its brake comes off.
    pub fn is_releasing(&self) -> bool {
        self.phase == Phase::Releasing
    }

    /// The train brake holds the train from now on.
    pub fn begin(&mut self, time: f64) {
        self.phase = Phase::Holding;
        self.top_up = TopUp::default();
        self.start_time = time;
    }

    /// The power holds it from now on.
    pub fn release(&mut self, time: f64) {
        self.phase = Phase::Releasing;
        self.release_time = time;
    }

    /// It is over.
    pub fn end(&mut self) {
        self.phase = Phase::None;
        self.topping_up = false;
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_uphill_start.cpp`.

    use super::*;

    const GRADE: f64 = 128_600.0;
    const TIME: f64 = 22.0;

    /// Steps until it lets the locomotive go, each adding `gain`: the position it got to and how many there were.
    fn run(start: f64, gain: f64) -> (f64, u32) {
        let mut state = TopUp::default();
        let (mut force, mut position, mut steps) = (start * GRADE, 1.25, 0);
        while steps < 100 && top_up(&mut state, force, GRADE, position, TIME, TIME) == TopUpAction::Step {
            position += 0.25;
            force += gain * GRADE;
            steps += 1;
        }
        (position, steps)
    }

    #[test]
    fn a_brake_which_holds_the_train_isnt_applied_further() {
        let mut state = TopUp::default();
        assert_eq!(
            top_up(&mut state, 1.1 * GRADE, GRADE, 1.25, TIME, TIME),
            TopUpAction::None
        );
        assert_eq!(state.last_force, None);
    }

    #[test]
    fn each_step_waits_for_the_cylinders() {
        let mut state = TopUp::default();
        for (force, position, held, action) in [
            (0.9, 1.25, 0.5 * TIME, TopUpAction::Wait),
            (0.9, 1.25, TIME, TopUpAction::Step),
            (0.95, 1.5, 0.0, TopUpAction::Wait),
            (0.95, 1.5, TIME - 0.1, TopUpAction::Wait),
        ] {
            assert_eq!(
                top_up(&mut state, force * GRADE, GRADE, position, held, TIME),
                action
            );
        }
    }

    #[test]
    fn how_far_it_goes() {
        assert_eq!(run(0.995, 0.15), (1.5, 1));
        // all brakes cut out
        assert_eq!(run(0.0, 0.0).1, 1);
        assert_eq!(run(0.3, 0.01).1, 1);
        assert!(run(0.3, 0.05).1 > 1);
        // never enough, but no farther than full service
        assert_eq!(run(0.0, 0.03), (TOP_UP_POSITION, 11));
        let mut state = TopUp::default();
        assert_eq!(
            top_up(&mut state, 0.0, GRADE, TOP_UP_POSITION, TIME, TIME),
            TopUpAction::None
        );
    }

    #[test]
    fn once_ended_it_stays_so_for_the_start() {
        let mut progress = Progress::default();
        progress.begin(1.0);
        let go = |progress: &mut Progress, force: f64| {
            top_up(&mut progress.top_up, force * GRADE, GRADE, 1.25, TIME, TIME)
        };
        assert_eq!(go(&mut progress, 0.2), TopUpAction::Step);
        assert_eq!(go(&mut progress, 0.2), TopUpAction::None);
        assert!(progress.top_up.done);
        assert_eq!(go(&mut progress, 0.5), TopUpAction::None);
        progress.begin(2.0);
        assert_eq!(go(&mut progress, 0.5), TopUpAction::Step);
    }

    fn standing() -> Situation {
        Situation {
            standing: true,
            speed_up: true,
            speed_asked: true,
            brake_applied: true,
            grade_force: GRADE,
            ..Situation::default()
        }
    }

    #[test]
    fn it_begins_with_the_whole_train_standing_on_its_brake() {
        assert!(begins(&standing()));
        let changes: [fn(&mut Situation); 6] = [
            |now| now.train_speed = -0.8,
            |now| now.brake_applied = false,
            |now| now.charged = false,
            |now| now.speed_up = false,
            |now| now.speed_asked = false,
            |now| now.standing = false,
        ];
        for (number, change) in changes.into_iter().enumerate() {
            let mut now = standing();
            change(&mut now);
            assert!(!begins(&now), "{number}");
        }
    }

    #[test]
    fn it_is_given_up_when_the_whole_train_rolls_back() {
        let back = |train_speed| {
            rolls_back(&Situation {
                speed: -1.0,
                train_speed,
                ..standing()
            })
        };
        assert!(!back(-0.1) && back(-0.6));
    }

    #[test]
    fn the_brake_is_let_go_once_the_power_holds_the_train() {
        for (pull, speed, time, holds) in [
            (1.05, 0.0, 10.0, false),
            (1.15, 0.0, 10.0, true),
            (0.5, 1.2, 10.0, true),
            (0.5, 0.0, HOLD_TIME - 1.0, false),
            (0.5, 0.0, HOLD_TIME + 1.0, true),
        ] {
            let now = Situation {
                pull: pull * GRADE,
                speed,
                ..standing()
            };
            assert_eq!(power_holds(&now, time), holds, "{pull} {speed} {time}");
        }
    }

    #[test]
    fn the_release_ends_with_the_brakes_off_or_after_its_time() {
        let off = Situation {
            released: true,
            ..standing()
        };
        assert!(!is_released(&standing(), 30.0) && is_released(&off, 30.0));
        assert!(
            !is_released(&standing(), RELEASE_TIME - 1.0) && is_released(&standing(), RELEASE_TIME + 1.0)
        );
    }

    #[test]
    fn against_the_releasing_brake_there_is_no_more_power_than_holds() {
        assert!(may_add_power(false, 3.0 * GRADE, GRADE) && may_add_power(true, 1.05 * GRADE, GRADE));
        assert!(!may_add_power(true, 1.15 * GRADE, GRADE));
        // an EU07 with 300 t on 10 per mille: its second notch jumps from 0.99 to 1.77 of what holds
        let notches = [29_000.0, 52_000.0, 79_000.0, 104_000.0];
        let holding = 300_000.0 * 9.81 * 0.01;
        let (mut notch, mut force) = (0, 0.0);
        for _ in 0..10 {
            if may_add_power(true, force, holding) && notch < notches.len() {
                force = notches[notch];
                notch += 1;
            }
        }
        assert_eq!(notch, 2);
        assert!((force / holding - 1.77).abs() < 0.0177);
    }
}
