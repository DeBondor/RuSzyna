// SPDX-License-Identifier: MPL-2.0
//! The first start: five stops on a line, from the language to the first drive.

use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, Entity, FontWeight, ObjectFit, Role, ScrollHandle, SharedString, Subscription, Window, div,
    img,
};
use rsz_launcher_core::find::{Found, Source};
use rsz_launcher_core::launcher::{HardwareView, Request, Response, SceneryRow};
use rsz_launcher_core::play::Session;
use rsz_launcher_core::settings::Experience;
use rsz_launcher_core::text::{Language, Level};

use crate::answer;
use crate::ask::ask;
use crate::assets::{DUSK, Icon, LOGO, MORNING};
use crate::desk::{Desk, News, Screen};
use crate::load::Load;
use crate::logic::drive::{Choice, ChosenTrain, scenery_title, train_title, trains_to_drive};
use crate::logic::first::{Answers, Health, Stop, choice, health};
use crate::logic::home::first_drive;
use crate::screens::help::computer;
use crate::screens::home::large;
use crate::screens::settings::{choose_game, take_game};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::answer as option;
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, button, card, faint, icon, room, scroll, silent, text, tinted, wrap};

/// The first start.
pub struct First {
    desk: Entity<Desk>,
    answers: Answers,
    games: Load<Vec<Found>>,
    hardware: Load<Box<HardwareView>>,
    drive: Load<Option<SceneryRow>>,
    /// The end was sent, and the window waits for the new state.
    leaving: bool,
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl First {
    /// Begins with what takes a while.
    pub fn new(desk: Entity<Desk>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |first, _, news, cx| {
                if *news == News::ContentChanged {
                    first.look_for_drive(cx);
                }
            }),
        ];
        let mut first = Self {
            answers: Answers {
                language: choice(look(cx).language),
                ..Answers::default()
            },
            desk,
            games: Load::Waiting,
            hardware: Load::Waiting,
            drive: Load::Waiting,
            leaving: false,
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        first.look_for_games(cx);
        ask(
            &first.desk.read(cx).backend(),
            Request::Hardware {},
            cx,
            |first, result, cx| {
                first.hardware = answer!(result, Response::Hardware(hardware) => hardware).into();
                cx.notify();
            },
        );
        if first.desk.read(cx).library.ready().is_some() {
            first.look_for_drive(cx);
        }
        first
    }

    fn look_for_games(&mut self, cx: &mut Context<Self>) {
        self.games = Load::Waiting;
        ask(
            &self.desk.read(cx).backend(),
            Request::FindGames {},
            cx,
            |first, result, cx| {
                first.games = answer!(result, Response::Games(games) => games).into();
                // one which can be used is taken at once: there is nothing to choose
                let none = first
                    .desk
                    .read(cx)
                    .state
                    .ready()
                    .is_some_and(|state| state.game.is_none());
                let usable = first
                    .games
                    .ready()
                    .and_then(|games| games.iter().find(|game| game.check.is_usable()));
                if let (true, Some(game)) = (none, usable) {
                    let root = game.root.clone();
                    first.desk.update(cx, |desk, cx| take_game(desk, root, cx));
                }
                cx.notify();
            },
        );
    }

    fn look_for_drive(&mut self, cx: &mut Context<Self>) {
        let request = Request::Sceneries {
            search: String::new(),
            drivable: true,
        };
        ask(&self.desk.read(cx).backend(), request, cx, |first, result, cx| {
            let rows = answer!(result, Response::Sceneries(rows) => rows);
            first.drive = rows.map(|rows| first_drive(&rows).cloned()).into();
            cx.notify();
        });
    }

    /// Speaks the other language at once; the settings hear of it at the end.
    fn speak(&mut self, language: Language, cx: &mut Context<Self>) {
        self.answers.language = choice(language);
        let request = Request::ChangeSetting {
            id: "general.language".to_owned(),
            value: if language == Language::Polish {
                "pl".into()
            } else {
                "en".into()
            },
        };
        ask(&self.desk.read(cx).backend(), request, cx, |first, result, cx| {
            first.desk.update(cx, |desk, cx| {
                if let Ok(Response::Settings(settings)) = result {
                    desk.take_settings(Load::Ready(settings), cx);
                }
                desk.ask_state(cx);
            });
        });
        cx.notify();
    }

    fn go(&mut self, stop: Option<Stop>, cx: &mut Context<Self>) {
        if let Some(stop) = stop {
            self.answers.stop = stop;
            self.scroll.set_offset(gpui_kit::Point::default());
            cx.notify();
        }
    }

