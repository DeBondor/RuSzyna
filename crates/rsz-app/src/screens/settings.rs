// SPDX-License-Identifier: MPL-2.0
//! The settings. They come from `rsz-launcher-core` with their names, kinds and limits, and every change holds at once. The difficulty,
//! the keys, the devices and what there is to say about the game are parts of them, as in the launcher: [`frame`] is around all.

use std::collections::BTreeMap;

use rsz_launcher_core::run::effects_message;
use rsz_launcher_core::settings::{self, Choice, Section, Setting, SettingKind, Settings};
use rsz_launcher_core::text::Message;
use serde_json::Value as Json;

use crate::devices::screen::field;
use crate::screens::keys::bare;
use crate::screens::page::{page, tall};
use crate::screens::pages::Page;
use crate::screens::{Ask, Menu};
use crate::text::{say, say_with_message};
use crate::ui::canvas::{Align, Rect};
use crate::ui::motion::PAGE;
use crate::ui::widgets::Look;
use crate::ui::{Id, PAD, ROW, Role, Ui, palette};

/// What the screen remembers.
#[derive(Clone, Debug, Default)]
pub struct State {
    section: usize,
    search: String,
    advanced: bool,
    /// What is being typed for a setting which takes a text, until it is set.
    typed: BTreeMap<String, String>,
    /// The devices the sound can be played on.
    pub sound_devices: Vec<String>,
}

/// The setting for the device of the sound, which is chosen from those there are.
const SOUND_DEVICE: &str = "sound.device";

/// The device of the sound as a choice: the default one, those there are, and the one chosen also while it is away.
fn device_choice(setting: &Setting, devices: &[String]) -> Setting {
    let now = setting.value.as_str().unwrap_or_default();
    let away = (!now.is_empty() && !devices.iter().any(|device| device == now)).then_some(now);
    let named = devices.iter().map(String::as_str).chain(away);
    let named = named.map(|device| Choice {
        value: device.to_owned(),
        name: Message::plain(device),
    });
    let default = Choice {
        value: String::new(),
        name: say("settings.default_device"),
    };
    Setting {
        kind: SettingKind::Choice {
            choices: std::iter::once(default).chain(named).collect(),
        },
        ..setting.clone()
    }
}

impl State {
    /// What is looked for.
    pub fn search(&self) -> &str {
        &self.search
    }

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
    } else if setting.id == "general.autosave_minutes" && value > 0.0 {
        format!("{text} min")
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
        // what is typed is kept by the page: see `show`
        SettingKind::Text { .. } => {
            let mut line = rect;
            line.cut_left(ui.px(12.0));
            let text = format!("{name}: {}", setting.value.as_str().unwrap_or_default());
            ui.write(line, Role::CONTROL, palette::INK, Align::Left, &text);
        }
    }
    help(ui, room, setting);
}

/// What a setting does, under its row.
fn help(ui: &mut Ui, room: &mut Rect, setting: &Setting) {
    if !says_all(&setting.id) {
        let help = ui.say(&setting.help).to_owned();
        let mut lines = *room;
        lines.cut_left(ui.px(12.0));
        // it belongs to the name and not to what is changed at the right
        lines.cut_right((lines.width() * 0.34).max(ui.px(12.0)));
        let height = ui.words(&mut lines, Role::NOTE, palette::SOFT, &help);
        room.cut_top(height);
    }
    room.cut_top(ui.px(12.0));
}

