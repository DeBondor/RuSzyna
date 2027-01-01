// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/driverkeyboardinput.cpp (default_bindings)
//! The keys and buttons RuSzyna starts with.

use crate::action::{Action, Context, PlayerAction as P};
use crate::axis::Param;
use crate::bindings::KeyMap;
use crate::command::Command as C;
use crate::gamepad::{AxisBinding, AxisLayer, ButtonBinding, PadAxis, PadButton, PadMap};
use crate::key::{Chord, Key as K};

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

/// The keys MaSzyna has without a file of the player. Two combinations are in it twice, Ctrl with the 3 and the 9 of the
/// numeric keypad; there the command later in the list of the commands works, so the dynamic brake can't be reached.
pub const MASZYNA_KEYS: &[(C, Chord)] = &[
    (C::AiDriverEnable, shift(K::Q)),
    (C::AiDriverDisable, plain(K::Q)),
    (C::MasterControllerIncrease, plain(K::NumAdd)),
    (C::MasterControllerIncreaseFast, shift(K::NumAdd)),
    (C::MasterControllerDecrease, plain(K::NumSubtract)),
    (C::MasterControllerDecreaseFast, shift(K::NumSubtract)),
    (C::DynamicBrakeControllerIncrease, ctrl(K::Num3)),
    (C::DynamicBrakeControllerDecrease, ctrl(K::Num9)),
    (C::DynamicBrakeControllerIncreaseFast, ctrl_shift(K::Num3)),
    (C::DynamicBrakeControllerDecreaseFast, ctrl_shift(K::Num9)),
    (C::SecondControllerIncrease, plain(K::NumDivide)),
    (C::SecondControllerIncreaseFast, shift(K::NumDivide)),
    (C::SecondControllerDecrease, plain(K::NumMultiply)),
    (C::SecondControllerDecreaseFast, shift(K::NumMultiply)),
    (C::MuCurrentIndicatorOtherSourceActivate, shift(K::Z)),
    (C::IndependentBrakeIncrease, plain(K::Num1)),
    (C::IndependentBrakeIncreaseFast, shift(K::Num1)),
    (C::IndependentBrakeDecrease, plain(K::Num7)),
    (C::IndependentBrakeDecreaseFast, shift(K::Num7)),
    (C::IndependentBrakeBailOff, plain(K::Num4)),
    (C::TrainBrakeIncrease, plain(K::Num3)),
    (C::TrainBrakeDecrease, plain(K::Num9)),
    (C::TrainBrakeCharging, plain(K::NumDecimal)),
    (C::TrainBrakeRelease, plain(K::Num6)),
    (C::TrainBrakeFirstService, plain(K::Num8)),
    (C::TrainBrakeService, plain(K::Num5)),
    (C::TrainBrakeFullService, plain(K::Num2)),
    (C::TrainBrakeHandleOff, ctrl(K::Num5)),
    (C::TrainBrakeEmergency, plain(K::Num0)),
    (C::TrainBrakeBasePressureIncrease, ctrl(K::Num3)),
    (C::TrainBrakeBasePressureDecrease, ctrl(K::Num9)),
    (C::TrainBrakeBasePressureReset, ctrl(K::Num6)),
    (C::TrainBrakeOperationToggle, ctrl(K::Num4)),
    (C::ManualBrakeIncrease, ctrl(K::Num1)),
    (C::ManualBrakeDecrease, ctrl(K::Num7)),
    (C::AlarmChainToggle, ctrl_shift(K::B)),
    (C::WheelSpinBrakeActivate, plain(K::NumEnter)),
    (C::SandboxActivate, shift(K::S)),
    (C::ReverserIncrease, plain(K::D)),
    (C::ReverserDecrease, plain(K::R)),
    (C::WaterPumpBreakerToggle, ctrl(K::W)),
    (C::WaterPumpToggle, plain(K::W)),
    (C::WaterHeaterBreakerToggle, ctrl_shift(K::W)),
    (C::WaterHeaterToggle, shift(K::W)),
    (C::WaterCircuitsLinkToggle, shift(K::H)),
    (C::FuelPumpToggle, plain(K::F)),
    (C::TractionModeToggle, shift(K::G)),
    (C::GensetToggle, ctrl(K::G)),
    (C::OilPumpToggle, shift(K::F)),
    (C::LineBreakerToggle, plain(K::M)),
    (C::ConverterToggle, plain(K::X)),
    (C::ConverterToggleLocal, shift(K::X)),
    (C::ConverterOverloadRelayReset, ctrl(K::N)),
    (C::CompressorToggle, plain(K::C)),
    (C::CompressorToggleLocal, shift(K::C)),
    (C::MotorOverloadRelayThresholdToggle, ctrl(K::F)),
    (C::MotorOverloadRelayReset, plain(K::N)),
    (C::NotchingRelayToggle, plain(K::G)),
    (C::EpBrakeControlToggle, ctrl(K::Z)),
    (C::TrainBrakeOperationModeIncrease, ctrl(K::Num2)),
    (C::TrainBrakeOperationModeDecrease, ctrl(K::Num8)),
    (C::BrakeActingSpeedIncrease, shift(K::B)),
    (C::BrakeActingSpeedDecrease, plain(K::B)),
    (C::BrakeLoadCompensationIncrease, ctrl_shift(K::H)),
    (C::BrakeLoadCompensationDecrease, ctrl(K::H)),
    (C::MuBrakingIndicatorToggle, shift(K::L)),
    (C::AlerterAcknowledge, plain(K::Space)),
    (C::HornLowActivate, plain(K::A)),
    (C::HornHighActivate, plain(K::S)),
    (C::WhistleActivate, plain(K::Z)),
    (C::RadioToggle, ctrl(K::R)),
    (C::RadioChannelIncrease, plain(K::Equal)),
    (C::RadioChannelDecrease, plain(K::Minus)),
    (C::RadioStopSend, ctrl_shift(K::Pause)),
    (C::RadioStopTest, ctrl_shift(K::R)),
    (C::RadioCall3Send, plain(K::Backspace)),
    (C::CabChangeForward, plain(K::Home)),
    (C::CabChangeBackward, plain(K::End)),
    (C::MoveLeft, plain(K::Left)),
    (C::MoveRight, plain(K::Right)),
    (C::MoveForward, plain(K::Up)),
    (C::MoveBack, plain(K::Down)),
    (C::MoveUp, plain(K::PageUp)),
    (C::MoveDown, plain(K::PageDown)),
    (C::NearestCarCouplingIncrease, plain(K::Insert)),
    (C::NearestCarCouplingDisconnect, plain(K::Delete)),
    (C::NearestCarCouplerAdapterAttach, ctrl(K::Insert)),
    (C::NearestCarCouplerAdapterRemove, ctrl(K::Delete)),
    (C::OccupiedCarCouplingDisconnect, shift(K::Delete)),
    (C::DoorToggleLeft, plain(K::Comma)),
    (C::DoorToggleRight, plain(K::Period)),
    (C::DoorPermitLeft, shift(K::Comma)),
    (C::DoorPermitRight, shift(K::Period)),
    (C::DoorPermitPresetActivateNext, ctrl_shift(K::Period)),
    (C::DoorPermitPresetActivatePrevious, ctrl_shift(K::Comma)),
    (C::DoorOpenAll, shift(K::Slash)),
    (C::DoorCloseAll, ctrl(K::Slash)),
    (C::DoorModeToggle, ctrl_shift(K::Slash)),
    (C::DepartureAnnounce, plain(K::Slash)),
    (C::DoorLockToggle, ctrl(K::S)),
    (C::PantographCompressorValveToggle, ctrl(K::V)),
    (C::PantographCompressorActivate, shift(K::V)),
    (C::PantographToggleFront, plain(K::P)),
    (C::PantographToggleRear, plain(K::O)),
    (C::PantographLowerAll, ctrl(K::P)),
    (C::PantographSelectNext, shift(K::P)),
    (C::PantographSelectPrevious, shift(K::O)),
    (C::PantographToggleSelected, ctrl_shift(K::O)),
    (C::HeatingToggle, plain(K::H)),
    (C::LightsPresetActivateNext, shift(K::T)),
    (C::LightsPresetActivatePrevious, plain(K::T)),
    (C::HeadlightToggleLeft, plain(K::Y)),
    (C::HeadlightToggleRight, plain(K::I)),
    (C::HeadlightToggleUpper, plain(K::U)),
    (C::RedMarkerToggleLeft, shift(K::Y)),
    (C::RedMarkerToggleRight, shift(K::I)),
    (C::HeadlightToggleRearLeft, ctrl(K::Y)),
    (C::HeadlightToggleRearRight, ctrl(K::I)),
    (C::HeadlightToggleRearUpper, ctrl(K::U)),
    (C::RedMarkerToggleRearLeft, ctrl_shift(K::Y)),
    (C::RedMarkerToggleRearRight, ctrl_shift(K::I)),
    (C::RedMarkersToggle, shift(K::E)),
    (C::EndSignalsToggle, plain(K::E)),
    (C::HeadlightsDimToggle, ctrl(K::L)),
    (C::MotorConnectorsOpen, plain(K::L)),
    (C::MotorDisconnect, ctrl(K::E)),
    (C::InteriorLightToggle, plain(K::Quote)),
    (C::InteriorLightDimToggle, ctrl(K::Quote)),
    (C::FlashlightToggle, ctrl_shift(K::F)),
    (C::InstrumentLightToggle, plain(K::Semicolon)),
    (C::DashboardLightToggle, shift(K::Semicolon)),
    (C::TimetableLightToggle, shift(K::Quote)),
    (C::GenericToggle0, plain(K::Digit0)),
    (C::GenericToggle1, plain(K::Digit1)),
    (C::GenericToggle2, plain(K::Digit2)),
    (C::GenericToggle3, plain(K::Digit3)),
    (C::GenericToggle4, plain(K::Digit4)),
    (C::GenericToggle5, plain(K::Digit5)),
    (C::GenericToggle6, plain(K::Digit6)),
    (C::GenericToggle7, plain(K::Digit7)),
    (C::GenericToggle8, plain(K::Digit8)),
    (C::GenericToggle9, plain(K::Digit9)),
    (C::BatteryToggle, plain(K::J)),
    (C::MotorBlowersToggleFront, shift(K::N)),
    (C::MotorBlowersToggleRear, shift(K::M)),
    (C::MotorBlowersDisableAll, ctrl(K::M)),
    (C::TimeJumpLarge, ctrl(K::F1)),
    (C::TimeJumpSmall, shift(K::F1)),
    (C::VehicleMoveForwards, ctrl(K::BracketLeft)),
    (C::VehicleMoveBackwards, ctrl(K::BracketRight)),
    (C::VehicleBoost, ctrl(K::Tab)),
    (C::DebugToggle, ctrl_shift(K::F12)),
    (C::PauseToggle, plain(K::Escape)),
    (C::SnapshotSave, ctrl_shift(K::F9)),
];

