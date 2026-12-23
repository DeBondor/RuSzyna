// SPDX-License-Identifier: MPL-2.0
//! Tests of changing a settings file.

use super::*;
use crate::action::PlayerAction as P;
use crate::bindings::OnConflict;
use crate::command::Command as C;
use crate::desk::PinBinding;
use crate::gamepad::PadConfig;
use crate::key::Key;
use crate::layout::KeyLayout;
use proptest::prelude::*;

const FILE: &str = "# my settings\n\n\
    [common.keys] # everywhere\nmap = \"f9\"   # like in another game\n\n\
    [driving.keys]\n# the big one\nalerteracknowledge = [\n  \"space\", # thumb\n  \"b\", # left hand\n]\nbatterytoggle = 'ctrl+j' # hidden\n\n\
    [mouse]\nsensitivity = 2 # fast\n\n\
    [desk] # home made\nenabled = false\nport = \"COM3\" # the blue cable\n";

fn read(text: &str) -> InputConfig {
    let (config, warnings) = InputConfig::from_toml(text);
    assert!(warnings.iter().all(|w| w.line.is_none()), "{text}\n{warnings:?}");
    config
}

fn update(change: impl FnOnce(&mut InputConfig)) -> String {
    let mut config = read(FILE);
    change(&mut config);
    let text = config.update_toml(FILE).unwrap();
    assert_eq!(read(&text), config, "{text}");
    text
}

/// The lines gone and the lines new.
fn difference(text: &str) -> (Vec<&str>, Vec<&str>) {
    let missing = |a: &'static str, b: &str| -> Vec<&'static str> {
        let b: Vec<String> = b.lines().map(str::to_owned).collect();
        a.lines().filter(|line| !b.iter().any(|l| l == line)).collect()
    };
    let gone = missing(FILE, text);
    let new = text
        .lines()
        .filter(|line| !FILE.lines().any(|l| l == *line))
        .collect();
    (gone, new)
}

#[test]
fn nothing_changed_changes_nothing() {
    assert_eq!(update(|_| ()), FILE);
}

#[test]
fn a_key_changes_on_its_line() {
    let text = update(|config| {
        let keys = config.keys_mut(Context::Driving);
        keys.set(C::BatteryToggle, &[Chord::plain(Key::F6)]).unwrap();
    });
    let line = "batterytoggle = \"f6\" # hidden";
    assert_eq!(
        difference(&text),
        (vec!["batterytoggle = 'ctrl+j' # hidden"], vec![line])
    );
}

#[test]
fn a_list_keeps_the_comments_between_its_keys() {
    let text = update(|config| {
        let keys = config.keys_mut(Context::Driving);
        keys.add(C::AlerterAcknowledge, Chord::plain(Key::F6), OnConflict::Take)
            .unwrap();
    });
    for comment in ["# thumb", "# left hand", "# the big one"] {
        assert!(text.contains(comment), "{text}");
    }
}

#[test]
fn a_key_for_one_context_leaves_the_common_one() {
    let text = update(|config| {
        config
            .keys_mut(Context::Walking)
            .set(P::Map, &[Chord::plain(Key::M)])
            .unwrap();
    });
    assert_eq!(difference(&text), (vec![], vec!["[walking.keys]", "map = \"m\""]));
}

#[test]
fn a_shared_key_is_written_for_both() {
    update(|config| {
        let keys = config.keys_mut(Context::Driving);
        // d is the reverser's by default, which must go on having it
        keys.set(C::BatteryToggle, &[Chord::plain(Key::D)]).unwrap();
    });
}

#[test]
fn other_settings_change_on_their_lines() {
    let text = update(|config| {
        config.mouse.sensitivity = 0.5;
        config.desk.enabled = true;
        config
            .desk
            .pins
            .push((7, PinBinding::Impulse(C::AlerterAcknowledge)));
        config.motion.address = "10.0.0.2".into();
        config.pads.push(PadConfig::default());
    });
    for line in [
        "sensitivity = 0.5 # fast",
        "enabled = true",
        "port = \"COM3\" # the blue cable",
        "[desk] # home made",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} is not in\n{text}");
    }
    // back to what is usual, the entry and its comment stay
    let text = update(|config| config.mouse.sensitivity = 1.0);
    assert_eq!(difference(&text).1, ["sensitivity = 1.0 # fast"]);
}

#[test]
fn another_layout_keeps_what_the_player_wrote() {
    let text = update(|config| {
        let alerter = config
            .keys(Context::Driving)
            .chords(C::AlerterAcknowledge)
            .to_vec();
        config.set_layout(KeyLayout::Laptop);
        config
            .keys_mut(Context::Driving)
            .set(C::AlerterAcknowledge, &alerter)
            .unwrap();
    });
    assert!(
        text.contains("layout = \"laptop\"") && text.contains("# left hand"),
        "{text}"
    );
    let layout = text.find("layout").unwrap();
    assert!(layout < text.find('[').unwrap(), "{text}");
}

#[test]
fn a_broken_file_is_left_alone() {
    let config = InputConfig::default();
    let result = config.update_toml("[mouse]\nsensitivity = = 1");
    assert!(matches!(result, Err(UpdateError::Broken(_))), "{result:?}");
    let mut config = InputConfig::default();
    config.keys_mut(Context::Driving).set(P::Map, &[]).unwrap();
    assert_eq!(config.update_toml("driving = 5"), Err(UpdateError::InTheWay));
    assert_eq!(config.update_toml("").unwrap(), "[driving.keys]\nmap = []\n");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn any_change_is_written(
        changes in proptest::collection::vec((any::<prop::sample::Index>(), any::<prop::sample::Index>(), 0..3u8), 0..12),
        laptop in any::<bool>(),
        sensitivity in 0.1..3.0f64,
        dotted in any::<bool>(),
    ) {
        let file = if dotted { "driving.keys.map = 'f8' # dotted\nmouse.invert_y = true" } else { FILE };
        let (mut config, _) = InputConfig::from_toml(file);
        if laptop {
            config.set_layout(KeyLayout::Laptop);
        }
        config.mouse.sensitivity = sensitivity;
        let actions: Vec<_> = Action::all().collect();
        for (action, key, count) in changes {
            let key = *key.get(Key::ALL);
            let chords = [Chord::plain(key), Chord::ctrl(key)];
            for context in Context::ALL {
                // some of them don't work there, which is no matter
                let _set = config.keys_mut(context).set(*action.get(&actions), &chords[..usize::from(count)]);
            }
        }
        let text = config.update_toml(file).unwrap();
        prop_assert_eq!(InputConfig::from_toml(&text).0, config, "{}", text);
        let comments: Vec<_> = if dotted { vec!["# dotted"] } else { vec!["# my settings", "# hidden", "# fast", "# the blue cable"] };
        for comment in comments {
            prop_assert!(text.contains(comment), "{}", text);
        }
    }

    #[test]
    fn any_file_is_taken(text in "\\PC{0,80}") {
        let mut config = InputConfig::default();
        config.keys_mut(Context::Driving).set(P::Map, &[]).unwrap();
        if let Ok(text) = config.update_toml(&text) {
            prop_assert_eq!(InputConfig::from_toml(&text).0, config);
        }
    }
}
