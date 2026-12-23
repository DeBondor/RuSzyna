// SPDX-License-Identifier: MPL-2.0

use std::collections::BTreeSet;

use super::*;

#[test]
fn everything_has_a_name_and_a_sentence_in_both_languages() {
    let (polish, english) = (all_texts(Language::Polish), all_texts(Language::English));
    assert_eq!(polish.len(), english.len());
    let mut keys = BTreeSet::new();
    for ((key, text), (_, other)) in polish.iter().zip(&english) {
        assert!(keys.insert(key.clone()), "{key} is there twice");
        for text in [text, other] {
            assert!(
                !text.name.is_empty() && !text.name.ends_with('.'),
                "{key}: {}",
                text.name
            );
            assert!(text.description.ends_with('.'), "{key}: {}", text.description);
            // a name for a label on the screen
            assert!(text.name.chars().count() <= 60, "{key}: {}", text.name);
        }
        assert_ne!(text.description, other.description, "{key} isn't translated");
    }
}

#[test]
fn keys_are_words_for_a_file_of_translations() {
    assert_eq!(control_key(Control::MainCtrl), "cab.control.mainctrl");
    assert_eq!(lamp_key(Lamp::EdEnabled), "cab.lamp.edenabled");
    assert_eq!(
        control_name(Control::Universal(3), Language::Polish),
        "Element wyposażenia kabiny 3"
    );
    assert_eq!(
        control_name(Control::WiperSwitch(0), Language::English),
        "Wiper switch 1"
    );
}

#[test]
fn numbers_are_written_as_the_language_does() {
    let reading = Condition::Reading(4.94, Unit::Bars);
    assert_eq!(reading.text(Language::Polish), "4,9 bar");
    assert_eq!(reading.text(Language::English), "4.9 bar");
    assert_eq!(
        Condition::Reading(-0.01, Unit::Volts).text(Language::English),
        "0 V"
    );
    assert_eq!(
        Condition::Position(3, 43).text(Language::Polish),
        "pozycja 3 z 43"
    );
    assert_eq!(Condition::Braking(40).text(Language::Polish), "hamuje na 40%");
}
