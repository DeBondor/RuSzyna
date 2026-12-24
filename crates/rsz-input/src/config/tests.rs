// SPDX-License-Identifier: MPL-2.0
//! Tests of reading and writing the settings.

use super::*;
use crate::action::{Action, PlayerAction as P};
use crate::axis::{AxisSettings, Calibration, Curve, Param};
use crate::bindings::OnConflict;
use crate::command::Command as C;
use crate::desk::{MasterLever, PinBinding, Range};
use crate::gamepad::{AxisBinding, ButtonBinding, PadAxis, PadButton};
use crate::key::{Chord, Key, Modifiers};
use proptest::prelude::*;

fn read(text: &str) -> InputConfig {
    let (config, warnings) = InputConfig::from_toml(text);
    assert_eq!(warnings, [], "{text}");
    config
}

fn assert_round_trip(config: &InputConfig) {
    let text = config.to_toml();
    let (back, _) = InputConfig::from_toml(&text);
    assert_eq!(back, *config, "{text}");
}

#[test]
fn nothing_changed_is_an_empty_file() {
    assert_eq!(InputConfig::default().to_toml(), "");
    assert_eq!(read(""), InputConfig::default());
}

#[test]
fn the_example_in_the_documentation_is_right() {
    let documentation = include_str!("../config.rs");
    let example: Vec<_> = documentation
        .lines()
        .skip_while(|line| *line != "//! ```toml")
        .skip(1)
        .take_while(|line| *line != "//! ```")
        .map(|line| line.trim_start_matches("//!"))
        .collect();
    let (config, warnings) = InputConfig::from_toml(&example.join("\n"));
    // the map takes the key of nobody, and the reverser is without one on purpose
    let faults: Vec<_> = warnings.iter().filter(|w| w.line.is_some()).collect();
    assert_eq!(faults, Vec::<&Warning>::new());
    assert_eq!(
        config.keys(Context::Walking).chords(P::Map),
        [Chord::plain(Key::F10)]
    );
    assert_eq!(
        config.keys(Context::Driving).chords(P::Map),
        [Chord::plain(Key::F10)]
    );
    assert_eq!(
        config.keys(Context::Driving).chords(C::AlerterAcknowledge).len(),
        2
    );
    assert_eq!(config.keys(Context::Driving).chords(C::ReverserIncrease), []);
    assert_eq!(
        config.cab_control("horn_bt:"),
        Some([Some(C::HornLowActivate), Some(C::HornHighActivate)])
    );
    assert_eq!(config.pads[0].axes[&PadAxis::LEFT_X].curve, Curve::Power(1.5));
    assert_eq!(
        config.desk.pins,
        [(7, PinBinding::Impulse(C::AlerterAcknowledge))]
    );
    assert_round_trip(&config);
}

#[test]
fn a_key_of_the_player_is_taken_from_the_defaults() {
    let (config, warnings) = InputConfig::from_toml("driving.keys.batterytoggle = 'd'");
    let keys = config.keys(Context::Driving);
    assert_eq!(
        keys.resolve(Key::D, Modifiers::NONE),
        Some(C::BatteryToggle.into())
    );
    assert_eq!(keys.chords(C::ReverserIncrease), []);
    assert!(warnings[0].text.contains("reverserincrease"), "{warnings:?}");
    // walking is not touched
    let walking = config.keys(Context::Walking);
    assert_eq!(
        walking.resolve(Key::D, Modifiers::NONE),
        Some(P::WalkRight.into())
    );
    assert_round_trip(&config);
}

#[test]
fn a_conflict_of_the_player_is_kept() {
    let config = read("[walking.keys]\njump = 'k'\ncrouch = 'k'");
    let conflicts = config.keys(Context::Walking).conflicts();
    assert_eq!(conflicts[0].actions, [Action::from(P::Jump), P::Crouch.into()]);
    assert_round_trip(&config);
    // also with an action which has its default key
    let mut config = InputConfig::default();
    config
        .keys_mut(Context::Driving)
        .set(C::BatteryToggle, &[Chord::plain(Key::D)])
        .unwrap();
    assert_eq!(config.keys(Context::Driving).conflicts().len(), 1);
    assert_round_trip(&config);
}

#[test]
fn one_context_goes_before_both() {
    let config = read("driving.keys.map = 'f8'\ncommon.keys.map = 'f10'");
    assert_eq!(
        config.keys(Context::Driving).chords(P::Map),
        [Chord::plain(Key::F8)]
    );
    assert_eq!(
        config.keys(Context::Walking).chords(P::Map),
        [Chord::plain(Key::F10)]
    );
}