/// Commands MaSzyna has no key for. C clears the glass. The rest is what one reaches for again and again in a steam locomotive, on keys
/// which are free in both layouts, so that no other cab loses one; with Ctrl+Shift it is the other way.
pub(crate) const MORE_COMMANDS: &[(C, Chord)] = &[
    (C::WiperSwitchIncrease, ctrl(K::C)),
    (C::WiperSwitchDecrease, ctrl_shift(K::C)),
    (C::SteamBlowerIncrease, ctrl(K::Q)),
    (C::SteamBlowerDecrease, ctrl_shift(K::Q)),
    (C::SteamFireDoorIncrease, shift(K::U)),
    (C::SteamFireDoorDecrease, ctrl_shift(K::U)),
    (C::SteamLiveInjectorIncrease, ctrl(K::Semicolon)),
    (C::SteamLiveInjectorDecrease, ctrl_shift(K::Semicolon)),
    (C::SteamCocksToggle, ctrl(K::X)),
    (C::SteamFiremanToggle, ctrl_shift(K::S)),
];

/// What RuSzyna adds at the controls. None of these keys has a command in MaSzyna, except that F4 leaves the cab, Shift+F4
/// changes the view, Tab shows the map and Shift with a digit runs an event of the scenery there as well.
const DRIVING_KEYS: &[(P, &[Chord])] = &[
    (P::Sit, &[plain(K::F4)]),
    (P::ChangeView, &[plain(K::F5), shift(K::F4)]),
    (P::ZoomIn, &[ctrl(K::WheelUp)]),
    (P::ZoomOut, &[ctrl(K::WheelDown)]),
    (P::ToggleCursor, &[plain(K::LeftAlt), plain(K::RightAlt)]),
    (P::PushToTalk, &[plain(K::V)]),
    (P::Chat, &[plain(K::Enter)]),
    (P::Map, &[plain(K::Tab)]),
    (P::RecenterHead, &[plain(K::F9)]),
];

