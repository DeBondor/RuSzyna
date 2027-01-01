// SPDX-License-Identifier: MPL-2.0
//! Tests of all devices together.

use super::*;
use crate::command::Command as C;
use crate::desk::{DeskPort, PinBinding};
use crate::gamepad::{PadAxis, PadButton};
use Phase::{Press, Release, Repeat};
use PlayerAction as P;
use proptest::prelude::*;
use std::io;

const TICK: Tick = Tick {
    dt: 0.02,
    real_dt: 0.02,
};

fn input(context: Context) -> Input {
    let mut input = Input::new(InputConfig::default());
    input.set_window_height(1000.0);
    input.set_context(context);
    input
}

fn poll(input: &mut Input) -> Vec<InputEvent> {
    input.poll(TICK, &[], &CabState::default(), None)
}

fn event(action: impl Into<Action>, phase: Phase) -> InputEvent {
    InputEvent::new(action, phase)
}

#[test]
fn the_same_key_means_two_things() {
    let mut input = input(Context::Driving);
    assert!(input.key(Key::D, true));
    assert_eq!(poll(&mut input), [event(C::ReverserIncrease, Press)]);
    input.set_context(Context::Walking);
    assert_eq!(poll(&mut input), [event(C::ReverserIncrease, Release)]);
    // it was pressed before the player stood up
    assert!(!input.key(Key::D, false));
    assert_eq!(poll(&mut input), []);
    input.key(Key::D, true);
    assert_eq!(poll(&mut input), [InputEvent::value(P::Walk, [1.0, 0.0])]);
    input.key(Key::D, false);
    assert_eq!(poll(&mut input), [InputEvent::value(P::Walk, [0.0, 0.0])]);
}

#[test]
fn writing_in_the_chat_does_not_drive() {
    let mut input = input(Context::Driving);
    input.key(Key::A, true);
    input.set_suspended(true);
    let events = poll(&mut input);
    assert_eq!(events.last(), Some(&event(C::HornLowActivate, Release)));
    for key in [Key::A, Key::S, Key::LeftShift, Key::MouseLeft] {
        assert!(!input.key(key, true));
    }
    input.scroll(1.0);
    input.mouse_moved(5.0, 5.0);
    assert_eq!(poll(&mut input), []);
    input.set_suspended(false);
    // shift is still down
    input.key(Key::Z, true);
    let shifted = input
        .config()
        .keys(Context::Driving)
        .resolve(Key::Z, crate::Chord::shift(Key::Z).modifiers);
    assert_eq!(poll(&mut input).first().map(|e| e.action), shifted);
}

#[test]
fn losing_the_focus_ends_everything() {
    let mut input = input(Context::Walking);
    for key in [Key::W, Key::LeftShift, Key::V] {
        input.key(key, true);
    }
    poll(&mut input);
    input.focus_lost();
    let events = poll(&mut input);
    let expected = [
        event(P::Run, Release),
        event(P::PushToTalk, Release),
        InputEvent::value(P::Walk, [0.0; 2]),
    ];
    assert_eq!(events, expected);
    assert_eq!(input.keyboard.modifiers(), Modifiers::NONE);
}

#[test]
fn the_mouse_looks_or_clicks() {
    let mut input = input(Context::Walking);
    assert!(input.is_cursor_grabbed());
    input.mouse_moved(3.0, 4.0);
    input.key(Key::MouseLeft, true);
    input.key(Key::MouseLeft, false);
    let looked = InputEvent::value(P::Look, [3.0, 4.0]);
    assert_eq!(
        poll(&mut input),
        [looked, event(P::Use, Press), event(P::Use, Release)]
    );

    input.set_context(Context::Driving);
    assert!(!input.is_cursor_grabbed());
    input.mouse_moved(3.0, 4.0);
    assert_eq!(poll(&mut input), []);
    input.key(Key::LeftAlt, true);
    input.key(Key::LeftAlt, false);
    assert!(input.is_cursor_grabbed());
    input.mouse_moved(3.0, 4.0);
    let events = poll(&mut input);
    assert_eq!(events.last(), Some(&InputEvent::value(C::ViewTurn, [3.0, 4.0])));
}

