// SPDX-License-Identifier: MPL-2.0
//! The settings: what the launcher's core says there is, in sections, with presets and a search; and those of the window.

use std::collections::HashMap;

use gpui_kit::base::Button;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, PathPromptOptions, ScrollHandle,
    SharedString, Subscription, Window, div,
};
use rsz_launcher_core::launcher::{Request, Response, SettingsView};
use rsz_launcher_core::settings::{Quality, Realism, Setting, SettingKind};
use rsz_launcher_core::text::{Language, Level};
use serde_json::Value as Json;

use crate::answer;
use crate::ask::{Line, ask};
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::load::{Load, Turn};
use crate::logic::settings::{as_json, is_changed, number, shown, shown_number, stepped};
use crate::screens::keys::KeyMap;
use crate::text::{tr, trf};
use crate::theme::{ThemeChoice, ink, look, palette, u};
use crate::ui::choice::{Amount, segments, select, switch};
use crate::ui::input::{field, field_state, name};
use crate::ui::states::{empty, failed, notice, notices, waiting};
use crate::ui::{
    Kind, any, button, card, faint, head, icon_button, ring, room, scroll, silent, text, title, wrap,
};

/// The sizes of the interface which are offered.
const SCALES: [f64; 6] = [0.8, 1.0, 1.25, 1.5, 1.75, 2.0];

/// A page of the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// A section of the core, by its id.
    Section(String),
    /// The keys.
    Keys,
    /// The window of the launcher and the game it uses.
    Window,
}

