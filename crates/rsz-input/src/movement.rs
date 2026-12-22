// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/keyboardinput.cpp (poll), input/movementaxis.h
//! Moving with keys: pairs of keys make the two directions of a movement.

use crate::action::{Action, Context, PlayerAction as P};
use crate::command::Command as C;
use crate::event::InputEvent;
use crate::key::Modifiers;
use std::collections::BTreeSet;

/// Whether the action is one of the directions collected here instead of being sent by itself.
pub(crate) fn is_direction(action: Action) -> bool {
    matches!(
        action,
        Action::Command(C::MoveLeft | C::MoveRight | C::MoveForward | C::MoveBack | C::MoveUp | C::MoveDown)
            | Action::Player(P::WalkLeft | P::WalkRight | P::WalkForward | P::WalkBack)
    )
}

/// 1 while the first action is held, otherwise -1 while the second one is, otherwise 0. The first wins when both are held.
fn axis(held: &BTreeSet<Action>, first: impl Into<Action>, second: impl Into<Action>) -> f64 {
    if held.contains(&first.into()) {
        1.0
    } else if held.contains(&second.into()) {
        -1.0
    } else {
        0.0
    }
}

/// Remembers the last movement, to say once that it ended.
#[derive(Clone, Debug, Default)]
pub(crate) struct Movement {
    horizontal: [f64; 2],
    vertical: f64,
    walk: [f64; 2],
}

impl Movement {
    /// Sends the movement of the directions held, at every call while there is any and once when it ends. Shift moves faster
    /// and Ctrl much faster at the controls, where the movement is that of the camera; on foot running is an action.
    pub(crate) fn poll(
        &mut self,
        context: Context,
        held: &BTreeSet<Action>,
        modifiers: Modifiers,
        out: &mut Vec<InputEvent>,
    ) {
        let driving = context == Context::Driving;
        let speed = if modifiers.shift { 1.0 } else { 2.0 / 3.0 };
        let mut horizontal = [0.0; 2];
        let mut vertical = 0.0;
        let mut walk = [0.0; 2];
        if driving {
            // left wins over right, so it goes first
            let sideways = -axis(held, C::MoveLeft, C::MoveRight);
            horizontal = [speed * sideways, speed * axis(held, C::MoveForward, C::MoveBack)];
            vertical = speed * axis(held, C::MoveUp, C::MoveDown);
        } else {
            walk = [
                -axis(held, P::WalkLeft, P::WalkRight),
                axis(held, P::WalkForward, P::WalkBack),
            ];
            if walk[0] != 0.0 && walk[1] != 0.0 {
                // no faster across than straight ahead
                walk = walk.map(|v| v * std::f64::consts::FRAC_1_SQRT_2);
            }
        }
        // -0.0 is no movement, but looks odd in a log
        horizontal = horizontal.map(|v| v + 0.0);
        walk = walk.map(|v| v + 0.0);

        if horizontal != [0.0; 2] || self.horizontal != [0.0; 2] {
            let command = if modifiers.ctrl {
                C::MoveHorizontalFast
            } else {
                C::MoveHorizontal
            };
            out.push(InputEvent::value(command, horizontal));
        }
        if vertical != 0.0 || self.vertical != 0.0 {
            let command = if modifiers.ctrl {
                C::MoveVerticalFast
            } else {
                C::MoveVertical
            };
            out.push(InputEvent::value(command, [vertical, 0.0]));
        }
        if walk != [0.0; 2] || self.walk != [0.0; 2] {
            out.push(InputEvent::value(P::Walk, walk));
        }
        *self = Self {
            horizontal,
            vertical,
            walk,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // test_movement_axis.cpp
    #[test]
    fn the_first_of_two_keys_wins() {
        let held = |actions: &[C]| actions.iter().map(|a| Action::from(*a)).collect::<BTreeSet<_>>();
        assert_eq!(axis(&held(&[]), C::MoveLeft, C::MoveRight), 0.0);
        assert_eq!(axis(&held(&[C::MoveLeft]), C::MoveLeft, C::MoveRight), 1.0);
        assert_eq!(axis(&held(&[C::MoveRight]), C::MoveLeft, C::MoveRight), -1.0);
        assert_eq!(
            axis(&held(&[C::MoveLeft, C::MoveRight]), C::MoveLeft, C::MoveRight),
            1.0
        );
    }

    #[test]
    fn the_camera_moves_and_stops() {
        let mut movement = Movement::default();
        let mut out = Vec::new();
        let mut held: BTreeSet<Action> = [C::MoveLeft.into(), C::MoveUp.into()].into();
        movement.poll(Context::Driving, &held, Modifiers::NONE, &mut out);
        let slow = 2.0 / 3.0;
        let expected = [
            InputEvent::value(C::MoveHorizontal, [-slow, 0.0]),
            InputEvent::value(C::MoveVertical, [slow, 0.0]),
        ];
        assert_eq!(out, expected);
        out.clear();
        held.remove(&C::MoveUp.into());
        let fast = Modifiers {
            shift: true,
            ctrl: true,
            alt: false,
        };
        movement.poll(Context::Driving, &held, fast, &mut out);
        assert_eq!(out[0], InputEvent::value(C::MoveHorizontalFast, [-1.0, 0.0]));
        assert_eq!(out[1], InputEvent::value(C::MoveVerticalFast, [0.0, 0.0]));
        out.clear();
        for _ in 0..3 {
            movement.poll(Context::Driving, &BTreeSet::new(), Modifiers::NONE, &mut out);
        }
        assert_eq!(out, [InputEvent::value(C::MoveHorizontal, [0.0, 0.0])]);
    }

    #[test]
    fn walking_across_is_no_faster() {
        let mut movement = Movement::default();
        let mut out = Vec::new();
        let held = [P::WalkForward.into(), P::WalkRight.into()].into();
        movement.poll(Context::Walking, &held, Modifiers::NONE, &mut out);
        let [event] = out[..] else { panic!("{out:?}") };
        assert_eq!(event.action, P::Walk.into());
        assert!((event.value[0].hypot(event.value[1]) - 1.0).abs() < 1e-12);
        assert!(event.value[0] > 0.0 && event.value[1] > 0.0);
    }
}
