// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/keyboardinput.cpp (key)
//! From keys going down and up to actions.

use crate::action::Action;
use crate::bindings::KeyMap;
use crate::command::{Mode, Response};
use crate::event::{InputEvent, Phase};
use crate::key::{Key, Modifiers};
use crate::movement::is_direction;
use std::collections::{BTreeMap, BTreeSet};

/// The keys held and what each of them started.
///
/// A key keeps the action it had when it went down, whatever happens to the modifiers until it goes up. The C++ looks the
/// action up again when the system repeats the key; there a brake keeps moving when Shift is let go before its key.
#[derive(Clone, Debug, Default)]
pub(crate) struct Keyboard {
    held: BTreeMap<Key, Option<Action>>,
}

impl Keyboard {
    /// The modifiers held.
    pub(crate) fn modifiers(&self) -> Modifiers {
        let held = self.held.keys().map(|key| key.modifier());
        held.fold(Modifiers::NONE, Modifiers::union)
    }

    /// The directions of movement held.
    pub(crate) fn directions(&self) -> BTreeSet<Action> {
        self.held
            .values()
            .flatten()
            .copied()
            .filter(|a| is_direction(*a))
            .collect()
    }

    fn is_active(&self, action: Action) -> bool {
        self.held.values().any(|a| *a == Some(action))
    }

    /// A key went down, or the system repeated it. Returns whether it has an action. Without a map it has none, but counts as
    /// held.
    pub(crate) fn press(&mut self, map: Option<&KeyMap>, key: Key, out: &mut Vec<InputEvent>) -> bool {
        if key.is_wheel() {
            return self.turn_wheel(map, key, out);
        }
        if let Some(action) = self.held.get(&key) {
            if let Some(action) = action.filter(|a| repeats(*a)) {
                out.push(InputEvent::new(action, Phase::Repeat));
            }
            return action.is_some();
        }
        let action = map.and_then(|m| m.resolve(key, self.modifiers()));
        // two keys of one action are one press, which lasts until both are up
        if let Some(action) = action.filter(|a| !is_direction(*a) && !self.is_active(*a)) {
            out.push(InputEvent::new(action, Phase::Press));
        }
        self.held.insert(key, action);
        action.is_some()
    }

    /// A key went up.
    pub(crate) fn release(&mut self, key: Key, out: &mut Vec<InputEvent>) -> bool {
        let Some(Some(action)) = self.held.remove(&key) else {
            return false;
        };
        if !is_direction(action) && !self.is_active(action) {
            out.push(InputEvent::new(action, Phase::Release));
        }
        true
    }

    /// A notch of the wheel is a press with nothing after it. The controllers of some vehicles spring back on a release, so
    /// they get none, as in the C++; what works until the release has to get one.
    fn turn_wheel(&self, map: Option<&KeyMap>, key: Key, out: &mut Vec<InputEvent>) -> bool {
        let Some(action) = map.and_then(|m| m.resolve(key, self.modifiers())) else {
            return false;
        };
        if is_direction(action) || self.is_active(action) {
            return true;
        }
        out.push(InputEvent::new(action, Phase::Press));
        if action.response() == Response::Hold || is_continuous(action) {
            out.push(InputEvent::new(action, Phase::Release));
        }
        true
    }

    /// Ends everything the keys started. The keys stay down without a meaning, until each is pressed anew.
    pub(crate) fn let_go(&mut self, out: &mut Vec<InputEvent>) {
        let actions: BTreeSet<Action> = self.held.values_mut().filter_map(Option::take).collect();
        let ended = actions.into_iter().filter(|a| !is_direction(*a));
        out.extend(ended.map(|a| InputEvent::new(a, Phase::Release)));
    }

    /// Forgets all keys, since whether they go up can't be known any more.
    pub(crate) fn forget(&mut self, out: &mut Vec<InputEvent>) {
        self.let_go(out);
        self.held.clear();
    }
}

fn is_continuous(action: Action) -> bool {
    matches!(action, Action::Command(command) if command.info().mode == Mode::Continuous)
}