    /// Ends the first start, and begins the first drive if the player wants to.
    fn leave(&mut self, drive: bool, cx: &mut Context<Self>) {
        self.leaving = true;
        let request = Request::Begin {
            language: self.answers.language,
            experience: self.answers.experience.unwrap_or(Experience::FirstTime),
        };
        let row = self.drive.ready().cloned().flatten().filter(|_| drive);
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |first, result, cx| {
                first.leaving = false;
                match answer!(result, Response::State(state) => *state) {
                    Ok(state) => {
                        first.desk.update(cx, |desk, cx| {
                            desk.go(Screen::Home, cx);
                            desk.take_state(Load::Ready(state), cx);
                            desk.ask_settings(cx);
                        });
                        if let Some(row) = row {
                            first.set_off(row, cx);
                        }
                    }
                    Err(message) => first.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx)),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn set_off(&mut self, row: SceneryRow, cx: &mut Context<Self>) {
        // the desk asks, as this view goes away with the first start
        self.desk.update(cx, |desk, cx| {
            ask(
                &desk.backend(),
                Request::Scenery { file: row.file },
                cx,
                |desk, result, cx| match answer!(result, Response::Scenery(view) => view) {
                    Ok(view) => {
                        let language = look(cx).language;
                        let mut choice = Choice {
                            safe_mode: desk.choice.safe_mode,
                            ..Choice::default()
                        };
                        choice.take_scenery(&view.file, &view.title);
                        choice.train = trains_to_drive(&view.trains).first().map(|train| ChosenTrain {
                            place: Some(rsz_launcher_core::train::TrainPlace {
                                file: train.train.file.clone(),
                                lines: train.train.lines,
                            }),
                            title: train_title(train, language),
                        });
                        let titles = choice.titles(language);
                        if let Some(start) = choice.start(Session::Alone) {
                            desk.play(start, titles.0, titles.1, cx);
                        }
                    }
                    Err(message) => desk.tell_failure(&message, cx),
                },
            );
        });
    }

    /// The line with the stops, those behind and those ahead.
    fn line(&self, wide: bool, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let stops = Stop::ALL.iter().enumerate().map(|(place, stop)| {
            let (on, behind) = (*stop == self.answers.stop, *stop < self.answers.stop);
            let disc = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(22.0))
                .rounded_full()
                .border_2()
                .border_color(ink(p.on_sign))
                .bg(ink(if on { p.accent } else { p.sign }))
                .when(behind, |this| {
                    this.child(icon(Icon::Check, 12.0).text_color(ink(p.on_sign)))
                });
            div()
                .id(("stop", place))
                .role(Role::ListItem)
                .when(on, |this| {
                    this.aria_label(trf(cx, "first.here", &[("name", &tr(cx, stop.name()))]))
                })
                .flex()
                .items_center()
                .gap(u(8.0))
                .child(disc)
                .when(wide || on, |this| {
                    this.child(
                        div()
                            .text_size(u(14.5))
                            .line_height(u(20.0))
                            .text_color(ink(if on { p.on_sign } else { p.on_sign_faint }))
                            .when(on, |this| this.font_weight(FontWeight::BOLD))
                            .child(text(tr(cx, stop.name()))),
                    )
                })
        });
        // the rail between two stops, which is brighter where one has come by
        let mut parts = Vec::new();
        for (place, stop) in stops.enumerate() {
            if place > 0 {
                let behind = Stop::ALL[place] <= self.answers.stop;
                parts.push(
                    div()
                        .flex_1()
                        .min_w(u(10.0))
                        .h(u(2.0))
                        .bg(ink(if behind { p.on_sign } else { p.on_sign_faint }))
                        .into_any_element(),
                );
            }
            parts.push(stop.into_any_element());
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(12.0))
            .px(u(20.0))
            .py(u(12.0))
            .bg(ink(p.sign))
            .children(parts)
    }

    fn title(key: &'static str, about: SharedString, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(u(6.0))
            .child(
                div()
                    .id("question")
                    .role(Role::Heading)
                    .text_size(u(25.0))
                    .line_height(u(32.0))
                    .font_weight(FontWeight::BOLD)
                    .child(text(tr(cx, key))),
            )
            .child(div().text_size(u(15.5)).line_height(u(22.0)).child(text(about)))
    }