#[test]
fn faults_are_told_with_lines_and_the_rest_is_read() {
    let text = "[driving.keys]\nnonsense = 'a'\nwalk_left = 'a'\nviewturn = 'a'\nbatterytoggle = 'hyper+a'\n\
        radiotoggle = 5\n[common.keys]\nfoo = 'a'\njump = 'k'\n[mouse]\nsensitivity = 'x'\ninvert_y = true\n[weather]\n\
        [desk]\nbaud = -1\nmaster = 'up'\n[[desk.switch]]\npin = 200\nimpulse = 'hornlowactivate'\n";
    let (config, warnings) = InputConfig::from_toml(text);
    let mut lines: Vec<_> = warnings.iter().filter_map(|w| w.line).collect();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines, [2, 3, 4, 5, 6, 8, 11, 13, 15, 16, 17, 18]);
    assert!(config.mouse.invert_y);
    let default = InputConfig::default();
    assert_eq!(config.keys(Context::Driving), default.keys(Context::Driving));
    assert_eq!(
        config.keys(Context::Walking).chords(P::Jump),
        [Chord::plain(Key::K)]
    );
    assert_eq!(config.desk, default.desk);
}

#[test]
fn broken_toml_gives_the_rest() {
    let (config, warnings) = InputConfig::from_toml("[mouse]\ninvert_y = true\nsensitivity = = 2\n");
    assert!(config.mouse.invert_y);
    assert_eq!(warnings[0].line, Some(3));
    let (config, warnings) = InputConfig::from_toml(&"#".repeat(2_000_000));
    assert_eq!((config, warnings.len()), (InputConfig::default(), 1));
}

#[test]
fn a_pad_changes_the_defaults_or_starts_empty() {
    let config = read(
        "[[pad]]\ndevice = 'wheel'\ndriving.buttons.south = 'none'\ndriving.axes.left_x = 'none'\n\
        [[pad]]\ndefaults = false\nwalking.buttons.button20 = 'jump'\n",
    );
    let [wheel, any] = &config.pads[..] else { panic!() };
    assert!(!wheel.driving.buttons.contains_key(&PadButton::SOUTH));
    assert!(wheel.driving.buttons.contains_key(&PadButton::EAST));
    assert!(!wheel.driving.axes.contains_key(&PadAxis::LEFT_X));
    assert!(any.driving.buttons.is_empty());
    let jump = [(PadButton(20), ButtonBinding::Action(P::Jump.into()))];
    assert_eq!(any.walking.buttons, jump.into());
    assert_round_trip(&config);
}

#[test]
fn wrong_axes_are_refused() {
    for text in [
        "axes.left_x = { min = 1, max = -1 }",
        "axes.left_x = { dead_zone = 0.5, saturation = 0.4 }",
        "axes.left_x.points = [[0, 0], [0, 1]]",
        "axes.left_x.polynomial = [1, 2]",
        "driving.axes.left_x = { value = 'batterytoggle' }",
        "driving.axes.left_x = { positive = 'trainbrakeset' }",
        "walking.axes.left_x = { value = 'trainbrakeset' }",
        "driving.axes.left_x = {}",
        "driving.with.nothing.left_x = {}",
    ] {
        let (config, warnings) = InputConfig::from_toml(&format!("[[pad]]\n{text}"));
        assert_eq!(
            warnings.iter().find_map(|w| w.line),
            Some(2),
            "{text}: {warnings:?}"
        );
        let left_x = config.pads[0]
            .axes
            .get(&PadAxis::LEFT_X)
            .cloned()
            .unwrap_or_default();
        assert_eq!(left_x, AxisSettings::default(), "{text}");
        for context in Context::ALL {
            assert_eq!(config.pads[0].map(context).faults(context), [], "{text}");
        }
    }
}

#[test]
fn everything_survives_being_written() {
    let mut config = InputConfig {
        mouse: MouseSettings {
            sensitivity: 0.3,
            invert_y: true,
            repeat_interval: 0.1,
            wheel_on_controls: false,
        },
        ..InputConfig::default()
    };
    config
        .cab_controls
        .insert("odd label".into(), [None, Some(C::RadioToggle)]);
    let keys = config.keys_mut(Context::Driving);
    keys.add(P::Chat, Chord::ctrl_shift(Key::NumAdd), OnConflict::Take)
        .unwrap();
    keys.set(P::Map, &[]).unwrap();
    let mut pad = PadConfig {
        device: Some("Pult \"SM42\"".into()),
        ..PadConfig::default()
    };
    pad.driving.axes.entry(PadAxis(9)).or_default().insert(
        Some(PadButton(17)),
        AxisBinding::Value {
            action: C::TrainBrakeSet.into(),
            param: Param::First,
            inverted: true,
            range: Some([0.25, 1.0]),
        },
    );
    for (axis, curve) in [
        Curve::Points(vec![[0.0, 0.1], [1.0, 0.7]]),
        Curve::Polynomial([0.1, 0.2, 0.0, -0.5, 0.0, 1.0]),
    ]
    .into_iter()
    .enumerate()
    {
        let settings = AxisSettings {
            calibration: Calibration {
                min: -0.9,
                center: 0.05,
                max: 0.8,
            },
            inverted: true,
            dead_zone: 0.01,
            saturation: 0.95,
            curve,
        };
        pad.axes.insert(PadAxis(axis as u8), settings);
    }
    config.pads = vec![pad, PadConfig::default()];
    config.desk = DeskSettings {
        enabled: true,
        port: "COM7".into(),
        baud: 9600,
        interval: 0.02,
        master: MasterLever::Percent,
        second_controller: false,
        train_brake: None,
        independent_brake: Some(Range {
            min: 900.0,
            max: 50.0,
        }),
        pins: vec![
            (3, PinBinding::Change(C::RadioToggle)),
            (3, PinBinding::Impulse(C::HornLowActivate)),
            (
                127,
                PinBinding::Toggle {
                    on: None,
                    off: Some(C::BatteryDisable),
                },
            ),
        ],
        ..DeskSettings::default()
    };
    assert_round_trip(&config);
}

