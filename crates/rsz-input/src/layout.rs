// SPDX-License-Identifier: MPL-2.0
//! Named sets of keys, to choose from at the first start.

use crate::action::{Action, Context, PlayerAction as P};
use crate::bindings::KeyMap;
use crate::command::Command as C;
use crate::defaults::default_keys;
use crate::key::{Chord, Key as K};
use crate::text::{Language, Text, Texts, texts};

/// A named set of keys. The keys the player changes are kept as differences from it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyLayout {
    /// The keys of MaSzyna, with the handles on the number pad.
    #[default]
    Standard,
    /// For any keyboard without a number pad. It does without Insert, Delete, Home, End, Page Up, Page Down and Pause too,
    /// which many laptops hide or leave out.
    Laptop,
}

/// What a player has to find first, in the order of driving off and stopping. For showing a layout in a few lines.
const MAIN: &[C] = &[
    C::BatteryToggle,
    C::PantographToggleFront,
    C::PantographToggleRear,
    C::LineBreakerToggle,
    C::ConverterToggle,
    C::CompressorToggle,
    C::ReverserIncrease,
    C::ReverserDecrease,
    C::MasterControllerIncrease,
    C::MasterControllerDecrease,
    C::TrainBrakeRelease,
    C::TrainBrakeFirstService,
    C::TrainBrakeFullService,
    C::TrainBrakeEmergency,
    C::IndependentBrakeIncrease,
    C::IndependentBrakeDecrease,
    C::AlerterAcknowledge,
    C::HornLowActivate,
    C::DoorToggleLeft,
    C::DoorToggleRight,
    C::HeadlightToggleUpper,
    C::NearestCarCouplingIncrease,
    C::NearestCarCouplingDisconnect,
];

impl KeyLayout {
    /// Every layout, the one to offer first at the start.
    pub const ALL: [KeyLayout; 2] = [KeyLayout::Standard, KeyLayout::Laptop];

    /// The name in the settings.
    pub fn name(self) -> &'static str {
        match self {
            KeyLayout::Standard => "standard",
            KeyLayout::Laptop => "laptop",
        }
    }

    /// The layout of a name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layout| layout.name() == name)
    }

    /// Name and description for the player.
    pub fn text(self, language: Language) -> Text {
        const STANDARD: Texts = texts(
            "Standard",
            "Standardowy",
            "The keys of MaSzyna. Brakes and controllers are on the number pad.",
            "Klawisze z MaSzyny. Hamulce i nastawniki są na klawiaturze numerycznej.",
        );
        const LAPTOP: Texts = texts(
            "Laptop",
            "Laptop",
            "For keyboards without a number pad. The row of digits is the train brake, from release to emergency, with the \
             independent brake and the controller to the right of it.",
            "Dla klawiatur bez części numerycznej. Rząd cyfr to hamulec zespolony, od luzowania do hamowania nagłego, a na \
             prawo od niego są hamulec pomocniczy i nastawnik.",
        );
        match self {
            KeyLayout::Standard => STANDARD,
            KeyLayout::Laptop => LAPTOP,
        }
        .in_language(language)
    }

    /// Whether driving with it needs a number pad.
    pub fn needs_number_pad(self) -> bool {
        self == KeyLayout::Standard
    }

    /// The keys of a context.
    pub fn keys(self, context: Context) -> KeyMap {
        let mut map = default_keys(context);
        if self == KeyLayout::Laptop {
            let changes = LAPTOP
                .iter()
                .map(|(command, chords)| (Action::from(*command), *chords));
            let own = match context {
                Context::Driving => LAPTOP_DRIVING,
                Context::Walking => LAPTOP_WALKING,
            };
            for (action, chords) in
                changes.chain(own.iter().map(|(action, chords)| ((*action).into(), *chords)))
            {
                // the commands of the vehicle are refused on foot
                let _not_here = map.set(action, chords);
            }
        }
        map
    }

    /// The most important actions at the controls with their keys, for showing what a layout is like.
    pub fn main_keys(self, language: Language) -> Vec<(Action, String)> {
        let map = self.keys(Context::Driving);
        let found = MAIN
            .iter()
            .filter_map(|c| Some((Action::from(*c), map.hint(*c, language)?)));
        found.collect()
    }
}

const fn plain(key: K) -> Chord {
    Chord::plain(key)
}
const fn shift(key: K) -> Chord {
    Chord::shift(key)
}
const fn ctrl(key: K) -> Chord {
    Chord::ctrl(key)
}
const fn ctrl_shift(key: K) -> Chord {
    Chord::ctrl_shift(key)
}