    fn language(&self, cx: &mut Context<Self>) -> Div {
        let now = look(cx).language;
        // each language is written in itself, so that it is found by whoever speaks it
        let languages = [
            (
                Language::Polish,
                "Polski",
                "Napisy, podpowiedzi i lekcje po polsku.",
            ),
            (
                Language::English,
                "English",
                "Texts, hints and lessons in English.",
            ),
        ];
        let rows = languages
            .into_iter()
            .enumerate()
            .map(|(place, (language, name, about))| {
                option(
                    ("language", place),
                    name.into(),
                    about.into(),
                    language == now,
                    cx,
                )
                .on_click(cx.listener(move |first, _, _, cx| first.speak(language, cx)))
            });
        Self::title("first.language.title", tr(cx, "first.language.about"), cx).child(
            div()
                .flex()
                .flex_col()
                .gap(u(10.0))
                .pt(u(10.0))
                .children(rows.collect::<Vec<_>>()),
        )
    }

    fn game(&self, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let state = self.desk.read(cx).state.ready();
        let chosen = state
            .and_then(|state| state.game.as_ref())
            .map(|game| game.found.root.clone());
        // one the player has pointed at isn't among those which were found
        let pointed_at = state
            .and_then(|state| state.game.as_ref())
            .map(|game| game.found.clone());
        let body = match &self.games {
            Load::Waiting => div().child(bar(tr(cx, "first.game.looking"), None, cx)),
            Load::Failed(message) => div().child(notice(Level::Fault, message.text(language).to_owned(), cx)),
            Load::Ready(games) => {
                let mut games = games.clone();
                if let Some(own) = pointed_at.filter(|own| games.iter().all(|game| game.root != own.root)) {
                    games.insert(0, own);
                }
                let none = games.is_empty();
                let rows: Vec<_> = games
                    .iter()
                    .enumerate()
                    .map(|(place, game)| {
                        let source = tr(cx, source_name(game.source));
                        let count = trn(cx, "count.sceneries", game.check.sceneries);
                        let state = match health(game) {
                            Health::Good => tr(cx, "first.game.good"),
                            Health::Lacking => tr(cx, "first.game.lacking"),
                            Health::Broken => tr(cx, "first.game.broken"),
                        };
                        let root = game.root.clone();
                        let on = chosen.as_ref() == Some(&game.root);
                        div()
                            .flex()
                            .flex_col()
                            .gap(u(6.0))
                            .child(
                                option(
                                    ("game", place),
                                    game.root.display().to_string().into(),
                                    format!("{source} · {count} · {state}").into(),
                                    on,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |first, _, _, cx| {
                                        let root = root.clone();
                                        first.desk.update(cx, |desk, cx| take_game(desk, root, cx));
                                    },
                                )),
                            )
                            .when(on, |this| {
                                this.children(
                                    notices("findings", &game.check.findings, cx)
                                        .map(|notices| notices.px(u(14.0))),
                                )
                            })
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(u(10.0))
                    .when(none, |this| {
                        this.child(notice(Level::Warning, tr(cx, "first.game.none"), cx))
                    })
                    .children(rows)
            }
        };
        let without = chosen.is_none() && !self.games.is_waiting();
        Self::title("first.game.title", tr(cx, "first.game.about"), cx)
            .child(div().pt(u(10.0)).child(body))
            .child(
                wrap(8.0)
                    .pt(u(4.0))
                    .child(
                        button(
                            "point",
                            Kind::Plain,
                            Some(Icon::Folder),
                            tr(cx, "settings.choose_game"),
                            cx,
                        )
                        .on_click(cx.listener(|first, _, _, cx| choose_game(&first.desk, cx))),
                    )
                    .child(
                        button(
                            "find-again",
                            Kind::Plain,
                            Some(Icon::Reload),
                            tr(cx, "first.game.again"),
                            cx,
                        )
                        .disabled(self.games.is_waiting())
                        .on_click(cx.listener(|first, _, _, cx| first.look_for_games(cx))),
                    ),
            )
            .when(without, |this| {
                this.child(faint(tr(cx, "first.game.without"), cx).text_color(ink(p.faint)))
            })
    }

    fn experience(&self, cx: &mut Context<Self>) -> Div {
        let all = [
            (Experience::FirstTime, "first.new", "first.new.about"),
            (Experience::PlayedALittle, "first.little", "first.little.about"),
            (Experience::KnowMyWay, "first.much", "first.much.about"),
        ];
        let rows = all
            .into_iter()
            .enumerate()
            .map(|(place, (experience, name, about))| {
                let on = self.answers.experience == Some(experience);
                option(("experience", place), tr(cx, name), tr(cx, about), on, cx).on_click(cx.listener(
                    move |first, _, _, cx| {
                        first.answers.experience = Some(experience);
                        cx.notify();
                    },
                ))
            });
        Self::title("first.experience.title", tr(cx, "first.experience.about"), cx).child(
            div()
                .flex()
                .flex_col()
                .gap(u(10.0))
                .pt(u(10.0))
                .children(rows.collect::<Vec<_>>()),
        )
    }

    fn graphics(&self, cx: &mut Context<Self>) -> Div {
        Self::title("first.graphics.title", tr(cx, "first.graphics.about"), cx)
            .child(div().pt(u(10.0)).child(computer(&self.hardware, cx)))
    }

    fn departure(&self, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let desk = self.desk.read(cx);
        let can = desk.state.ready().is_some_and(|state| state.can_play);
        let no_game = desk.state.ready().is_some_and(|state| state.game.is_none());
        let reading = desk.library.is_waiting() && !no_game;
        let row = self.drive.ready().cloned().flatten();
        let about = match &row {
            Some(row) => trf(
                cx,
                "first.departure.about",
                &[("scenery", &scenery_title(&row.file, &row.title, language))],
            ),
            None if reading => tr(cx, "first.departure.reading"),
            None => tr(cx, "first.departure.nothing"),
        };
        let ready = row.is_some() && can && !self.leaving;
        let progress = reading.then(|| bar(tr(cx, "library.reading"), desk.reading.as_ref(), cx));
        Self::title("first.departure.title", about, cx)
            .children(progress)
            .when(!can, |this| {
                this.child(notice(Level::Warning, tr(cx, "home.no_program"), cx))
            })
            .child(
                wrap(12.0)
                    .pt(u(12.0))
                    .child(
                        large("set-off", tr(cx, "home.first.go"), cx)
                            .disabled(!ready)
                            .on_click(cx.listener(|first, _, _, cx| first.leave(true, cx))),
                    )
                    .child(
                        button("look-round", Kind::Plain, None, tr(cx, "first.look_round"), cx)
                            .disabled(self.leaving)
                            .on_click(cx.listener(|first, _, _, cx| first.leave(false, cx))),
                    ),
            )
    }
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Steam => "source.steam",
        Source::Epic => "source.epic",
        Source::Gog => "source.gog",
        Source::Folder => "source.folder",
        Source::Chosen => "source.chosen",
    }
}

