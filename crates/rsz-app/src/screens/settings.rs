// SPDX-License-Identifier: MPL-2.0
//! The settings. They come from `rsz-launcher-core` with their names, kinds and limits, and every change holds at once.

use rsz_launcher_core::run::effects_message;
use rsz_launcher_core::settings::{self, Section, Setting, SettingKind, Settings};
use serde_json::Value as Json;

use crate::screens::keys::bare;
use crate::screens::pages::Page;
use crate::screens::{Ask, Menu, board};
use crate::text::say_with_message;
use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, SMALL, Ui, palette};

/// What the screen remembers.
#[derive(Clone, Debug, Default)]
pub struct State {
    section: usize,
    search: String,
    advanced: bool,
}

impl State {
    /// At a section by its number, with everything there is in it.
    #[cfg(test)]
    pub(super) fn at(section: usize) -> Self {
        Self {
            section,
            advanced: true,
            ..Self::default()
        }
    }
}

/// The number as it is shown.
fn shown(setting: &Setting, value: f64, whole: bool, most: f64, polish: bool) -> String {
    let text = if most <= 1.0 && !whole {
        return format!("{:.0} %", value * 100.0);
    } else if whole {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    };
    let text = if polish { text.replace('.', ",") } else { text };
    if setting.id == "graphics.field_of_view" {
        format!("{value:.0}°")
    } else {
        text
    }
}

/// An entry with its explanation. A locked one shows its value and can't be changed.
pub fn entry(ui: &mut Ui, room: &mut Rect, setting: &Setting, locked: bool, asked: &mut Option<Ask>) {
    let before = asked.clone();
    let by_quality = ui.tr("settings.by_quality");
    row(ui, room, setting, &by_quality, asked);
    if locked {
        // it is drawn as any other, but nothing comes of what is done to it
        *asked = before;
    }
}

/// A setting in a row of its own, with its help under it.
pub(crate) fn row(
    ui: &mut Ui,
    room: &mut Rect,
    setting: &Setting,
    by_quality: &str,
    asked: &mut Option<Ask>,
) {
    let rect = room.cut_top(ui.px(ROW));
    let id = Id::of(&setting.id);
    let name = ui.say(&setting.name).to_owned();
    let polish = ui.language() == rsz_launcher_core::text::Language::Polish;
    let mut set = |value: Json| *asked = Some(Ask::Set(setting.id.clone(), value));
    match &setting.kind {
        SettingKind::Switch if !setting.by_quality => {
            let mut on = setting.value.as_bool().unwrap_or_default();
            if ui.switch(id, rect, &name, &mut on) {
                set(on.into());
            }
        }
        SettingKind::Switch => {
            let (yes, no) = (ui.tr("settings.on"), ui.tr("settings.off"));
            let mut chosen = setting.value.as_bool().map_or(0, |on| if on { 1 } else { 2 });
            if ui.choice(id, rect, &name, &mut chosen, &[by_quality, &yes, &no]) {
                set([Json::Null, true.into(), false.into()][chosen].clone());
            }
        }
        SettingKind::Choice { choices } => {
            let mut values: Vec<Json> = choices.iter().map(|choice| choice.value.clone().into()).collect();
            let mut names: Vec<String> = choices
                .iter()
                .map(|choice| ui.say(&choice.name).to_owned())
                .collect();
            if setting.by_quality {
                values.insert(0, Json::Null);
                names.insert(0, by_quality.to_owned());
            }
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let mut chosen = values
                .iter()
                .position(|value| *value == setting.value)
                .unwrap_or(0);
            if ui.choice(id, rect, &name, &mut chosen, &names) {
                set(values.swap_remove(chosen));
            }
        }
        SettingKind::Number {
            least,
            most,
            step,
            whole,
        } => {
            // one left to the quality has its slide below its least value
            let below = if setting.by_quality { least - step } else { *least };
            let own = setting.value.as_f64();
            let mut value = own.unwrap_or(below);
            let text = match own {
                Some(value) => shown(setting, value, *whole, *most, polish),
                None => by_quality.to_owned(),
            };
            if ui.slider(id, rect, &name, &mut value, (below, *most, *step), &text) {
                if setting.by_quality && value < least - step * 0.5 {
                    set(Json::Null);
                } else if *whole {
                    set((value.round() as i64).into());
                } else {
                    set(value.into());
                }
            }
        }
    }
    let help = ui.say(&setting.help).to_owned();
    let mut lines = *room;
    lines.cut_left(ui.px(10.0));
    lines.cut_right(ui.px(10.0));
    let height = ui.paragraph(&mut lines, &help, SMALL, palette::FAINT);
    room.cut_top(height + ui.px(10.0));
}