/// The settings.
pub struct SettingsScreen {
    desk: Entity<Desk>,
    page: Page,
    search: Entity<InputState>,
    found: Option<Load<Vec<Setting>>>,
    advanced: bool,
    keys: Entity<KeyMap>,
    /// Each bar has the keyboard for itself.
    amounts: HashMap<String, FocusHandle>,
    line: Line,
    turn: Turn,
    language: Language,
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl SettingsScreen {
    /// The settings are with the desk already.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = field_state(tr(cx, "settings.search"), "", window, cx);
        let keys = cx.new(|cx| KeyMap::new(desk.clone(), window, cx));
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |settings, _, news, cx| {
                if *news == News::Went(Screen::Settings) {
                    settings.desk.update(cx, |desk, cx| desk.ask_settings(cx));
                }
            }),
            cx.subscribe(&search, |settings, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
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
            page: if no_game {
                Page::Window
            } else {
                Page::Section("general".to_owned())
            },
            search,
            found: None,
            advanced: false,
            keys,
            amounts: HashMap::new(),
            line: Line::default(),
            turn: Turn::default(),
            language: look(cx).language,
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        settings.name_fields(window, cx);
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

    fn look_for(&mut self, cx: &mut Context<Self>) {
        let typed = self.search.read(cx).value().trim().to_owned();
        let turn = self.turn.next();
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
            || matches!(&request, Request::ResetSetting { id: None });
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |settings, result, cx| {
                if let Some(next) = settings.line.next() {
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
                    if language {
                        desk.ask_state(cx);
                    }
                    cx.emit(News::SettingsChanged);
                });
                settings.look_for(cx);
            },
        );
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::ImportSettings {},
            cx,
            |settings, result, cx| {
                settings.desk.update(cx, |desk, cx| {
                    match answer!(result, Response::Imported(imported) => imported) {
                        Ok(imported) => {
                            let count = crate::text::trn(cx, "settings.imported", imported.settings.len());
                            desk.tell(Level::Note, count, cx);
                            for notice in &imported.notices {
                                desk.tell_notice(notice, cx);
                            }
                        }
                        Err(message) => desk.tell_failure(&message, cx),
                    }
                    desk.ask_settings(cx);
                    desk.ask_state(cx);
                });
                settings.keys.update(cx, |keys, cx| keys.load(cx));
            },
        );
    }

    fn reset_all(&mut self, cx: &mut Context<Self>) {
        let words = (
            tr(cx, "settings.reset_all"),
            tr(cx, "settings.reset_all.body"),
            tr(cx, "settings.reset_all.yes"),
        );
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let _gone = this.update(cx, |this, cx| this.send(Request::ResetSetting { id: None }, cx));
                },
                cx,
            );
        });
    }

    fn choose_game(&mut self, cx: &mut Context<Self>) {
        choose_game(&self.desk, cx);
    }

    /// The control of a setting.
    fn control(&mut self, setting: &Setting, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx);
        let language = look.language;
        let id = setting.id.clone();
        let name = SharedString::from(setting.name.text(language).to_owned());
        let this = cx.entity();
        let change = move |value: Json, cx: &mut gpui_kit::App| {
            this.update(cx, |settings, cx| settings.change(&id, value, cx));
        };
        let element = gpui_kit::ElementId::from(SharedString::from(setting.id.clone()));
        if setting.id == "interface.scale" {
            let now = number(setting);
            let near = SCALES.iter().position(|scale| (scale - now).abs() < 0.03);
            let options = SCALES.iter().enumerate();
            let options: Vec<_> = options
                .map(|(place, scale)| (place, crate::format::percent(*scale, language).into()))
                .collect();
            return any(segments(
                "scale",
                name,
                options,
                near,
                move |place, _, cx| {
                    if let Some(scale) = SCALES.get(place) {
                        change((*scale).into(), cx);
                    }
                },
                cx,
            ));
        }
        match &setting.kind {
            SettingKind::Switch if setting.by_quality => {
                let options = [
                    (None, tr(cx, "settings.by_quality")),
                    (Some(true), tr(cx, "settings.on")),
                    (Some(false), tr(cx, "settings.off")),
                ];
                any(div().id(element).child(segments(
                    "three",
                    name,
                    options,
                    Some(setting.value.as_bool()),
                    move |on, _, cx| change(on.map_or(Json::Null, Json::Bool), cx),
                    cx,
                )))
            }
            SettingKind::Switch => {
                let on = setting.value.as_bool().unwrap_or_default();
                any(
                    switch(element, "".into(), on, move |on, _, cx| change(on.into(), cx), cx)
                        .accessibility_label(name),
                )
            }
            SettingKind::Choice { choices } => {
                let mut options: Vec<(Json, SharedString)> = Vec::new();
                if setting.by_quality {
                    options.push((Json::Null, tr(cx, "settings.by_quality")));
                }
                options.extend(choices.iter().map(|choice| {
                    (
                        choice.value.clone().into(),
                        choice.name.text(language).to_owned().into(),
                    )
                }));
                any(div().id(element).w(u(230.0)).child(select(
                    "choice",
                    name,
                    options,
                    &setting.value,
                    move |value, _, cx| change(value.clone(), cx),
                    cx,
                )))
            }
            SettingKind::Number { least, most, .. } => {
                let value = number(setting);
                let auto = setting.by_quality && setting.value.is_null();
                let focus = self
                    .amounts
                    .entry(setting.id.clone())
                    .or_insert_with(|| cx.focus_handle())
                    .clone();
                let (of_step, of_change, of_auto) = (setting.clone(), setting.clone(), setting.clone());
                let shown = if auto {
                    tr(cx, "settings.auto")
                } else {
                    shown_number(setting, value, language).into()
                };
                let (change, to_auto) = (change.clone(), change);
                any(div()
                    .id(element)
                    .flex()
                    .flex_col()
                    .w(u(270.0))
                    .gap(u(4.0))
                    .child(
                        Amount {
                            id: "amount".into(),
                            label: name,
                            value,
                            range: (*least, *most),
                            shown,
                        }
                        .show(
                            &focus,
                            move |value, up| stepped(&of_step, value, up),
                            move |value, _, cx| change(as_json(&of_change, value), cx),
                            cx,
                        ),
                    )
                    .when(setting.by_quality, |this| {
                        this.child(switch(
                            "auto",
                            tr(cx, "settings.by_quality"),
                            auto,
                            move |on, _, cx| {
                                let value = if on {
                                    Json::Null
                                } else {
                                    as_json(&of_auto, number(&of_auto))
                                };
                                to_auto(value, cx);
                            },
                            cx,
                        ))
                    }))
            }
        }
    }

    fn row(&mut self, setting: &Setting, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let language = look(cx).language;
        let control = self.control(setting, cx);
        let id = setting.id.clone();
        let name = setting.name.text(language).to_owned();
        let reset = is_changed(setting).then(|| {
            let words = trf(cx, "settings.reset", &[("name", &name)]);
            icon_button(SharedString::from(format!("reset-{id}")), Icon::Undo, words, cx).on_click(
                cx.listener(move |settings, _, _, cx| {
                    let id = Some(id.clone());
                    settings.send(Request::ResetSetting { id }, cx);
                }),
            )
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(u(18.0))
            .gap_y(u(6.0))
            .py(u(11.0))
            .border_b_1()
            .border_color(ink(p.rule))
            .child(
                div()
                    .id(SharedString::from(format!("about-{}", setting.id)))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(u(250.0))
                    .child(
                        div()
                            .text_size(u(15.5))
                            .line_height(u(21.0))
                            .font_weight(FontWeight::BOLD)
                            .child(text(name)),
                    )
                    .child(faint(setting.help.text(language).to_owned(), cx)),
            )
            .child(div().flex().flex_none().items_center().gap(u(6.0)).child(control))
            // the place of the button is kept, so that nothing jumps when a value changes
            .child(div().flex_none().size(u(34.0)).children(reset))
    }

    fn realism(&self, view: &SettingsView, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let presets = [
            (Realism::Easy, "realism.easy", "realism.easy.about"),
            (Realism::Usual, "realism.usual", "realism.usual.about"),
            (Realism::Full, "realism.full", "realism.full.about"),
        ];
        let about = presets
            .iter()
            .find(|(preset, ..)| *preset == view.realism)
            .map_or("realism.own", |(.., about)| about);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(6.0))
            .py(u(10.0))
            .child(segments(
                "realism",
                tr(cx, "realism.title"),
                presets.map(|(preset, name, _)| (preset, tr(cx, name))),
                Some(view.realism),
                move |realism, _, cx| {
                    this.update(cx, |settings, cx| {
                        settings.send(Request::SetRealism { realism }, cx)
                    });
                },
                cx,
            ))
            .child(faint(tr(cx, about), cx))
    }

    fn suggestion(&self, view: &SettingsView, cx: &mut Context<Self>) -> Div {
        let quality = tr(cx, quality_name(view.suggested));
        let reason = view.reason.text(look(cx).language).to_owned();
        wrap(14.0)
            .py(u(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w(u(260.0))
                    .child(notice(
                        Level::Note,
                        trf(cx, "settings.suggested", &[("quality", &quality)]),
                        cx,
                    ))
                    .child(faint(reason, cx).pl(u(26.0))),
            )
            .child(
                button(
                    "suggest",
                    Kind::Plain,
                    Some(Icon::Check),
                    tr(cx, "settings.take_suggested"),
                    cx,
                )
                .on_click(cx.listener(|settings, _, _, cx| settings.send(Request::SuggestSettings {}, cx))),
            )
    }

    /// What concerns the launcher: its look and the game it uses.
    fn window_page(&mut self, cx: &mut Context<Self>) -> Div {
        let desk = self.desk.read(cx);
        let memory = desk.memory.clone();
        let game = desk.state.ready().and_then(|state| state.game.clone());
        let home = desk.state.ready().map(|state| state.home.clone());
        let (of_theme, of_motion) = (self.desk.clone(), self.desk.clone());
        let themes = [
            (ThemeChoice::System, tr(cx, "theme.system")),
            (ThemeChoice::Dark, tr(cx, "theme.dark")),
            (ThemeChoice::Light, tr(cx, "theme.light")),
        ];
        div()
            .flex()
            .flex_col()
            .gap(u(14.0))
            .child(title(tr(cx, "settings.look"), cx))
            .child(div().flex().child(segments(
                "theme",
                tr(cx, "theme.title"),
                themes,
                Some(memory.theme),
                move |theme, _, cx| {
                    of_theme.update(cx, |desk, cx| desk.remember(|memory| memory.theme = theme, cx));
                },
                cx,
            )))
            .child(switch(
                "motion",
                tr(cx, "settings.reduced_motion"),
                memory.reduced_motion,
                move |on, _, cx| {
                    of_motion.update(cx, |desk, cx| {
                        desk.remember(|memory| memory.reduced_motion = on, cx)
                    });
                },
                cx,
            ))
            .child(title(tr(cx, "settings.game"), cx))
            .child(match &game {
                Some(game) => div()
                    .flex()
                    .flex_col()
                    .gap(u(6.0))
                    .child(
                        div()
                            .text_size(u(15.5))
                            .line_height(u(21.0))
                            .child(text(game.found.root.display().to_string())),
                    )
                    .children(game.version.clone().map(|version| faint(version, cx)))
                    .children(notices("game-findings", &game.found.check.findings, cx)),
                None => div().child(notice(Level::Warning, tr(cx, "nogame.about"), cx)),
            })
            .child(
                wrap(8.0)
                    .child(
                        button(
                            "choose-game",
                            Kind::Plain,
                            Some(Icon::Folder),
                            tr(cx, "settings.choose_game"),
                            cx,
                        )
                        .on_click(cx.listener(|settings, _, _, cx| settings.choose_game(cx))),
                    )
                    .child(
                        button(
                            "find-games",
                            Kind::Plain,
                            Some(Icon::Search),
                            tr(cx, "settings.find_game"),
                            cx,
                        )
                        .on_click(cx.listener(|settings, _, _, cx| find_game(&settings.desk, cx))),
                    )
                    .child(
                        button(
                            "reload",
                            Kind::Plain,
                            Some(Icon::Reload),
                            tr(cx, "settings.reload"),
                            cx,
                        )
                        .disabled(game.is_none())
                        .on_click(cx.listener(|settings, _, _, cx| {
                            settings.desk.update(cx, |desk, cx| desk.read_library(true, cx));
                        })),
                    ),
            )
            .child(title(tr(cx, "settings.original"), cx))
            .child(faint(tr(cx, "settings.import.about"), cx))
            .child(
                div().flex().child(
                    button(
                        "import",
                        Kind::Plain,
                        Some(Icon::Right),
                        tr(cx, "settings.import"),
                        cx,
                    )
                    .disabled(game.is_none())
                    .on_click(cx.listener(|settings, _, _, cx| settings.import(cx))),
                ),
            )
            .child(title(tr(cx, "settings.files"), cx))
            .children(home.map(|home| {
                let shown = home.display().to_string();
                div().flex().flex_col().gap(u(8.0)).child(faint(shown, cx)).child(
                    div().flex().child(
                        button(
                            "open-home",
                            Kind::Plain,
                            Some(Icon::Outside),
                            tr(cx, "settings.open_folder"),
                            cx,
                        )
                        .on_click(move |_, _, cx| cx.reveal_path(&home)),
                    ),
                )
            }))
            .child(
                div().flex().child(
                    button(
                        "reset-all",
                        Kind::Grave,
                        Some(Icon::Undo),
                        tr(cx, "settings.reset_all"),
                        cx,
                    )
                    .on_click(cx.listener(|settings, _, _, cx| settings.reset_all(cx))),
                ),
            )
    }

    fn pages(&self, view: &SettingsView, cx: &App) -> Vec<(Page, SharedString)> {
        let language = look(cx).language;
        let mut pages: Vec<_> = view
            .sections
            .iter()
            .map(|section| {
                (
                    Page::Section(section.id.clone()),
                    section.name.text(language).to_owned().into(),
                )
            })
            .collect();
        pages.push((Page::Keys, tr(cx, "settings.keys")));
        pages.push((Page::Window, tr(cx, "settings.window")));
        pages
    }

    fn content(&mut self, view: &SettingsView, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        if let Some(found) = self.found.clone() {
            return match found {
                Load::Waiting => div(),
                Load::Failed(message) => {
                    div().child(notice(Level::Fault, message.text(language).to_owned(), cx))
                }
                Load::Ready(found) if found.is_empty() => div().child(empty(
                    Icon::Search,
                    tr(cx, "settings.none"),
                    tr(cx, "settings.none.about"),
                    None,
                    cx,
                )),
                Load::Ready(found) => div().flex().flex_col().children(
                    found
                        .iter()
                        .map(|setting| self.row(setting, cx))
                        .collect::<Vec<_>>(),
                ),
            };
        }
        let Page::Section(id) = self.page.clone() else {
            return self.window_page(cx);
        };
        let Some(section) = view
            .sections
            .iter()
            .find(|section| section.id == id)
            .or(view.sections.first())
        else {
            return div();
        };
        let first = match id.as_str() {
            "realism" => Some(self.realism(view, cx)),
            "graphics" => Some(self.suggestion(view, cx)),
            _ => None,
        };
        let hidden = section.settings.iter().any(|setting| setting.advanced);
        let rows: Vec<_> = shown(&section.settings, self.advanced)
            .map(|setting| self.row(setting, cx))
            .collect();
        let this = cx.entity();
        div()
            .flex()
            .flex_col()
            .children(notices("settings-notices", &view.notices, cx))
            .children(first)
            .children(rows)
            .when(hidden, |parent| {
                parent.child(div().flex().py(u(12.0)).child(switch(
                    "advanced",
                    tr(cx, "settings.advanced"),
                    self.advanced,
                    move |on, _, cx| {
                        this.update(cx, |settings, cx| {
                            settings.advanced = on;
                            cx.notify();
                        });
                    },
                    cx,
                )))
            })
    }

    fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.found = None;
        self.turn.next();
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.scroll.set_offset(gpui_kit::Point::default());
        cx.notify();
    }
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

/// Looks for the game and takes the first which can be used.
fn find_game(desk: &Entity<Desk>, cx: &mut Context<SettingsScreen>) {
    desk.update(cx, |desk, cx| {
        ask(
            &desk.backend(),
            Request::FindGames {},
            cx,
            |desk, result, cx| match answer!(result, Response::Games(games) => games) {
                Ok(games) => match games.into_iter().find(|game| game.check.is_usable()) {
                    Some(game) => take_game(desk, game.root, cx),
                    None => desk.tell(Level::Warning, tr(cx, "first.game.none"), cx),
                },
                Err(message) => desk.tell_failure(&message, cx),
            },
        );
    });
}

impl Render for SettingsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
            self.look_for(cx);
        }
        let p = palette(cx);
        let wide = room(window, cx) >= 1000.0;
        let low = f32::from(window.viewport_size().height) / look(cx).scale < 560.0;
        let searching = self.found.is_some();
        let frame = div()
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .when(!low, |this| {
                this.child(head(tr(cx, "nav.settings"), tr(cx, "settings.about"), cx))
            });
        let view = match &self.desk.read(cx).settings {
            Load::Waiting => {
                return frame.child(
                    card(cx)
                        .flex_1()
                        .child(waiting(tr(cx, "settings.reading"), None, cx)),
                );
            }
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx).on_click(
                    cx.listener(|settings, _, _, cx| {
                        settings.desk.update(cx, |desk, cx| desk.ask_settings(cx))
                    }),
                );
                return frame.child(card(cx).flex_1().child(failed(message, Some(again), cx)));
            }
            Load::Ready(view) => view.clone(),
        };
        let pages: Vec<_> = self
            .pages(&view, cx)
            .into_iter()
            .enumerate()
            .map(|(place, (page, name))| {
                let on = !searching && self.page == page;
                Button::new(("page", place))
                    .role(gpui_kit::Role::Tab)
                    .aria_selected(on)
                    .accessibility_label(name.clone())
                    .selected(on)
                    .justify_start()
                    .when(wide, |this| this.w_full())
                    .px(u(12.0))
                    .py(u(8.0))
                    .rounded(u(2.0))
                    .border_l_4()
                    .border_color(ink(if on { p.accent } else { p.card }))
                    .when(on, |this| this.bg(ink(p.raised)).font_weight(FontWeight::BOLD))
                    .text_size(u(15.5))
                    .line_height(u(21.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(ink(p.raised)))
                    .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
                    .on_click(
                        cx.listener(move |settings, _, window, cx| settings.go(page.clone(), window, cx)),
                    )
                    .child(silent(name))
            })
            .collect();
        let pages = div()
            .id("pages")
            .role(gpui_kit::Role::TabList)
            .aria_label(tr(cx, "nav.settings"))
            .flex()
            .gap(u(2.0))
            .map(|this| if wide { this.flex_col() } else { this.flex_wrap() })
            .children(pages);
        let search = field("search-settings", Some(Icon::Search), &self.search, window, cx);
        let content: AnyElement = if self.page == Page::Keys && !searching {
            any(self.keys.clone())
        } else {
            let content = self.content(&view, cx);
            any(scroll(
                "settings",
                &self.scroll.clone(),
                content.max_w(u(860.0)).px(u(10.0)),
            ))
        };
        frame.child(
            card(cx)
                .flex_1()
                .min_h_0()
                .map(|this| if wide { this.flex_row() } else { this })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(u(10.0))
                        .p(u(10.0))
                        .border_color(ink(p.rule))
                        .map(|this| {
                            if wide {
                                this.w(u(240.0)).h_full().border_r_1()
                            } else {
                                this.border_b_1()
                            }
                        })
                        .child(search)
                        .child(pages),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(content),
                ),
        )
    }
}