#[test]
fn a_click_asks_for_the_control_and_holds_it() {
    let mut input = input(Context::Driving);
    let cab = CabState::default();
    input.key(Key::MouseLeft, true);
    let request = input.take_pick_request().unwrap();
    input.picked(request, Some("sand_bt:"), &cab);
    assert_eq!(input.active_control(), Some(C::SandboxActivate.into()));
    assert_eq!(poll(&mut input), [event(C::SandboxActivate, Press)]);
    let repeats = (0..30)
        .flat_map(|_| poll(&mut input))
        .filter(|e| e.phase == Repeat)
        .count();
    assert!((3..=6).contains(&repeats), "{repeats}");
    input.key(Key::MouseLeft, false);
    assert_eq!(poll(&mut input), [event(C::SandboxActivate, Release)]);
    // a click too short for the search
    input.key(Key::MouseLeft, true);
    let request = input.take_pick_request().unwrap();
    input.key(Key::MouseLeft, false);
    input.picked(request, Some("sand_bt:"), &cab);
    assert_eq!(
        poll(&mut input),
        [
            event(C::SandboxActivate, Press),
            event(C::SandboxActivate, Release)
        ]
    );
}

#[test]
fn a_click_beside_the_controls_is_for_the_scenery() {
    let cab = CabState::default();
    for shift in [false, true] {
        let mut input = input(Context::Driving);
        input.key(Key::LeftShift, shift);
        input.key(Key::MouseLeft, true);
        let request = input
            .take_pick_request()
            .expect("the game is asked what is there");
        input.key(Key::MouseLeft, false);
        input.picked(request, None, &cab);
        let press = InputEvent::value(P::Use, [f64::from(u8::from(shift)), 1.0]);
        assert_eq!(poll(&mut input), [press, event(P::Use, Release)]);
        // the same answer once more is none
        input.picked(request, None, &cab);
        assert_eq!(poll(&mut input), []);
    }
    // the right button turns the view
    let mut input = input(Context::Driving);
    input.key(Key::MouseRight, true);
    let request = input
        .take_pick_request()
        .expect("the game is asked what is there");
    input.picked(request, None, &cab);
    let events = poll(&mut input);
    assert!(
        events.iter().all(|event| event.action != P::Use.into()),
        "{events:?}"
    );
}

#[test]
fn without_the_cursor_a_click_is_for_the_middle_of_the_picture() {
    let mut input = input(Context::Driving);
    let cab = CabState::default();
    input.show_cursor(false);
    input.key(Key::MouseLeft, true);
    let request = input
        .take_pick_request()
        .expect("the game is asked what is there");
    input.picked(request, Some("sand_bt:"), &cab);
    assert_eq!(poll(&mut input), [event(C::SandboxActivate, Press)]);
    // the view turns while a button is held, and it is let go wherever one looks by then
    input.mouse_moved(3.0, 4.0);
    let turned = InputEvent::value(C::ViewTurn, [3.0, 4.0]);
    assert!(!input.is_control_held());
    assert!(poll(&mut input).contains(&turned));
    input.key(Key::MouseLeft, false);
    assert_eq!(poll(&mut input).last(), Some(&event(C::SandboxActivate, Release)));

    // a lever follows the mouse, and the view stands still
    input.set_window_height(800.0);
    input.key(Key::MouseLeft, true);
    let request = input.take_pick_request().expect("a new one");
    input.picked(request, Some("localbrake:"), &cab);
    assert!(input.is_control_held());
    input.mouse_moved(0.0, 40.0);
    input.mouse_moved(0.0, -80.0);
    let events = poll(&mut input);
    let is_lever = |event: &InputEvent| event.command() == Some(C::IndependentBrakeSet);
    assert!(events.iter().any(is_lever), "{events:?}");
    assert!(events.iter().all(is_lever), "{events:?}");
    input.key(Key::MouseLeft, false);
    assert!(!input.is_control_held());
    input.mouse_moved(3.0, 4.0);
    assert!(poll(&mut input).contains(&turned));
    assert!(input.scroll_on(1.0, "battery_sw:", &cab));
}

#[test]
fn a_mouse_button_with_a_job_of_its_own_keeps_it_without_the_cursor() {
    let mut config = InputConfig::default();
    let chord = "mouse_left".parse().expect("a key");
    config
        .keys_mut(Context::Driving)
        .add(C::HornLowActivate, chord, crate::OnConflict::Refuse)
        .expect("it is free");
    let mut input = Input::new(config);
    input.show_cursor(false);
    input.key(Key::MouseLeft, true);
    assert_eq!(input.take_pick_request(), None);
    assert_eq!(poll(&mut input), [event(C::HornLowActivate, Press)]);
    input.key(Key::MouseLeft, false);
    // with the cursor it is for what is under it
    input.show_cursor(true);
    input.key(Key::MouseLeft, true);
    assert!(input.take_pick_request().is_some());
}

#[test]
fn own_commands_for_a_control_go_first() {
    let mut config = InputConfig::default();
    config
        .cab_controls
        .insert("sand_bt".into(), [Some(C::RadioToggle), None]);
    let mut input = Input::new(config);
    input.key(Key::MouseLeft, true);
    let request = input.take_pick_request().unwrap();
    input.picked(request, Some("sand_bt:"), &CabState::default());
    assert_eq!(poll(&mut input), [event(C::RadioToggle, Press)]);
}