/// What the laptop layout changes in the standard one. All the letters which have a place on any keyboard keep it, so that
/// guides for MaSzyna still fit, and Shift is fast and Ctrl the other way where four keys belong together.
///
/// Left out on purpose: Ctrl with a digit, which chooses a camera in MaSzyna; the function keys, which on many laptops need
/// Fn; Ctrl+Shift+0, which Windows can take for changing the keyboard; and the key left of 1, which isn't on all of them.
const LAPTOP: &[(C, &[Chord])] = &[
    // the train brake along the digits, as the handle goes
    (C::TrainBrakeCharging, &[plain(K::Digit1)]),
    (C::TrainBrakeRelease, &[plain(K::Digit2)]),
    (C::TrainBrakeFirstService, &[plain(K::Digit3)]),
    (C::TrainBrakeService, &[plain(K::Digit4)]),
    (C::TrainBrakeFullService, &[plain(K::Digit5)]),
    (C::TrainBrakeEmergency, &[plain(K::Digit6)]),
    // pairs, less on the left and more on the right
    (C::TrainBrakeDecrease, &[plain(K::Digit7)]),
    (C::TrainBrakeIncrease, &[plain(K::Digit8)]),
    (C::IndependentBrakeDecrease, &[plain(K::Digit9)]),
    (C::IndependentBrakeIncrease, &[plain(K::Digit0)]),
    (
        C::MasterControllerDecrease,
        &[plain(K::WheelDown), plain(K::Minus)],
    ),
    (C::MasterControllerIncrease, &[plain(K::WheelUp), plain(K::Equal)]),
    (
        C::MasterControllerDecreaseFast,
        &[shift(K::WheelDown), shift(K::Minus)],
    ),
    (
        C::MasterControllerIncreaseFast,
        &[shift(K::WheelUp), shift(K::Equal)],
    ),
    (C::SecondControllerDecrease, &[ctrl(K::Minus)]),
    (C::SecondControllerIncrease, &[ctrl(K::Equal)]),
    (C::SecondControllerDecreaseFast, &[ctrl_shift(K::Minus)]),
    (C::SecondControllerIncreaseFast, &[ctrl_shift(K::Equal)]),
    // at the end of the row
    (C::IndependentBrakeBailOff, &[plain(K::Backspace)]),
    (C::WheelSpinBrakeActivate, &[shift(K::Backspace)]),
    (C::TrainBrakeHandleOff, &[ctrl(K::Backspace)]),
    (C::DynamicBrakeControllerIncrease, &[plain(K::Backslash)]),
    (C::DynamicBrakeControllerDecrease, &[ctrl(K::Backslash)]),
    (C::DynamicBrakeControllerIncreaseFast, &[shift(K::Backslash)]),
    (C::DynamicBrakeControllerDecreaseFast, &[ctrl_shift(K::Backslash)]),
    // on the letters, where there is room
    (C::IndependentBrakeIncreaseFast, &[ctrl(K::A)]),
    (C::IndependentBrakeDecreaseFast, &[ctrl_shift(K::A)]),
    (C::TrainBrakeBasePressureIncrease, &[shift(K::D)]),
    (C::TrainBrakeBasePressureDecrease, &[ctrl(K::D)]),
    (C::TrainBrakeBasePressureReset, &[ctrl_shift(K::D)]),
    (C::TrainBrakeOperationToggle, &[ctrl_shift(K::Z)]),
    (C::TrainBrakeOperationModeIncrease, &[ctrl(K::T)]),
    (C::TrainBrakeOperationModeDecrease, &[ctrl_shift(K::T)]),
    (C::ManualBrakeIncrease, &[shift(K::J)]),
    (C::ManualBrakeDecrease, &[ctrl(K::J)]),
    (C::NearestCarCouplingIncrease, &[plain(K::K)]),
    (C::NearestCarCouplingDisconnect, &[shift(K::K)]),
    (C::NearestCarCouplerAdapterAttach, &[ctrl(K::K)]),
    (C::NearestCarCouplerAdapterRemove, &[ctrl_shift(K::K)]),
    (C::OccupiedCarCouplingDisconnect, &[ctrl_shift(K::X)]),
    (C::CabChangeBackward, &[ctrl_shift(K::N)]),
    (C::CabChangeForward, &[ctrl_shift(K::M)]),
    (C::MoveDown, &[plain(K::BracketLeft)]),
    (C::MoveUp, &[plain(K::BracketRight)]),
    (C::RadioChannelDecrease, &[ctrl(K::Comma)]),
    (C::RadioChannelIncrease, &[ctrl(K::Period)]),
    (C::RadioCall3Send, &[shift(K::R)]),
    (C::RadioStopSend, &[ctrl_shift(K::E)]),
    // rare, and out of the way of the brakes
    (C::GenericToggle0, &[ctrl(K::O)]),
    (C::GenericToggle1, &[ctrl_shift(K::Digit1)]),
    (C::GenericToggle2, &[ctrl_shift(K::Digit2)]),
    (C::GenericToggle3, &[ctrl_shift(K::Digit3)]),
    (C::GenericToggle4, &[ctrl_shift(K::Digit4)]),
    (C::GenericToggle5, &[ctrl_shift(K::Digit5)]),
    (C::GenericToggle6, &[ctrl_shift(K::Digit6)]),
    (C::GenericToggle7, &[ctrl_shift(K::Digit7)]),
    (C::GenericToggle8, &[ctrl_shift(K::Digit8)]),
    (C::GenericToggle9, &[ctrl_shift(K::Digit9)]),
    // the brackets move the camera whatever is held with them
    (C::VehicleMoveForwards, &[ctrl(K::Enter)]),
    (C::VehicleMoveBackwards, &[ctrl_shift(K::Enter)]),
];