/// On foot.
const WALKING_KEYS: &[(P, &[Chord])] = &[
    (P::WalkForward, &[plain(K::W), plain(K::Up)]),
    (P::WalkBack, &[plain(K::S), plain(K::Down)]),
    (P::WalkLeft, &[plain(K::A), plain(K::Left)]),
    (P::WalkRight, &[plain(K::D), plain(K::Right)]),
    (P::Run, &[plain(K::LeftShift), plain(K::RightShift)]),
    (P::Jump, &[plain(K::Space)]),
    (P::Crouch, &[plain(K::C)]),
    (P::Use, &[plain(K::E), plain(K::MouseLeft)]),
    (P::Sit, &[plain(K::X), plain(K::F4)]),
    (P::ChangeView, &[plain(K::F5), shift(K::F4)]),
    (P::ZoomIn, &[ctrl(K::WheelUp)]),
    (P::ZoomOut, &[ctrl(K::WheelDown)]),
    (P::ToggleCursor, &[plain(K::LeftAlt), plain(K::RightAlt)]),
    (P::PushToTalk, &[plain(K::V)]),
    (P::Chat, &[plain(K::Enter)]),
    (P::Map, &[plain(K::Tab)]),
    (P::Conductor, &[plain(K::O)]),
    (P::RecenterHead, &[plain(K::F9)]),
];