#[test]
fn the_wheel_drives() {
    let mut input = input(Context::Driving);
    input.scroll(1.0);
    input.scroll(-0.5);
    input.scroll(-0.5);
    let expected = [
        event(C::MasterControllerIncrease, Press),
        event(C::MasterControllerDecrease, Press),
    ];
    assert_eq!(poll(&mut input), expected);
}

#[test]
fn a_pad_pulled_out_lets_go() {
    let mut input = input(Context::Walking);
    let state = PadState {
        id: 7,
        name: "Test".into(),
        buttons: [PadButton::LEFT_THUMB].into(),
        axes: [(PadAxis::LEFT_X, 1.0)].into(),
    };
    let cab = CabState::default();
    let events = input.poll(TICK, &[state], &cab, None);
    assert_eq!(
        events,
        [event(P::Run, Press), InputEvent::value(P::Walk, [1.0, 0.0])]
    );
    assert_eq!(
        poll(&mut input),
        [event(P::Run, Release), InputEvent::value(P::Walk, [0.0, 0.0])]
    );
}

#[test]
fn a_pad_button_held_through_a_menu_is_no_new_press() {
    let mut input = input(Context::Driving);
    let pads = [PadState {
        buttons: [PadButton::SOUTH].into(),
        ..PadState::default()
    }];
    let cab = CabState::default();
    input.set_suspended(true);
    assert_eq!(input.poll(TICK, &pads, &cab, None), []);
    input.set_suspended(false);
    assert_eq!(input.poll(TICK, &pads, &cab, None), []);
}

#[test]
fn a_direction_on_a_pad_button_walks() {
    let mut config = InputConfig::default();
    let mut pad = PadConfig::default();
    pad.walking.buttons.insert(
        PadButton::DPAD_UP,
        crate::ButtonBinding::Action(P::WalkForward.into()),
    );
    config.pads.push(pad);
    let mut input = Input::new(config);
    input.set_context(Context::Walking);
    let pads = [PadState {
        buttons: [PadButton::DPAD_UP].into(),
        ..PadState::default()
    }];
    let events = input.poll(TICK, &pads, &CabState::default(), None);
    assert_eq!(events, [InputEvent::value(P::Walk, [0.0, 1.0])]);
}

/// A desk which holds down one button.
struct OneButton;

impl DeskPorts for OneButton {
    fn open(&mut self, _: &str, _: u32) -> io::Result<Box<dyn DeskPort>> {
        Ok(Box::new(OneButton))
    }
}

impl DeskPort for OneButton {
    fn read(&mut self) -> io::Result<Vec<u8>> {
        let mut frame = vec![0xEF; 4];
        frame.push(1);
        frame.resize(20, 0);
        Ok(frame)
    }
    fn write(&mut self, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    fn is_idle(&self) -> bool {
        true
    }
}

#[test]
fn a_desk_works_only_at_the_controls() {
    let mut config = InputConfig::default();
    config.desk.enabled = true;
    config.desk.pins = vec![(0, PinBinding::Impulse(C::HornLowActivate))];
    let mut input = Input::new(config);
    input.connect_desk(Box::new(OneButton));
    let state = DeskState::default();
    let horn = |input: &mut Input| {
        let events = input.poll(TICK, &[], &CabState::default(), Some(&state));
        let horn = events.iter().filter(|e| e.action == C::HornLowActivate.into());
        horn.map(|e| e.phase).collect::<Vec<_>>()
    };
    input.set_context(Context::Walking);
    assert_eq!(horn(&mut input), []);
    assert!(input.is_desk_connected());
    assert!(matches!(
        input.take_desk_notice(),
        Some(DeskNotice::Connected { .. })
    ));
    input.set_context(Context::Driving);
    assert_eq!(horn(&mut input), [Press]);
    assert_eq!(horn(&mut input), []);
    input.set_context(Context::Walking);
    assert_eq!(horn(&mut input), [Release]);
}

#[derive(Clone, Debug)]
enum Step {
    Key(Key, bool),
    Move(f64, f64),
    Scroll(f64),
    Picked(&'static str),
    Pad(u8, f64),
    Context(bool),
    Suspend(bool),
    FocusLost,
    Poll,
}

fn steps() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => (proptest::sample::select(Key::ALL), any::<bool>()).prop_map(|(k, p)| Step::Key(k, p)),
        3 => (proptest::sample::select(&[Key::MouseLeft, Key::MouseRight][..]), any::<bool>()).prop_map(|(k, p)| Step::Key(k, p)),
        2 => (any::<f64>(), any::<f64>()).prop_map(|(x, y)| Step::Move(x, y)),
        1 => any::<f64>().prop_map(Step::Scroll),
        3 => proptest::sample::select(crate::cab_control_names().collect::<Vec<_>>()).prop_map(Step::Picked),
        3 => (0u8..16, -1.0..=1.0f64).prop_map(|(b, a)| Step::Pad(b, a)),
        1 => any::<bool>().prop_map(Step::Context),
        1 => any::<bool>().prop_map(Step::Suspend),
        1 => Just(Step::FocusLost),
        4 => Just(Step::Poll),
    ]
}