/// The function keys stay, and these do the same without Fn.
const LAPTOP_DRIVING: &[(P, &[Chord])] = &[
    (P::Sit, &[plain(K::F4), shift(K::Enter)]),
    (P::ChangeView, &[plain(K::F5), shift(K::F4), shift(K::Tab)]),
];

const LAPTOP_WALKING: &[(P, &[Chord])] = &[(P::ChangeView, &[plain(K::F5), shift(K::F4), plain(K::Z)])];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, HashSet};

    /// Whether every keyboard has the key, the smallest ones too.
    fn is_everywhere(key: K) -> bool {
        (K::A..=K::Slash).contains(&key) && key != K::Backquote
            || (K::F1..=K::F12).contains(&key)
            || [K::Space, K::Enter, K::Tab, K::Backspace, K::Escape].contains(&key)
            || [K::Left, K::Right, K::Up, K::Down].contains(&key)
            || key.is_modifier()
            || key.is_wheel()
            || key == K::MouseLeft
    }

    #[test]
    fn the_laptop_layout_has_keys_every_laptop_has() {
        for context in Context::ALL {
            for (action, chords) in KeyLayout::Laptop.keys(context).iter() {
                for chord in chords {
                    assert!(is_everywhere(chord.key), "{}: {chord}", action.name());
                }
            }
        }
        assert!(!is_everywhere(K::Num0) && !is_everywhere(K::Insert) && !is_everywhere(K::Pause));
    }

    #[test]
    fn no_key_is_used_twice() {
        for layout in KeyLayout::ALL {
            for context in Context::ALL {
                let map = layout.keys(context);
                assert_eq!(map.conflicts(), [], "{layout:?} {context:?}");
                let mut owners = BTreeMap::new();
                for (action, chords) in map.iter() {
                    for chord in chords {
                        assert_eq!(owners.insert(*chord, action), None, "{chord}");
                        // and each one gives what it is for
                        assert_eq!(map.resolve(chord.key, chord.modifiers), Some(action), "{chord}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_laptop_layout_loses_nothing() {
        for context in Context::ALL {
            let laptop = KeyLayout::Laptop.keys(context);
            for (action, _) in KeyLayout::Standard.keys(context).iter() {
                assert!(!laptop.chords(action).is_empty(), "{}", action.name());
            }
        }
        // two which are dead in the standard layout, as in MaSzyna
        let driving = KeyLayout::Laptop.keys(Context::Driving);
        for command in [
            C::DynamicBrakeControllerIncrease,
            C::DynamicBrakeControllerDecrease,
        ] {
            assert_eq!(driving.chords(command).len(), 1);
        }
    }

    #[test]
    fn keys_with_a_meaning_elsewhere_are_left_alone() {
        let map = KeyLayout::Laptop.keys(Context::Driving);
        for digit in (K::Digit0 as usize)..=(K::Digit9 as usize) {
            let digit = K::ALL[digit];
            assert_eq!(map.holders(Chord::ctrl(digit)), [], "{digit:?}");
            let event = map.holders(Chord::shift(digit));
            assert!(matches!(event[..], [Action::Player(p)] if p.scenery_event().is_some()));
        }
        assert_eq!(map.holders(Chord::ctrl_shift(K::Digit0)), []);
        assert_eq!(map.holders(Chord::ctrl_shift(K::Escape)), []);
        assert_eq!(map.holders(Chord::ctrl(K::Space)), []);
    }

    #[test]
    fn the_changes_are_named_once_and_are_changes() {
        let commands: HashSet<_> = LAPTOP.iter().map(|(command, _)| command).collect();
        assert_eq!(commands.len(), LAPTOP.len());
        let standard = KeyLayout::Standard.keys(Context::Driving);
        for (command, chords) in LAPTOP {
            assert_ne!(standard.chords(*command), *chords, "{}", command.name());
        }
    }

    #[test]
    fn the_first_start_can_show_every_layout() {
        let mut names = HashSet::new();
        for layout in KeyLayout::ALL {
            assert_eq!(KeyLayout::from_name(layout.name()), Some(layout));
            for language in [Language::Polish, Language::English] {
                let text = layout.text(language);
                assert!(!text.name.is_empty() && text.description.ends_with('.'));
                assert!(!text.description.contains("  "));
                assert_eq!(layout.main_keys(language).len(), MAIN.len());
            }
            names.insert(layout.text(Language::Polish).name);
        }
        assert_eq!(names.len(), KeyLayout::ALL.len());
        let laptop = KeyLayout::Laptop.main_keys(Language::Polish);
        let release = laptop
            .iter()
            .find(|(action, _)| *action == C::TrainBrakeRelease.into());
        assert_eq!(release.map(|(_, keys)| keys.as_str()), Some("2"));
    }
}