/// The turns of the wheel work the master controller at the controls, with Shift quickly.
const WHEEL_KEYS: &[(C, Chord)] = &[
    (C::MasterControllerIncrease, plain(K::WheelUp)),
    (C::MasterControllerDecrease, plain(K::WheelDown)),
    (C::MasterControllerIncreaseFast, shift(K::WheelUp)),
    (C::MasterControllerDecreaseFast, shift(K::WheelDown)),
];

const SCENERY_EVENTS: &[(P, Chord)] = &[
    (P::SceneryEvent0, shift(K::Digit0)),
    (P::SceneryEvent1, shift(K::Digit1)),
    (P::SceneryEvent2, shift(K::Digit2)),
    (P::SceneryEvent3, shift(K::Digit3)),
    (P::SceneryEvent4, shift(K::Digit4)),
    (P::SceneryEvent5, shift(K::Digit5)),
    (P::SceneryEvent6, shift(K::Digit6)),
    (P::SceneryEvent7, shift(K::Digit7)),
    (P::SceneryEvent8, shift(K::Digit8)),
    (P::SceneryEvent9, shift(K::Digit9)),
];

/// The keys of a context before the player changes anything.
pub fn default_keys(context: Context) -> KeyMap {
    let mut entries: Vec<(Action, Chord)> = Vec::new();
    let mut commands: Vec<_> = MASZYNA_KEYS.to_vec();
    // the later command of a shared key is the one which works; the other one gets no key rather than a dead one
    commands.sort_unstable_by_key(|(command, _)| *command);
    let taken_later = |i: usize| commands[i + 1..].iter().any(|(_, chord)| *chord == commands[i].1);
    entries.extend(
        (0..commands.len())
            .filter(|i| !taken_later(*i))
            .map(|i| (commands[i].0.into(), commands[i].1)),
    );
    let own = match context {
        Context::Driving => {
            entries.extend(
                WHEEL_KEYS
                    .iter()
                    .chain(MORE_COMMANDS)
                    .map(|(command, chord)| ((*command).into(), *chord)),
            );
            DRIVING_KEYS
        }
        Context::Walking => {
            entries.push((C::FlashlightToggle.into(), plain(K::F)));
            WALKING_KEYS
        }
    };
    for (action, chords) in own {
        entries.extend(chords.iter().map(|chord| ((*action).into(), *chord)));
    }
    entries.extend(
        SCENERY_EVENTS
            .iter()
            .map(|(action, chord)| ((*action).into(), *chord)),
    );

    let mut map = KeyMap::empty(context);
    for (action, chord) in entries {
        let mut chords = map.chords(action).to_vec();
        chords.push(chord);
        // the commands of the vehicle are refused on foot, which is what keeps them out of there
        let _not_here = map.set(action, &chords);
    }
    map
}