proptest! {
    /// Whatever happens, no action is released which wasn't pressed, none is pressed twice by a held control, and in the end
    /// none stays.
    #[test]
    fn nothing_stays_pressed(steps in proptest::collection::vec(steps(), 0..120)) {
        let mut input = input(Context::Driving);
        let cab = CabState { master_positions: 10, ..CabState::default() };
        let mut pads = [PadState::default()];
        let mut events = Vec::new();
        for step in steps {
            match step {
                Step::Key(key, pressed) => { input.key(key, pressed); }
                Step::Move(x, y) => input.mouse_moved(x, y),
                Step::Scroll(notches) => input.scroll(notches),
                Step::Picked(label) => if let Some(request) = input.take_pick_request() {
                    input.picked(request, Some(label), &cab);
                },
                Step::Pad(number, value) => {
                    if !pads[0].buttons.remove(&PadButton(number)) {
                        pads[0].buttons.insert(PadButton(number));
                    }
                    pads[0].axes.insert(PadAxis(number % 6), value);
                }
                Step::Context(walk) => input.set_context(if walk { Context::Walking } else { Context::Driving }),
                Step::Suspend(suspended) => input.set_suspended(suspended),
                Step::FocusLost => input.focus_lost(),
                Step::Poll => events.extend(input.poll(TICK, &pads, &cab, None)),
            }
        }
        input.focus_lost();
        events.extend(input.poll(TICK, &[], &cab, None));
        let mut held: BTreeMap<Action, i32> = BTreeMap::new();
        let mut moving: BTreeMap<Action, [f64; 2]> = BTreeMap::new();
        for event in events {
            if matches!(event.action.response(), crate::Response::Value) {
                prop_assert!(event.value.iter().all(|v| !v.is_nan()), "{event:?}");
                if event.phase == Press { moving.insert(event.action, event.value); }
                continue;
            }
            let count = held.entry(event.action).or_default();
            match event.phase {
                Press => *count += 1,
                Repeat => prop_assert!(*count > 0, "{event:?}"),
                Release => {
                    prop_assert!(*count > 0, "{event:?}");
                    // presses of the wheel have no release of their own
                    *count -= 1;
                }
            }
        }
        for action in [Action::from(P::Walk), C::MoveHorizontal.into()] {
            prop_assert_eq!(moving.get(&action).copied().unwrap_or_default(), [0.0; 2]);
        }
        for (action, count) in held {
            let by_wheel = matches!(
                action,
                Action::Command(C::MasterControllerIncrease | C::MasterControllerDecrease | C::MasterControllerIncreaseFast | C::MasterControllerDecreaseFast)
                    | Action::Player(P::ZoomIn | P::ZoomOut)
            );
            prop_assert!(count == 0 || by_wheel, "{action:?} {count}");
        }
    }
}

#[test]
fn the_wheel_works_the_control_under_the_pointer() {
    let mut input = Input::new(InputConfig::default());
    let cab = CabState::default();
    let tick = Tick::default();
    assert!(input.scroll_on(1.0, "battery_sw:", &cab));
    assert!(input.scroll_on(-1.0, "mainctrl:", &cab));
    let events = input.poll(tick, &[], &cab, None);
    let done: Vec<_> = events.iter().map(|e| (e.command().unwrap(), e.phase)).collect();
    assert_eq!(
        done,
        [
            (Command::BatteryEnable, Phase::Press),
            (Command::BatteryEnable, Phase::Release),
            (Command::MasterControllerDecrease, Phase::Press),
        ]
    );
    // beside a control, with Ctrl, on foot or when the player doesn't want it, the wheel is what it was
    assert!(!input.scroll_on(1.0, "ashtray:", &cab));
    input.key(Key::LeftCtrl, true);
    assert!(!input.scroll_on(1.0, "battery_sw:", &cab));
    input.key(Key::LeftCtrl, false);
    input.set_context(Context::Walking);
    assert!(!input.scroll_on(1.0, "battery_sw:", &cab));
    let mut config = InputConfig::default();
    config.mouse.wheel_on_controls = false;
    let mut input = Input::new(config);
    assert!(!input.scroll_on(1.0, "battery_sw:", &cab));
}