proptest! {
    #[test]
    fn any_text_is_taken(text in "\\PC{0,200}") {
        InputConfig::from_toml(&text);
    }

    #[test]
    fn any_values_are_taken(
        lines in proptest::collection::vec((
            prop_oneof![
                Just("[driving.keys]"), Just("[common.keys]"), Just("[[pad]]"), Just("[pad.driving.axes]"), Just("[desk]"),
                Just("[pad.axes.left_x]"), Just("[[desk.switch]]"), Just("[cab_controls]"), Just("[mouse]"), Just("[pad.walking.buttons]"),
            ],
            prop_oneof![
                Just("map"), Just("sensitivity"), Just("left_x"), Just("points"), Just("min"), Just("max"), Just("pin"),
                Just("impulse"), Just("south"), Just("horn_bt"), Just("tank"), Just("port"), Just("device"), Just("power"),
            ],
            prop_oneof![
                Just("1"), Just("-1e300"), Just("nan"), Just("'a'"), Just("'map'"), Just("[]"), Just("{}"), Just("[[0,0],[1,1]]"),
                Just("true"), Just("99999999999999999999"), Just("{ value = 'viewturn' }"), Just("['a', 'none']"), Just("0x10"),
                Just("{ max = 3 }"), Just("1979-05-27"),
            ],
        ), 0..12),
    ) {
        let text: String = lines.iter().map(|(section, key, value)| format!("{section}\n{key} = {value}\n")).collect();
        let (config, _) = InputConfig::from_toml(&text);
        let (back, _) = InputConfig::from_toml(&config.to_toml());
        prop_assert_eq!(back, config);
    }

    #[test]
    fn any_keys_survive_being_written(changes in proptest::collection::vec((any::<prop::sample::Index>(), any::<prop::sample::Index>(), any::<bool>()), 0..30)) {
        let mut config = InputConfig::default();
        let actions: Vec<_> = Action::all().collect();
        for (action, key, shift) in changes {
            let key = *key.get(Key::ALL);
            let chord = if shift { Chord::shift(key) } else { Chord::plain(key) };
            for context in Context::ALL {
                // some of them don't work there, which is no matter
                let _set = config.keys_mut(context).set(*action.get(&actions), &[chord]);
            }
        }
        assert_round_trip(&config);
    }
}

#[test]
fn a_card_the_lamps_and_other_programs_come_back() {
    let mut config = InputConfig::default();
    config.card.enabled = true;
    config.card.levers[0] = [-2.0, 8.0, 0.0, 0.0, 0.0, 0.0];
    config.card.ends[3] = 5000.0;
    config.card.outputs = [1, 0, 2, 3, 4, 5, 6];
    config.lock_lamps = crate::LockLamps::Shp;
    config.programs = crate::ProgramSettings {
        enabled: true,
        port: 5000,
    };
    config.mouse.wheel_on_controls = false;
    config.head.window_distance = 0.8;
    let (back, warnings) = InputConfig::from_toml(&config.to_toml());
    assert_eq!((back, warnings), (config.clone(), vec![]));
    let text = config.update_toml("# mine\n").unwrap();
    assert!(text.contains("# mine"), "{text}");
    assert_eq!(InputConfig::from_toml(&text).0, config);

    let wrong = "[card]\nlevers = [[1,2]]\noutputs = [0,1,2,3,4,5,7]\n[keyboard]\nlock_lamps = 'red'\n[programs]\nport = 'x'";
    let (config, warnings) = InputConfig::from_toml(wrong);
    assert_eq!(config, InputConfig::default());
    let lines: Vec<_> = warnings.iter().filter_map(|w| w.line).collect();
    assert_eq!(lines, [2, 3, 5, 7]);
}