fn button(action: impl Into<Action>) -> ButtonBinding {
    ButtonBinding::Action(action.into())
}

fn value(action: impl Into<Action>, param: Param, inverted: bool) -> AxisBinding {
    AxisBinding::Value {
        action: action.into(),
        param,
        inverted,
        range: None,
    }
}

fn pair(positive: C, negative: C) -> AxisBinding {
    AxisBinding::Pair {
        positive: Some(positive.into()),
        negative: Some(negative.into()),
    }
}

/// The buttons and sticks of a gamepad before the player changes anything. At the controls a bumper turns the left stick into
/// a brake handle while it is held.
pub fn default_pad(context: Context) -> PadMap {
    use PadAxis as X;
    use PadButton as B;
    let mut map = PadMap::default();
    let buttons: Vec<(B, ButtonBinding)> = match context {
        Context::Driving => vec![
            (B::SOUTH, button(C::AlerterAcknowledge)),
            (B::EAST, button(C::IndependentBrakeBailOff)),
            (B::WEST, button(C::HornLowActivate)),
            (B::NORTH, button(C::HornHighActivate)),
            (B::LEFT_BUMPER, ButtonBinding::Mode),
            (B::RIGHT_BUMPER, ButtonBinding::Mode),
            (B::BACK, button(P::Sit)),
            (B::START, button(C::PauseToggle)),
            (B::LEFT_THUMB, button(C::SandboxActivate)),
            (B::RIGHT_THUMB, button(P::ChangeView)),
            (B::DPAD_UP, button(C::MasterControllerIncrease)),
            (B::DPAD_DOWN, button(C::MasterControllerDecrease)),
            (B::DPAD_LEFT, button(C::ReverserDecrease)),
            (B::DPAD_RIGHT, button(C::ReverserIncrease)),
        ],
        Context::Walking => vec![
            (B::SOUTH, button(P::Jump)),
            (B::EAST, button(P::Crouch)),
            (B::WEST, button(P::Use)),
            (B::NORTH, button(P::Sit)),
            (B::LEFT_BUMPER, button(C::FlashlightToggle)),
            (B::RIGHT_BUMPER, button(P::PushToTalk)),
            (B::BACK, button(P::Map)),
            (B::START, button(C::PauseToggle)),
            (B::LEFT_THUMB, button(P::Run)),
            (B::RIGHT_THUMB, button(P::ChangeView)),
        ],
    };
    map.buttons.extend(buttons);
    let axes: Vec<(X, AxisLayer, AxisBinding)> = match context {
        Context::Driving => vec![
            (X::LEFT_X, None, value(C::MoveHorizontal, Param::First, false)),
            (X::LEFT_Y, None, value(C::MoveHorizontal, Param::Second, true)),
            (X::RIGHT_X, None, value(C::ViewTurn, Param::First, false)),
            (X::RIGHT_Y, None, value(C::ViewTurn, Param::Second, false)),
            (
                X::LEFT_Y,
                Some(B::LEFT_BUMPER),
                pair(C::TrainBrakeIncrease, C::TrainBrakeDecrease),
            ),
            (
                X::LEFT_Y,
                Some(B::RIGHT_BUMPER),
                pair(C::IndependentBrakeIncrease, C::IndependentBrakeDecrease),
            ),
        ],
        Context::Walking => vec![
            (X::LEFT_X, None, value(P::Walk, Param::First, false)),
            (X::LEFT_Y, None, value(P::Walk, Param::Second, true)),
            (X::RIGHT_X, None, value(P::Look, Param::First, false)),
            (X::RIGHT_Y, None, value(P::Look, Param::Second, false)),
        ],
    };
    for (axis, layer, binding) in axes {
        map.axes.entry(axis).or_default().insert(layer, binding);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::overlaps;

    #[test]
    fn the_defaults_have_no_conflict_within_a_context() {
        for context in Context::ALL {
            assert_eq!(default_keys(context).conflicts(), [], "{context:?}");
        }
    }

    #[test]
    fn maszyna_keys_work_at_the_controls() {
        let map = default_keys(Context::Driving);
        assert_eq!(MASZYNA_KEYS.len(), 154);
        let mut lost = Vec::new();
        for (command, chord) in MASZYNA_KEYS {
            if map.resolve(chord.key, chord.modifiers) != Some((*command).into()) {
                lost.push(*command);
            }
        }
        // these two are dead in MaSzyna as well
        assert_eq!(
            lost,
            [
                C::DynamicBrakeControllerIncrease,
                C::DynamicBrakeControllerDecrease
            ]
        );
    }

    #[test]
    fn a_steam_locomotive_has_keys_which_no_other_cab_loses() {
        use crate::layout::KeyLayout;
        let steam = |command: &C| command.name().starts_with("steam");
        for layout in KeyLayout::ALL {
            let map = layout.keys(Context::Driving);
            let with_keys: Vec<C> = C::ALL.iter().copied().filter(steam).collect();
            let with_keys = with_keys
                .iter()
                .filter(|command| !map.chords(**command).is_empty());
            assert_eq!(with_keys.count(), 8, "{layout:?}");
            for (command, chord) in MORE_COMMANDS {
                assert_eq!(map.holders(*chord), [(*command).into()], "{layout:?} {chord}");
                assert_eq!(map.resolve(chord.key, chord.modifiers), Some((*command).into()));
            }
        }
        assert!(
            MORE_COMMANDS
                .iter()
                .all(|(_, chord)| MASZYNA_KEYS.iter().all(|(_, own)| own != chord))
        );
    }

    #[test]
    fn the_letters_change_their_meaning_with_the_context() {
        let (driving, walking) = (default_keys(Context::Driving), default_keys(Context::Walking));
        let overlaps = overlaps(&driving, &walking);
        let meaning = |key: K| {
            let found = overlaps.iter().find(|o| o.chord == plain(key));
            found.map(|o| (o.driving, o.walking))
        };
        assert_eq!(
            meaning(K::W),
            Some((C::WaterPumpToggle.into(), P::WalkForward.into()))
        );
        assert_eq!(
            meaning(K::A),
            Some((C::HornLowActivate.into(), P::WalkLeft.into()))
        );
        assert_eq!(
            meaning(K::S),
            Some((C::HornHighActivate.into(), P::WalkBack.into()))
        );
        assert_eq!(
            meaning(K::D),
            Some((C::ReverserIncrease.into(), P::WalkRight.into()))
        );
        assert_eq!(meaning(K::Escape), None);
    }

    #[test]
    fn every_action_on_foot_has_a_key() {
        let map = default_keys(Context::Walking);
        for action in P::ALL {
            let action = Action::from(*action);
            if action.takes_keys() {
                assert!(!map.chords(action).is_empty(), "{}", action.name());
            }
        }
    }

    #[test]
    fn the_pads_only_hold_what_works_there() {
        for context in Context::ALL {
            assert_eq!(default_pad(context).faults(context), [], "{context:?}");
        }
    }
}
