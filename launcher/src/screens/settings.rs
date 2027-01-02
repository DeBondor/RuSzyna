// SPDX-License-Identifier: MPL-2.0
//! The settings: what the launcher's core says there is, in parts and under headings, with large sets for those who don't want to choose
//! one by one, and a search over all of it. The keys, the devices and what concerns the program itself are parts like the others.

mod control;
mod found;
mod program;
mod sets;
mod window;

use std::collections::HashMap;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, ElementId, Entity, FocusHandle, PathPromptOptions, ScrollHandle,
    SharedString, Stateful, Subscription, Window, div,
};
use rsz_launcher_core::launcher::{Request, Response, SettingsView};
use rsz_launcher_core::settings::{Quality, Setting};
use rsz_launcher_core::text::{Language, Level};
use serde_json::Value as Json;

use self::found::Own;
use self::program::OwnProgram;
use crate::answer;
use crate::ask::{Line, ask};
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::load::{Load, Turn};
use crate::logic::settings::{SECTIONS, grouped};
use crate::screens::devices::Devices;
use crate::screens::keys::KeyMap;
use crate::text::{tr, trf};
use crate::theme::{look, u};
use crate::ui::choice::select;
use crate::ui::input::{field, field_state, name, search_state};
use crate::ui::motion::{PAGE, appeared};
use crate::ui::page::{is_two, parts, work};
use crate::ui::states::{failed, notices, waiting};
use crate::ui::{Kind, any, button, heading, scroll};

/// How wide things to set are at most: a control stays near its name.
const WORK: f32 = 760.0;

/// A part of the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A section of the core, by its place in [`SECTIONS`].
    Section(usize),
    /// The keys.
    Keys,
    /// Gamepads, desks and other devices.
    Devices,
    /// The program itself and the game it uses.
    Program,
}

impl Part {
    /// All, in the order they are shown.
    fn all() -> impl Iterator<Item = Self> {
        let sections = (0..SECTIONS.len()).map(Self::Section);
        sections.chain([Self::Keys, Self::Devices, Self::Program])
    }

    /// The id of its section, if it is one.
    fn section(self) -> Option<&'static str> {
        match self {
            Self::Section(place) => SECTIONS.get(place).copied(),
            _ => None,
        }
    }

    /// The part of a section.
    fn of(section: &str) -> Option<Self> {
        SECTIONS.iter().position(|id| *id == section).map(Self::Section)
    }

    fn name(self, view: &SettingsView, cx: &App) -> SharedString {
        match self {
            Self::Section(_) => {
                let id = self.section().unwrap_or_default();
                let section = view.sections.iter().find(|section| section.id == id);
                let name = section.map(|section| section.name.text(look(cx).language).to_owned());
                name.unwrap_or_else(|| id.to_owned()).into()
            }
            Self::Keys => tr(cx, "settings.keys"),
            Self::Devices => tr(cx, "settings.devices"),
            Self::Program => tr(cx, "settings.program"),
        }
    }
}

/// A field for a setting which is a text.
struct TextField {
    state: Entity<InputState>,
    value: String,
    _watching: Subscription,
}