/// The entries of the pages of others which have all words of a search in their names or explanations, in either language.
fn found_in(pages: &[Section], search: &str) -> Vec<Setting> {
    let wanted = bare(search);
    let words: Vec<&str> = wanted.split_whitespace().collect();
    let fits = |setting: &&Setting| {
        let texts = [
            &setting.name.pl,
            &setting.name.en,
            &setting.help.pl,
            &setting.help.en,
        ];
        let all = bare(&texts.map(String::as_str).join(" "));
        words.iter().all(|word| all.contains(word))
    };
    let all = pages.iter().flat_map(|section| &section.settings);
    all.filter(fits).cloned().collect()
}

/// The screen. `pages` are those other parts of the game give; they come after the usual ones.
pub fn show(
    ui: &mut Ui,
    state: &mut State,
    settings: &Settings,
    pages: &[Box<dyn Page>],
    left_out: &[&'static str],
) -> Option<Ask> {
    ui.dim(0.35);
    let title = ui.tr("settings.title");
    let (mut room, leaves) = board(ui, 940.0, 660.0, &title);
    let mut asked = None;
    let others: Vec<Section> = pages.iter().map(|page| page.section()).collect();
    let mut sections = settings::sections(settings);
    sections.extend(others.iter().cloned());

    let mut top = room.cut_top(ui.px(38.0));
    let reset = top.cut_right(ui.px(170.0));
    top.cut_right(ui.px(12.0));
    let hint = ui.tr("settings.search");
    if ui.text_field(Id::of("settings.search"), top, &hint, &mut state.search, 40) {
        ui.scroll_to_top(Id::of("settings"));
    }
    let text = ui.tr("settings.reset");
    if ui.button(Id::of("settings.reset"), reset, &text, Look::Plain) {
        asked = Some(Ask::ResetSettings);
    }
    room.cut_top(ui.px(14.0));

    let mut side = room.cut_left(ui.px(200.0));
    room.cut_left(ui.px(18.0));
    let foot = side.cut_bottom(ui.px(ROW));
    side.cut_bottom(ui.px(8.0));
    let name = ui.tr("settings.advanced");
    ui.switch(Id::of("settings.advanced"), foot, &name, &mut state.advanced);
    let mut chosen = None;
    ui.scroll(Id::of("settings sections"), side, |ui, side| {
        for (number, section) in sections.iter().enumerate() {
            let rect = side.cut_top(ui.px(ROW));
            side.cut_top(ui.px(6.0));
            let look = if number == state.section && state.search.is_empty() {
                Look::Chosen
            } else {
                Look::Plain
            };
            let name = ui.say(&section.name).to_owned();
            if ui.button(Id::of(("section", &section.id)), rect, &name, look) {
                chosen = Some(number);
            }
        }
    });
    if let Some(number) = chosen {
        state.section = number;
        state.search.clear();
        ui.scroll_to_top(Id::of("settings"));
    }

    let found;
    let list: Vec<&Setting> = if state.search.trim().is_empty() {
        let section = sections.get(state.section).or(sections.first());
        let own = section.iter().flat_map(|section| &section.settings);
        own.filter(|setting| state.advanced || !setting.advanced)
            .collect()
    } else {
        found = [
            settings::search(settings, &state.search),
            found_in(&others, &state.search),
        ]
        .concat();
        found.iter().collect()
    };
    let is_realism = |setting: &&Setting| setting.id.starts_with("realism.");
    let has_rules = list.iter().any(is_realism)
        || state.search.trim().is_empty()
            && sections
                .get(state.section)
                .is_some_and(|section| section.id == "realism");
    ui.scroll(Id::of("settings"), room, |ui, room| {
        if !left_out.is_empty() {
            let names = effects_message(left_out);
            let note = say_with_message("guard.left_out", "names", &names);
            let text = ui.say(&note).to_owned();
            ui.paragraph(room, &text, SMALL, palette::CAUTION);
            room.cut_top(ui.px(6.0));
            let rect = room.cut_top(ui.px(ROW));
            let retry = ui.tr("guard.retry");
            if ui.button(Id::of("guard.retry"), rect, &retry, Look::Plain) {
                asked = Some(Ask::RetryEffects);
            }
            room.cut_top(ui.px(12.0));
        }
        if has_rules {
            // the named sets have a screen of their own
            let rect = room.cut_top(ui.px(ROW));
            let text = ui.tr("difficulty.open");
            if ui.button(Id::of("difficulty.open"), rect, &text, Look::Plain) {
                asked = Some(Ask::Open(Menu::Realism));
            }
            room.cut_top(ui.px(10.0));
        }
        for setting in list {
            entry(ui, room, setting, false, &mut asked);
        }
    });
    asked.or(leaves.then_some(Ask::Back))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::glam::Vec2;

    fn frame(ui: &mut Ui, state: &mut State, settings: &Settings, input: UiInput) -> Option<Ask> {
        ui.begin(Vec2::new(1280.0, 720.0), input, 0.016);
        let pages: Vec<Box<dyn Page>> = vec![Box::new(crate::screens::panels::Panels::default())];
        let asked = show(ui, state, settings, &pages, &[]);
        ui.end();
        asked
    }

    #[test]
    fn a_value_is_changed_by_the_keyboard_alone() {
        let (mut ui, mut state, settings) = (Ui::default(), State::default(), Settings::default());
        frame(&mut ui, &mut state, &settings, UiInput::default());
        ui.focus(Id::of("general.language"));
        let right = UiInput {
            keys: vec![NavKey::Right],
            ..UiInput::default()
        };
        let asked = frame(&mut ui, &mut state, &settings, right);
        assert_eq!(asked, Some(Ask::Set("general.language".into(), "pl".into())));
    }

    #[test]
    fn a_page_of_another_part_is_there_and_found() {
        let (mut ui, settings) = (Ui::default(), Settings::default());
        let mut state = State {
            search: "cisnienia".into(),
            ..State::default()
        };
        frame(&mut ui, &mut state, &settings, UiInput::default());
        ui.focus(Id::of("panels.pressures"));
        let enter = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        let asked = frame(&mut ui, &mut state, &settings, enter);
        assert_eq!(asked, Some(Ask::Set("panels.pressures".into(), false.into())));
    }

    #[test]
    fn a_detail_goes_back_to_the_quality() {
        let mut settings = Settings::default();
        settings.graphics.shadow_distance = Some(0);
        let mut ui = Ui::default();
        let mut state = State {
            search: "shadow".into(),
            ..State::default()
        };
        frame(&mut ui, &mut state, &settings, UiInput::default());
        ui.focus(Id::of("graphics.shadow_distance"));
        let left = UiInput {
            keys: vec![NavKey::Left],
            ..UiInput::default()
        };
        let asked = frame(&mut ui, &mut state, &settings, left);
        assert_eq!(
            asked,
            Some(Ask::Set("graphics.shadow_distance".into(), Json::Null))
        );
    }
}