impl Render for First {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = look(cx);
        let p = look.palette;
        let wide = room(window, cx) >= 1000.0;
        let low = f32::from(window.viewport_size().height) / look.scale < 600.0;
        let body = match self.answers.stop {
            Stop::Language => self.language(cx),
            Stop::Game => self.game(cx),
            Stop::Experience => self.experience(cx),
            Stop::Graphics => self.graphics(cx),
            Stop::Departure => self.departure(cx),
        };
        let last = self.answers.stop == Stop::Departure;
        let next = button("go-on", Kind::Go, None, tr(cx, "first.next"), cx)
            .disabled(!self.answers.can_go_on())
            .on_click(cx.listener(|first, _, _, cx| first.go(first.answers.stop.next(), cx)))
            .child(tinted(Icon::Right, 16.0));
        let back = button("go-back", Kind::Plain, Some(Icon::Left), tr(cx, "first.back"), cx)
            .disabled(self.answers.stop.back().is_none())
            .on_click(cx.listener(|first, _, _, cx| first.go(first.answers.stop.back(), cx)));
        let form = card(cx)
            .w(u(820.0))
            .max_w_full()
            .max_h_full()
            .overflow_hidden()
            .border_color(ink(p.edge))
            .shadow_xl()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(12.0))
                    .px(u(20.0))
                    .py(u(12.0))
                    .child(img(LOGO).size(u(34.0)))
                    .child(
                        div()
                            .text_size(u(20.0))
                            .line_height(u(26.0))
                            .font_weight(FontWeight::BOLD)
                            .child(silent(tr(cx, "app.name"))),
                    ),
            )
            .child(self.line(wide, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h(u(if low { 270.0 } else { 390.0 }))
                    .flex_shrink_1()
                    .min_h_0()
                    .child(scroll(
                        "question-page",
                        &self.scroll.clone(),
                        body.gap(u(10.0)).p(u(16.0)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_between()
                    .gap(u(12.0))
                    .px(u(20.0))
                    .py(u(14.0))
                    .border_t_1()
                    .border_color(ink(p.rule))
                    .child(back)
                    .when(!last, |this| this.child(next)),
            );
        div()
            .id("first")
            .relative()
            .size_full()
            .child(
                img(if look.dark { DUSK } else { MORNING })
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(u(20.0))
                    .child(form),
            )
    }
}