/// Whether the name of a setting says all there is to say, as in the launcher: a sentence would only repeat it.
fn says_all(id: &str) -> bool {
    matches!(
        id,
        "general.language"
            | "graphics.window"
            | "graphics.field_of_view"
            | "graphics.lamp_shadows"
            | "sound.enabled"
            | "sound.master"
            | "sound.voice"
            | "interface.scale"
            | "interface.background"
            | "general.autosave_minutes"
            | "general.recordings_size"
    )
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

/// All sections with entries: the usual ones, and those other parts of the game give.
pub fn all_sections(settings: &Settings, pages: &[Box<dyn Page>]) -> Vec<Section> {
    let mut sections = settings::sections(settings);
    sections.extend(pages.iter().map(|page| page.section()));
    sections
}

/// The width of the list of the parts, at a scale of 1.
const SIDE: f32 = 196.0;
/// The parts which aren't lists of entries, in their order after those which are.
const PARTS: [(Menu, &str); 3] = [
    (Menu::Keys, "pause.keys"),
    (Menu::Devices, "pause.devices"),
    (Menu::Credits, "pause.credits"),
];

/// The page around every part of the settings: the search and the list of the parts at its left. `now` is the part which is open.
/// Returns the room for it, and what was asked for.
pub fn frame(ui: &mut Ui, state: &mut State, sections: &[Section], now: Menu) -> (Rect, Option<Ask>) {
    let title = ui.tr("settings.title");
    let high = tall(ui);
    let (mut room, leaves) = page(ui, 720.0, high, &title);
    let mut asked = leaves.then_some(Ask::Back);
    let mut side = room.cut_left(ui.px(SIDE).min(room.width() * 0.3));
    room.cut_left(ui.px(26.0));
    let mut search = side.cut_top(ui.px(ROW));
    // as wide as the list below it, beside which there is room for a bar
    search.cut_right(ui.px(12.0));
    side.cut_top(ui.px(14.0));
    // among the keys it looks for a key
    let hint = ui.tr(if now == Menu::Keys {
        "keys.search"
    } else {
        "settings.search"
    });
    if ui.text_field(Id::of("settings.search"), search, &hint, &mut state.search, 40) {
        ui.scroll_to_top(Id::of("settings"));
        ui.scroll_to_top(Id::of("keys"));
        if !matches!(now, Menu::Settings | Menu::Keys) {
            asked = Some(Ask::Turn(Menu::Settings));
        }
    }
    if now == Menu::Settings {
        let reset = side.cut_bottom(ui.px(ROW));
        let text = ui.tr("settings.reset");
        // the words begin where those of the list do
        let place = Rect::new(
            reset.min.x - ui.px(PAD - 12.0),
            reset.min.y,
            ui.button_width(&text).min(reset.width()),
            reset.height(),
        );
        if ui.button(Id::of("settings.reset"), place, &text, Look::Quiet) {
            asked = Some(Ask::ResetSettings);
        }
        let foot = side.cut_bottom(ui.px(ROW));
        side.cut_bottom(ui.px(12.0));
        let name = ui.tr("settings.advanced");
        ui.switch(Id::of("settings.advanced"), foot, &name, &mut state.advanced);
    }
    // the rules have a part of their own, with the named sets of them
    let of_section = |id: &str| {
        if id == "realism" {
            Menu::Realism
        } else {
            Menu::Settings
        }
    };
    let mut parts: Vec<(Id, String, Menu)> = sections
        .iter()
        .map(|one| {
            let menu = of_section(&one.id);
            let name = if menu == Menu::Realism {
                ui.tr("pause.realism")
            } else {
                ui.say(&one.name).to_owned()
            };
            (Id::of(("section", &one.id)), name, menu)
        })
        .collect();
    parts.extend(PARTS.map(|(menu, key)| (Id::of(("section", key)), ui.tr(key), menu)));
    let names: Vec<(Id, &str)> = parts.iter().map(|(id, name, _)| (*id, name.as_str())).collect();
    let is_searched = now != Menu::Keys && !state.search.trim().is_empty();
    let chosen = if now == Menu::Settings {
        Some(state.section)
    } else {
        parts.iter().position(|part| part.2 == now)
    };
    let mut pressed = None;
    ui.scroll(Id::of("settings sections"), side, |ui, side| {
        let chosen = chosen.filter(|_| !is_searched);
        pressed = ui.side_list(side, Id::of("settings section"), &names, chosen);
    });
    if let Some((number, (_, _, menu))) = pressed.and_then(|number| Some((number, parts.get(number)?))) {
        state.search.clear();
        if *menu == Menu::Settings {
            state.section = number;
            ui.scroll_to_top(Id::of("settings"));
        }
        if *menu != now {
            asked = Some(Ask::Turn(*menu));
        }
    }
    let shown = if is_searched { None } else { chosen };
    let part = ui.motion.appeared(Id::of(("settings part", shown)), PAGE);
    ui.canvas.set_fade(part);
    (room, asked)
}

/// The part with entries: those of the section which is chosen, or those found by the search.
pub fn show(
    ui: &mut Ui,
    room: Rect,
    state: &mut State,
    settings: &Settings,
    sections: &[Section],
    left_out: &[&'static str],
) -> Option<Ask> {
    let mut asked = None;
    let mut typed = std::mem::take(&mut state.typed);
    let usual = settings::sections(settings).len();
    let others = sections.get(usual..).unwrap_or_default();
    let found;
    let list: Vec<&Setting> = if state.search.trim().is_empty() {
        let section = sections.get(state.section).or(sections.first());
        let own = section.iter().flat_map(|section| &section.settings);
        own.filter(|setting| state.advanced || !setting.advanced)
            .collect()
    } else {
        found = [
            settings::search(settings, &state.search),
            found_in(others, &state.search),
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
            let mut lines = *room;
            lines.cut_left(ui.px(12.0));
            let height = ui.words(&mut lines, Role::NOTE, palette::CAUTION, &text);
            room.cut_top(height + ui.px(8.0));
            let retry = ui.tr("guard.retry");
            let mut row = *room;
            row.cut_left(ui.px(12.0));
            let pressed = ui.buttons(&mut row, &[(Id::of("guard.retry"), &retry, Look::Plain)]);
            room.cut_top(row.min.y - room.min.y);
            if pressed.is_some() {
                asked = Some(Ask::RetryEffects);
            }
            room.cut_top(ui.px(12.0));
        }
        if has_rules {
            // the named sets have a screen of their own
            let text = ui.tr("difficulty.open");
            let mut row = *room;
            row.cut_left(ui.px(12.0));
            let pressed = ui.buttons(&mut row, &[(Id::of("difficulty.open"), &text, Look::Plain)]);
            room.cut_top(row.min.y - room.min.y);
            if pressed.is_some() {
                asked = Some(Ask::Turn(Menu::Realism));
            }
            room.cut_top(ui.px(10.0));
        }
        for setting in list {
            if setting.id == SOUND_DEVICE {
                let setting = device_choice(setting, &state.sound_devices);
                entry(ui, room, &setting, false, &mut asked);
            } else if let SettingKind::Text { .. } = setting.kind {
                let name = ui.say(&setting.name).to_owned();
                let now = setting.value.as_str().unwrap_or_default();
                if let Some(text) = field(ui, room, &mut typed, &setting.id, &name, now) {
                    asked = Some(Ask::Set(setting.id.clone(), text.trim().into()));
                }
                help(ui, room, setting);
            } else {
                entry(ui, room, setting, false, &mut asked);
            }
        }
    });
    state.typed = typed;
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::glam::Vec2;

    fn frame(ui: &mut Ui, state: &mut State, settings: &Settings, input: UiInput) -> Option<Ask> {
        ui.begin(Vec2::new(1280.0, 720.0), input, 0.016);
        let pages: Vec<Box<dyn Page>> = vec![Box::new(crate::screens::panels::Panels::default())];
        let sections = all_sections(settings, &pages);
        let (room, asked) = super::frame(ui, state, &sections, Menu::Settings);
        let asked = show(ui, room, state, settings, &sections, &[]).or(asked);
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

    #[test]
    fn the_keys_are_a_part_of_it_and_a_search_leads_back() {
        let (mut ui, mut state, settings) = (Ui::default(), State::default(), Settings::default());
        let sections = all_sections(&settings, &[]);
        let mut press = |state: &mut State, now: Menu, id: Id, input: UiInput| {
            for input in [UiInput::default(), input] {
                ui.begin(Vec2::new(1280.0, 720.0), input, 0.016);
                let (_, asked) = super::frame(&mut ui, state, &sections, now);
                ui.end();
                if asked.is_some() {
                    return asked;
                }
                ui.focus(id);
            }
            None
        };
        let enter = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        let keys = Id::of(("section", "pause.keys"));
        let asked = press(&mut state, Menu::Settings, keys, enter);
        assert_eq!(asked, Some(Ask::Turn(Menu::Keys)));
        let typed = || UiInput {
            typed: "w".into(),
            ..UiInput::default()
        };
        let search = Id::of("settings.search");
        assert_eq!(press(&mut state, Menu::Keys, search, typed()), None);
        assert_eq!(state.search, "w", "it looks for a key there");
        let asked = press(&mut state, Menu::Credits, search, typed());
        assert_eq!(asked, Some(Ask::Turn(Menu::Settings)));
    }
}
