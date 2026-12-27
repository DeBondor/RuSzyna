// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp (livetraction, enabletraction, friction, couplerphysics, crashdamage) in what can be chosen
//! The difficulty: a named set of rules, or each rule by itself. In a session they are the host's, and shown locked.

use rsz_launcher_core::settings::{Realism, Rules, Settings, realism, sections};

use crate::screens::Ask;
use crate::screens::settings::entry;
use crate::text::say;
use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{Id, Role, Ui, palette};
use crate::world::running::facts::rules::RulesFacts;

/// The sets with the keys of their names and explanations.
const SETS: [(Realism, &str, &str); 4] = [
    (Realism::Easy, "difficulty.easy", "difficulty.easy_help"),
    (Realism::Usual, "difficulty.usual", "difficulty.usual_help"),
    (Realism::Full, "difficulty.full", "difficulty.full_help"),
    (Realism::Own, "difficulty.own", "difficulty.own_help"),
];

/// The key of what there is to say of the rules in force.
fn note(settings: &Settings, in_force: Option<&RulesFacts>) -> Option<&'static str> {
    let in_force = in_force?;
    if in_force.locked {
        Some("difficulty.locked")
    } else if in_force.chosen != settings.realism {
        Some("difficulty.other_drive")
    } else {
        Some("difficulty.at_once")
    }
}

/// The part of the settings. `in_force` are the rules the world runs by now.
pub fn show(ui: &mut Ui, room: Rect, settings: &Settings, in_force: Option<&RulesFacts>) -> Option<Ask> {
    let mut room = room;
    let mut asked = None;
    let locked = in_force.is_some_and(|rules| rules.locked);
    // what the host has chosen is shown in the place of one's own choice
    let rules: &Rules = match in_force {
        Some(rules) if rules.locked => &rules.chosen,
        _ => &settings.realism,
    };
    let shown = Settings {
        realism: rules.clone(),
        ..settings.clone()
    };
    let now = realism(&shown);
    let names = SETS.map(|(_, key, _)| ui.tr(key));
    let sets: Vec<(Id, &str)> = SETS
        .iter()
        .zip(&names)
        .map(|((_, key, _), name)| (Id::of(key), name.as_str()))
        .collect();
    let chosen = SETS.iter().position(|(set, ..)| *set == now).unwrap_or(0);
    if let Some(number) = ui.tabs(&mut room, Id::of("difficulty sets"), &sets, chosen)
        && let Some((set, ..)) = SETS.get(number)
        && !locked
        && *set != now
        && *set != Realism::Own
    {
        asked = Some(Ask::Realism(*set));
    }
    room.cut_top(ui.px(12.0));
    if let Some((_, _, help)) = SETS.iter().find(|(set, ..)| *set == now) {
        let text = ui.tr(help);
        ui.words(&mut room, Role::TEXT, palette::INK, &text);
    }
    if let Some(key) = note(settings, in_force) {
        room.cut_top(ui.px(6.0));
        let text = ui.tr(key);
        let code = if key == "difficulty.at_once" {
            palette::SOFT
        } else {
            palette::CAUTION
        };
        ui.words(&mut room, Role::TEXT, code, &text);
        if key == "difficulty.other_drive" {
            room.cut_top(ui.px(10.0));
            let text = ui.tr("difficulty.use_now");
            let all = [(Id::of("difficulty.use_now"), text.as_str(), Look::Main)];
            if ui.buttons(&mut room, &all).is_some() {
                asked = Some(Ask::UseRules);
            }
        }
    }
    room.cut_top(ui.px(18.0));
    // the rows are wider than their words, which begin where those over them do
    room.min.x -= ui.px(12.0);
    let all = sections(&shown);
    let own = all.iter().find(|section| section.id == "realism");
    ui.scroll(Id::of("realism"), room, |ui, room| {
        for setting in own.iter().flat_map(|section| &section.settings) {
            entry(ui, room, setting, locked, &mut asked);
        }
        // the hints are a matter of difficulty too, but everybody has their own
        let hints = all
            .iter()
            .flat_map(|section| &section.settings)
            .find(|setting| setting.id == "interface.hints");
        if let Some(hints) = hints {
            entry(ui, room, hints, false, &mut asked);
        }
        let text = ui.say(&say("difficulty.saved")).to_owned();
        room.cut_left(ui.px(12.0));
        ui.words(room, Role::NOTE, palette::SOFT, &text);
    });
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::glam::Vec2;

    fn press(id: Id, key: NavKey, locked: bool) -> Option<Ask> {
        let settings = Settings::default();
        let rules = RulesFacts {
            locked,
            ..RulesFacts::default()
        };
        let mut ui = Ui::default();
        let size = Vec2::new(1920.0, 1080.0);
        let room = Rect::new(28.0, 28.0, 500.0, 1000.0);
        ui.begin(size, UiInput::default(), 0.0);
        show(&mut ui, room, &settings, Some(&rules));
        ui.end();
        ui.focus(id);
        let input = UiInput {
            keys: vec![key],
            ..UiInput::default()
        };
        ui.begin(size, input, 0.0);
        show(&mut ui, room, &settings, Some(&rules))
    }

    #[test]
    fn a_set_or_a_single_rule_is_chosen_and_the_host_locks_both() {
        let easy = Id::of("difficulty.easy");
        assert_eq!(
            press(easy, NavKey::Enter, false),
            Some(Ask::Realism(Realism::Easy))
        );
        assert_eq!(press(easy, NavKey::Enter, true), None);
        let couplers = Id::of("realism.couplers_break");
        assert_eq!(
            press(couplers, NavKey::Enter, false),
            Some(Ask::Set("realism.couplers_break".into(), true.into()))
        );
        assert_eq!(press(couplers, NavKey::Enter, true), None);
        let friction = Id::of("realism.friction");
        assert_eq!(press(friction, NavKey::Left, true), None);
        assert!(press(friction, NavKey::Left, false).is_some());
    }

    #[test]
    fn it_says_what_a_choice_does_to_this_drive() {
        let mut settings = Settings::default();
        let rules = RulesFacts::default();
        assert_eq!(note(&settings, Some(&rules)), Some("difficulty.at_once"));
        settings.realism.wire_power = false;
        assert_eq!(note(&settings, Some(&rules)), Some("difficulty.other_drive"));
        assert_eq!(note(&settings, None), None);
        let locked = RulesFacts {
            locked: true,
            ..rules
        };
        assert_eq!(note(&settings, Some(&locked)), Some("difficulty.locked"));
    }
}