/// The steps of the simulation repeat a continuous command, and nobody cares about a repeated press of the others.
pub(crate) fn repeats(action: Action) -> bool {
    matches!(action.response(), Response::Repeat | Response::Hold)
        && !is_continuous(action)
        && !is_direction(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Context, PlayerAction as P};
    use crate::command::Command as C;
    use crate::defaults::default_keys;

    struct Fixture {
        keyboard: Keyboard,
        map: KeyMap,
    }

    impl Fixture {
        fn new(context: Context) -> Self {
            Self {
                keyboard: Keyboard::default(),
                map: default_keys(context),
            }
        }

        /// Presses the keys with `+` and lets go of those with `-`.
        fn play(&mut self, keys: &[(char, Key)]) -> Vec<(Action, Phase)> {
            let mut out = Vec::new();
            for (what, key) in keys {
                match what {
                    '+' => self.keyboard.press(Some(&self.map), *key, &mut out),
                    _ => self.keyboard.release(*key, &mut out),
                };
            }
            out.into_iter().map(|e| (e.action, e.phase)).collect()
        }
    }

    #[test]
    fn a_held_key_presses_repeats_and_releases() {
        let mut driving = Fixture::new(Context::Driving);
        let events = driving.play(&[('+', Key::NumAdd), ('+', Key::NumAdd), ('-', Key::NumAdd)]);
        let action = Action::from(C::MasterControllerIncrease);
        let phases = [Phase::Press, Phase::Repeat, Phase::Release];
        assert_eq!(events, phases.map(|phase| (action, phase)));
    }

    #[test]
    fn letting_go_of_shift_first_still_ends_the_action() {
        let mut driving = Fixture::new(Context::Driving);
        let keys = [
            ('+', Key::LeftShift),
            ('+', Key::S),
            ('-', Key::LeftShift),
            ('+', Key::S),
            ('-', Key::S),
        ];
        let sand = Action::from(C::SandboxActivate);
        let expected = [
            (sand, Phase::Press),
            (sand, Phase::Repeat),
            (sand, Phase::Release),
        ];
        assert_eq!(driving.play(&keys), expected);
    }

    #[test]
    fn two_keys_of_one_action_are_one_press() {
        let mut walking = Fixture::new(Context::Walking);
        let run = Action::from(P::Run);
        assert_eq!(
            walking.play(&[('+', Key::LeftShift), ('+', Key::RightShift)]),
            [(run, Phase::Press)]
        );
        assert_eq!(walking.play(&[('-', Key::LeftShift)]), []);
        assert!(walking.keyboard.modifiers().shift);
        assert_eq!(walking.play(&[('-', Key::RightShift)]), [(run, Phase::Release)]);
    }

    #[test]
    fn directions_are_collected() {
        let mut walking = Fixture::new(Context::Walking);
        assert_eq!(walking.play(&[('+', Key::W), ('+', Key::D)]), []);
        let directions = [P::WalkForward.into(), P::WalkRight.into()].into();
        assert_eq!(walking.keyboard.directions(), directions);
    }

    #[test]
    fn running_does_not_disable_the_other_keys() {
        let mut walking = Fixture::new(Context::Walking);
        let events = walking.play(&[('+', Key::LeftShift), ('+', Key::W), ('+', Key::Space)]);
        assert_eq!(
            events,
            [(P::Run.into(), Phase::Press), (P::Jump.into(), Phase::Press)]
        );
    }

    #[test]
    fn the_wheel_gives_a_press_per_notch() {
        let mut driving = Fixture::new(Context::Driving);
        let action = Action::from(C::MasterControllerIncrease);
        let turns = [('+', Key::WheelUp), ('+', Key::WheelUp)];
        assert_eq!(
            driving.play(&turns),
            [(action, Phase::Press), (action, Phase::Press)]
        );
        let fast = driving.play(&[('+', Key::RightShift), ('+', Key::WheelDown)]);
        assert_eq!(fast, [(C::MasterControllerDecreaseFast.into(), Phase::Press)]);
    }

    #[test]
    fn everything_ends_when_the_context_changes() {
        let mut driving = Fixture::new(Context::Driving);
        driving.play(&[('+', Key::A), ('+', Key::W)]);
        let mut out = Vec::new();
        driving.keyboard.let_go(&mut out);
        assert!(
            out.contains(&InputEvent::new(C::HornLowActivate, Phase::Release)),
            "{out:?}"
        );
        // the key is still down: neither its repeat nor its release means anything
        assert_eq!(driving.play(&[('+', Key::A), ('-', Key::A)]), []);
        let again = driving.play(&[('+', Key::A)]);
        assert_eq!(again, [(C::HornLowActivate.into(), Phase::Press)]);
    }
}
