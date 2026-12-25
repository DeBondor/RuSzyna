// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp (livetraction, enabletraction, friction, couplerphysics, crashdamage) in what can be chosen
//! The difficulty: a named set of rules, or each rule by itself. In a session they are the host's, and shown locked.

use rsz_launcher_core::settings::{Realism, Rules, Settings, realism, sections};

use crate::screens::settings::entry;
use crate::screens::{Ask, board};
use crate::text::say;
use crate::ui::canvas::{Align, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, SMALL, TEXT, Ui, palette};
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

/// The screen. `in_force` are the rules the world runs by now.
pub fn show(ui: &mut Ui, settings: &Settings, in_force: Option<&RulesFacts>) -> Option<Ask> {
    ui.dim(0.35);
    let title = ui.tr("difficulty.title");
    let (mut room, leaves) = board(ui, 860.0, 660.0, &title);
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
    let gap = ui.px(8.0);
    let mut row = room.cut_top(ui.px(ROW));
    let wide = (row.width() - gap * (SETS.len() as f32 - 1.0)) / SETS.len() as f32;
    for (set, key, _) in SETS {
        let place = row.cut_left(wide);
        row.cut_left(gap);
        let text = ui.tr(key);
        let look = if set == now { Look::Chosen } else { Look::Plain };
        if ui.button(Id::of(key), place, &text, look) && !locked && set != now && set != Realism::Own {
            asked = Some(Ask::Realism(set));
        }
    }
    room.cut_top(ui.px(10.0));
    if let Some((_, _, help)) = SETS.iter().find(|(set, ..)| *set == now) {
        let text = ui.tr(help);
        ui.paragraph(&mut room, &text, TEXT, palette::FAINT);
    }
    room.cut_top(ui.px(8.0));
    if let Some(key) = note(settings, in_force) {
        let text = ui.tr(key);
        let code = if key == "difficulty.at_once" {
            palette::FAINT
        } else {
            palette::CAUTION
        };
        ui.paragraph(&mut room, &text, TEXT, code);
        room.cut_top(ui.px(8.0));
        if key == "difficulty.other_drive" {
            let mut row = room.cut_top(ui.px(ROW));
            room.cut_top(ui.px(8.0));
            let text = ui.tr("difficulty.use_now");
            let place = row.cut_left(ui.px(200.0));
            if ui.button(Id::of("difficulty.use_now"), place, &text, Look::Main) {
                asked = Some(Ask::UseRules);
            }
        }
    }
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
        let small = ui.px(SMALL);
        let line = room.cut_top(small * 1.6);
        let text = ui.say(&say("difficulty.saved")).to_owned();
        ui.canvas.text_in(
            line,
            small,
            Weight::Regular,
            colour(palette::FAINT, 0.9),
            Align::Left,
            &text,
        );
    });
    asked.or(leaves.then_some(Ask::Back))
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
        ui.begin(size, UiInput::default(), 0.0);
        show(&mut ui, &settings, Some(&rules));
        ui.end();
        ui.focus(id);
        let input = UiInput {
            keys: vec![key],
            ..UiInput::default()
        };
        ui.begin(size, input, 0.0);
        show(&mut ui, &settings, Some(&rules))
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