/// The settings.
pub struct SettingsScreen {
    desk: Entity<Desk>,
    part: Part,
    /// Counts the parts which were opened, so that each comes in anew.
    visit: usize,
    search: Entity<InputState>,
    found: Option<Load<Vec<Setting>>>,
    keys: Entity<KeyMap>,
    devices: Entity<Devices>,
    program: OwnProgram,
    /// Each bar has the keyboard for itself.
    amounts: HashMap<String, FocusHandle>,
    /// The fields to type into, each with the value it was given last.
    fields: HashMap<String, TextField>,
    line: Line,
    turn: Turn,
    language: Language,
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl SettingsScreen {
    /// The settings are with the desk already.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_state(tr(cx, "settings.search"), window, cx);
        let keys = cx.new(|cx| KeyMap::new(desk.clone(), window, cx));
        let devices = cx.new(|cx| Devices::new(desk.clone(), window, cx));
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.observe(&keys, |settings, _, cx| {
                // what was found among the keys
                if settings.found.is_some() {
                    cx.notify();
                }
            }),
            cx.subscribe(&desk, |settings, _, news, cx| {
                if *news == News::Went(Screen::Settings) {
                    settings.desk.update(cx, |desk, cx| desk.ask_settings(cx));
                }
            }),
            cx.subscribe(&search, |settings, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    settings.scroll.set_offset(gpui_kit::Point::default());
                    settings.look_for(cx);
                }
            }),
        ];
        let no_game = desk
            .read(cx)
            .state
            .ready()
            .is_some_and(|state| state.game.is_none());
        let mut settings = Self {
            desk,
            part: if no_game { Part::Program } else { Part::Section(0) },
            visit: 0,
            search,
            found: None,
            keys,
            devices,
            program: OwnProgram::default(),
            amounts: HashMap::new(),
            fields: HashMap::new(),
            line: Line::default(),
            turn: Turn::default(),
            language: look(cx).language,
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        settings.name_fields(window, cx);
        settings.ask_program(cx);
        settings.desk.update(cx, |desk, cx| desk.know_updates(cx));
        settings
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        let (label, words) = (tr(cx, "settings.search"), tr(cx, "settings.search.words"));
        self.search.update(cx, |state, cx| {
            name(state, label);
            state.set_placeholder(words, window, cx);
        });
    }

    /// What is typed into the search.
    fn typed(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    fn look_for(&mut self, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let turn = self.turn.anew();
        if typed.is_empty() {
            self.found = None;
            cx.notify();
            return;
        }
        ask(
            &self.desk.read(cx).backend(),
            Request::SearchSettings { text: typed },
            cx,
            move |settings, result, cx| {
                if settings.turn.is(turn) {
                    settings.found = Some(answer!(result, Response::FoundSettings(found) => found).into());
                    cx.notify();
                }
            },
        );
    }

    /// Shows a new value at once, and has it kept.
    fn change(&mut self, id: &str, value: Json, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, _| {
            if let Load::Ready(view) = &mut desk.settings {
                let mut all = view.sections.iter_mut().flat_map(|section| &mut section.settings);
                if let Some(setting) = all.find(|setting| setting.id == id) {
                    setting.value = value.clone();
                }
            }
        });
        if let Some(Load::Ready(found)) = &mut self.found
            && let Some(setting) = found.iter_mut().find(|setting| setting.id == id)
        {
            setting.value = value.clone();
        }
        let id = id.to_owned();
        self.send(Request::ChangeSetting { id, value }, cx);
        cx.notify();
    }

    fn send(&mut self, request: Request, cx: &mut Context<Self>) {
        if let Some(request) = self.line.take(request) {
            self.send_now(request, cx);
        }
    }

    fn send_now(&mut self, request: Request, cx: &mut Context<Self>) {
        // the language is a part of the state, and all texts of the core follow it
        let language = matches!(&request, Request::ChangeSetting { id, .. } if id == "general.language")
            || matches!(&request, Request::ResetSetting { id } if id.as_deref().is_none_or(|id| id == "general.language"));
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |settings, result, cx| {
                if language {
                    settings.desk.update(cx, |desk, cx| desk.ask_state(cx));
                }
                if let Some(next) = settings.line.after() {
                    settings.send_now(next, cx);
                    return;
                }
                settings.desk.update(cx, |desk, cx| {
                    match answer!(result, Response::Settings(view) => view) {
                        Ok(view) => desk.take_settings(Load::Ready(view), cx),
                        Err(message) => {
                            desk.tell_failure(&message, cx);
                            desk.ask_settings(cx);
                        }
                    }
                    cx.emit(News::SettingsChanged);
                });
                settings.look_for(cx);
            },
        );
    }

    /// Brings settings back to what is usual.
    fn put_back(&mut self, ids: impl IntoIterator<Item = String>, cx: &mut Context<Self>) {
        for id in ids {
            self.send(Request::ResetSetting { id: Some(id) }, cx);
        }
    }

    /// Goes to the part about the program and asks whether it is to be removed.
    pub fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Part::Program, window, cx);
        self.ask_removal(false, cx);
    }

    fn go(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        if part == Part::Program {
            self.ask_program(cx);
            self.desk.update(cx, |desk, cx| desk.know_updates(cx));
        }
        if part == Part::Devices {
            self.devices.update(cx, |devices, cx| devices.load(window, cx));
        } else {
            self.devices.update(cx, |devices, _| devices.leave());
        }
        if self.part != part || self.found.is_some() {
            self.visit += 1;
        }
        self.part = part;
        self.found = None;
        self.turn.anew();
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.scroll.set_offset(gpui_kit::Point::default());
        cx.notify();
    }

    /// The settings of a section under their headings, with the sets before them where there are some.
    fn section(
        &mut self,
        id: &'static str,
        view: &SettingsView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let section = view.sections.iter().find(|section| section.id == id);
        let settings = section.map_or(&[][..], |section| &section.settings);
        let sets = match id {
            "realism" => Some(self.rules(view, cx)),
            "graphics" => Some(self.quality(view, settings, cx)),
            _ => None,
        };
        let mut groups: Vec<_> = grouped(id, settings)
            .into_iter()
            .map(|(heading, settings)| {
                let rows: Vec<_> = settings
                    .iter()
                    .map(|setting| self.row(setting, window, cx))
                    .collect();
                group(heading.map(|key| tr(cx, key)), rows)
            })
            .collect();
        if id == "interface" {
            let own = [Own::Theme, Own::Motion];
            let own = own.into_iter().filter_map(|own| self.own_row(own, window, cx));
            let own: Vec<_> = own.collect();
            groups.push(group(Some(tr(cx, "settings.look")), own));
        }
        parted()
            // what was wrong in the file is told where one comes in
            .children(
                (id == "general")
                    .then(|| notices("settings-notices", &view.notices, cx))
                    .flatten(),
            )
            .children(sets)
            .children(groups)
    }
}

/// What stands apart from each other by room.
fn parted() -> Div {
    div().flex().flex_col().gap(u(28.0)).pb(u(40.0))
}

/// Rows below their heading, if they have one.
fn group(name: Option<SharedString>, rows: impl IntoIterator<Item = impl IntoElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .children(name.map(|name| heading(name).pb(u(4.0))))
        .children(rows)
}

/// The key of the name of a quality.
pub fn quality_name(quality: Quality) -> &'static str {
    match quality {
        Quality::Low => "quality.low",
        Quality::Medium => "quality.medium",
        Quality::High => "quality.high",
        Quality::Ultra => "quality.ultra",
    }
}

/// Lets the player point at the folder of the game, and takes it.
pub fn choose_game<V: 'static>(desk: &Entity<Desk>, cx: &mut Context<V>) {
    let asked = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(tr(cx, "settings.choose_game")),
    });
    let desk = desk.clone();
    cx.spawn(async move |_, cx| {
        let Ok(Ok(Some(paths))) = asked.await else {
            return;
        };
        if let Some(path) = paths.into_iter().next() {
            desk.update(cx, |desk, cx| take_game(desk, path, cx));
        }
    })
    .detach();
}

/// Takes the game at a path.
pub fn take_game(desk: &mut Desk, path: std::path::PathBuf, cx: &mut Context<Desk>) {
    ask(
        &desk.backend(),
        Request::ChooseGame { path },
        cx,
        |desk, result, cx| match answer!(result, Response::State(state) => *state) {
            Ok(state) => desk.take_state(Load::Ready(state), cx),
            Err(message) => desk.tell_failure(&message, cx),
        },
    );
}

impl Render for SettingsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
            self.look_for(cx);
        }
        let title = tr(cx, "nav.settings");
        let view = match &self.desk.read(cx).settings {
            Load::Waiting => {
                let waiting = waiting(tr(cx, "settings.reading"), None, cx);
                return work(title, None, div().px(u(16.0)).child(waiting));
            }
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, None, tr(cx, "again"), cx).on_click(cx.listener(
                    |settings, _, _, cx| settings.desk.update(cx, |desk, cx| desk.ask_settings(cx)),
                ));
                let failed = failed(message, Some(again), cx);
                return work(title, None, div().px(u(16.0)).child(failed));
            }
            Load::Ready(view) => view.clone(),
        };
        let searching = self.found.is_some();
        let two = is_two(window, cx);
        let all: Vec<_> = Part::all().map(|part| (part, part.name(&view, cx))).collect();
        let shown = (!searching).then_some(self.part);
        let this = cx.entity();
        let search = field("search-settings", Some(Icon::Search), &self.search, window, cx);
        let content: AnyElement = match (self.part, searching) {
            (Part::Keys, false) => any(self.keys.clone()),
            (Part::Devices, false) => any(self.devices.clone()),
            (part, _) => {
                let content = if searching {
                    self.found_part(&view, window, cx)
                } else if let Some(id) = part.section() {
                    self.section(id, &view, window, cx)
                } else {
                    self.program_page(&view, window, cx)
                };
                // the words of the rows stand where the large sets begin theirs
                let content = content.max_w(u(WORK + 38.0)).pl(u(12.0)).pr(u(26.0));
                any(scroll("settings", &self.scroll.clone(), content))
            }
        };
        let arrived = appeared(ElementId::from(("settings-part", self.visit)), PAGE, window, cx);
        let content = div()
            .id("settings-content")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .opacity(arrived)
            .child(content);
        let pick = move |part, window: &mut Window, cx: &mut App| {
            this.update(cx, |settings, cx| settings.go(part, window, cx));
        };
        if two {
            let parts = parts("pages", title.clone(), all, shown, pick);
            let side = div()
                .flex()
                .flex_col()
                .flex_none()
                .w(u(220.0))
                .gap(u(16.0))
                // level with the first line of the work
                .pt(u(5.0))
                .child(search)
                .child(parts);
            let both = div()
                .flex()
                .size_full()
                .pl(u(40.0))
                .gap(u(32.0))
                .child(side)
                .child(content);
            return work(title, None, both);
        }
        // the parts are a list one opens, beside the search
        let deeds = div()
            .flex()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(u(8.0))
            .child(div().w(u(220.0)).child(search))
            .child(div().w(u(200.0)).child(select(
                "pages",
                title.clone(),
                all.into_iter().map(|(part, name)| (Some(part), name)).collect(),
                &shown,
                move |part, window, cx| {
                    if let Some(part) = part {
                        pick(*part, window, cx);
                    }
                },
                cx,
            )));
        let content = div().flex().size_full().pl(u(23.0)).child(content);
        work(title, Some(any(deeds)), content)
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::settings::{Settings, sections};

    use super::*;

    #[test]
    fn every_section_of_the_core_is_a_part() {
        let ids: Vec<_> = sections(&Settings::default())
            .into_iter()
            .map(|section| section.id)
            .collect();
        let shown: Vec<_> = Part::all().filter_map(Part::section).collect();
        assert_eq!(shown, ids);
        assert!(
            ids.iter()
                .all(|id| Part::of(id).and_then(Part::section) == Some(id.as_str()))
        );
        assert_eq!(Part::of("no such section"), None);
    }
}
