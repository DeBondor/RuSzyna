// SPDX-License-Identifier: MPL-2.0
//! The first page: go on where one was, begin, or take a train from the board.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, FontWeight, ObjectFit, Role, ScrollHandle, SharedString, Subscription, Window,
    div, img,
};
use rsz_launcher_core::launcher::{Request, Response, SceneryRow, SceneryView};
use rsz_launcher_core::play::Session;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::text::Level;

use crate::answer;
use crate::ask::ask;
use crate::assets::{DUSK, Icon, MONO, MORNING};
use crate::desk::{Desk, News, Screen};
use crate::format;
use crate::load::{Load, Turn};
use crate::logic::drive::{Choice, ChosenTrain, scenery_title, train_title};
use crate::logic::{home, learn, saves};
use crate::screens::saves::Saves;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u, veil};
use crate::ui::states::{empty, failed, notice, waiting};
use crate::ui::{Kind, NARROW, any, button, card, faint, icon, room, scroll, silent, text, tinted, title};

/// A row of the board: a scenery, and more of it once it was looked at.
struct Row {
    of: SceneryRow,
    view: Option<SceneryView>,
}

/// The first page.
pub struct Home {
    desk: Entity<Desk>,
    board: Load<Vec<Row>>,
    /// The rows for the board while their trains are asked for, and how many answers are still to come.
    closer: (Vec<Row>, usize),
    first: Option<SceneryRow>,
    turn: Turn,
    scroll: ScrollHandle,
    saves: Entity<Saves>,
    _watching: Vec<Subscription>,
}

impl Home {
    /// Asks for the board when the content is known.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saves = cx.new(|cx| Saves::new(desk.clone(), window, cx));
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |home, _, news, cx| {
                if *news == News::ContentChanged {
                    home.load(cx);
                }
            }),
        ];
        let mut home = Self {
            desk,
            board: Load::Waiting,
            closer: (Vec::new(), 0),
            first: None,
            turn: Turn::default(),
            scroll: ScrollHandle::new(),
            saves,
            _watching: watching,
        };
        if home.desk.read(cx).library.ready().is_some() {
            home.load(cx);
        }
        home
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.board = Load::Waiting;
        let turn = self.turn.anew();
        let request = Request::Sceneries {
            search: String::new(),
            drivable: true,
        };
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |home, result, cx| {
                if !home.turn.is(turn) {
                    return;
                }
                match answer!(result, Response::Sceneries(rows) => rows) {
                    Ok(rows) => {
                        home.first = home::first_drive(&rows).cloned();
                        let picks = home::of_the_day(&rows, format::now() / 86_400);
                        let picks = picks.into_iter().map(|row| Row {
                            of: row.clone(),
                            view: None,
                        });
                        home.look_closer(picks.collect(), turn, cx);
                    }
                    Err(message) => home.board = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    /// Asks for the trains of the sceneries for the board. It is shown when they are all there, in the order of their times:
    /// rows which change places later would slip away from under the pointer.
    fn look_closer(&mut self, rows: Vec<Row>, turn: Turn, cx: &mut Context<Self>) {
        let files: Vec<String> = rows.iter().map(|row| row.of.file.clone()).collect();
        if files.is_empty() {
            self.board = Load::Ready(rows);
            return;
        }
        self.closer = (rows, files.len());
        for (place, file) in files.into_iter().enumerate() {
            ask(
                &self.desk.read(cx).backend(),
                Request::Scenery { file },
                cx,
                move |home, result, cx| {
                    if !home.turn.is(turn) {
                        return;
                    }
                    let (rows, missing) = &mut home.closer;
                    // a row which can't be read keeps its name
                    if let (Some(row), Ok(Response::Scenery(view))) = (rows.get_mut(place), result) {
                        row.view = Some(*view);
                    }
                    *missing -= 1;
                    if *missing == 0 {
                        let mut rows = std::mem::take(rows);
                        rows.sort_by_key(|row| home::order(row.view.as_ref()));
                        home.board = Load::Ready(rows);
                        cx.notify();
                    }
                },
            );
        }
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            if let Some(last) = desk.memory.last.clone() {
                let mut start = last.start;
                start.safe_mode = desk.choice.safe_mode;
                desk.play(start, last.scenery, last.train, cx);
            }
        });
    }

    /// Sets off at once with the scenery for the first drive and its first train.
    fn first_drive(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.first.clone() else {
            return;
        };
        let request = Request::Scenery {
            file: row.file.clone(),
        };
        ask(&self.desk.read(cx).backend(), request, cx, |home, result, cx| {
            home.desk.update(
                cx,
                |desk, cx| match answer!(result, Response::Scenery(view) => view) {
                    Ok(view) => {
                        let mut choice = chosen(&view, cx);
                        choice.safe_mode = desk.choice.safe_mode;
                        let titles = choice.titles(look(cx).language);
                        if let Some(start) = choice.start(Session::Alone) {
                            desk.play(start, titles.0, titles.1, cx);
                        }
                    }
                    Err(message) => desk.tell_failure(&message, cx),
                },
            );
        });
    }

    /// Takes a row of the board to the screen where a drive is chosen.
    fn take(&mut self, place: usize, cx: &mut Context<Self>) {
        let Some(row) = self.board.ready().and_then(|rows| rows.get(place)) else {
            return;
        };
        let (of, view) = (row.of.clone(), row.view.clone());
        self.desk.update(cx, |desk, cx| {
            desk.choice.take_scenery(&of.file, &of.title);
            if let Some(view) = view {
                desk.choice.train = chosen(&view, cx).train;
            }
            desk.go(Screen::Drive, cx);
        });
    }

    fn hero(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let look = look(cx);
        let p = look.palette;
        let desk = self.desk.read(cx);
        let last = desk.memory.last.clone();
        let can_play = desk.state.ready().is_some_and(|state| state.can_play);
        let playing = desk.is_playing();
        let short = crate::ui::height(window, cx) < 560.0;
        let height = if short { 236.0 } else { 286.0 };
        // a drive one can go on with goes before one which can only be begun again
        let saved = saves::newest(&desk.saves, last.as_ref().map(|last| last.at)).cloned();
        let of_saved = saved.as_ref().map(|save| {
            let words = saves::name(save).unwrap_or_else(|| saves::scenery(save));
            let (today, yesterday) = (tr(cx, "today"), tr(cx, "yesterday"));
            let about = saves::about(save, format::now(), look.language, &today, &yesterday);
            // the scenery stands above already when the drive has no name
            let about = match about.strip_prefix(&format!("{words} · ")) {
                Some(rest) => rest.to_owned(),
                None => about,
            };
            (tr(cx, "home.saved"), words, about)
        });
        let of_last = || match (&last, &self.first) {
            (Some(last), _) => (tr(cx, "home.last"), last.scenery.clone(), last.train.clone()),
            (None, Some(first)) => (
                tr(cx, "home.first"),
                scenery_title(&first.file, &first.title, look.language),
                tr(cx, "home.first.about").to_string(),
            ),
            (None, None) => (
                tr(cx, "home.welcome"),
                tr(cx, "home.nothing").to_string(),
                String::new(),
            ),
        };
        let (over, words, about) = of_saved.unwrap_or_else(of_last);
        let go = if saved.is_some() {
            Some(("continue", tr(cx, "home.saved.go")))
        } else if last.is_some() {
            Some(("continue", tr(cx, "home.continue")))
        } else {
            self.first
                .is_some()
                .then(|| ("first-drive", tr(cx, "home.first.go")))
        };
        let go = go.map(|(id, words)| {
            large(id, words, cx)
                .disabled(!can_play || playing)
                .on_click(cx.listener(move |home, _, _, cx| {
                    if let Some(save) = &saved {
                        let id = save.id.clone();
                        home.desk.update(cx, |desk, cx| desk.go_on(id, cx));
                    } else if last.is_some() {
                        home.go_on(cx)
                    } else {
                        home.first_drive(cx)
                    }
                }))
        });
        let second = (desk.memory.last.is_some() && self.first.is_some()).then(|| {
            button(
                "other-drive",
                Kind::Plain,
                Some(Icon::Drive),
                tr(cx, "home.other"),
                cx,
            )
            .on_click(
                cx.listener(|home, _, _, cx| home.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx))),
            )
        });
        div()
            .relative()
            .flex_none()
            .h(u(height))
            .overflow_hidden()
            .rounded(u(4.0))
            .bg(ink(p.sign))
            .child(
                img(if look.dark { DUSK } else { MORNING })
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                // the words stand on a sheet, so that they are read on any sky
                div()
                    .absolute()
                    .left(u(20.0))
                    .bottom(u(20.0))
                    // beside the signal, unless there is no room for a second line of buttons
                    .w(u(if room(window, cx) < 1120.0 && !short {
                        352.0
                    } else {
                        440.0
                    }))
                    .flex()
                    .flex_col()
                    .gap(u(4.0))
                    .p(u(18.0))
                    .rounded(u(4.0))
                    .bg(veil(p.card, 0.96))
                    .child(
                        div()
                            .text_size(u(14.0))
                            .line_height(u(18.0))
                            .text_color(ink(p.faint))
                            .child(text(over)),
                    )
                    .child(
                        div()
                            .text_size(u(25.0))
                            .line_height(u(31.0))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2)
                            .child(text(words)),
                    )
                    .when(!about.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(u(15.0))
                                .line_height(u(20.0))
                                .text_color(ink(p.faint))
                                .line_clamp(2)
                                .child(text(about)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(u(10.0))
                            .pt(u(10.0))
                            .children(go)
                            .children(second),
                    ),
            )
    }

    fn board(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let desk = self.desk.read(cx);
        // the head of the poster with the departures, which is yellow at every Polish station
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .px(u(14.0))
            .py(u(7.0))
            .bg(ink(p.accent))
            .text_color(ink(p.on_accent))
            .child(
                div()
                    .text_size(u(20.0))
                    .line_height(u(26.0))
                    .font_weight(FontWeight::BOLD)
                    .child(text(tr(cx, "home.board"))),
            )
            .child(
                div()
                    .text_size(u(14.0))
                    .line_height(u(19.0))
                    .child(text(tr(cx, "home.board.about"))),
            );
        let no_game = desk.state.ready().is_some_and(|state| state.game.is_none());
        let body = if no_game {
            let choose = button(
                "find-game",
                Kind::Plain,
                Some(Icon::Folder),
                tr(cx, "nogame.find"),
                cx,
            )
            .on_click(
                cx.listener(|home, _, _, cx| home.desk.update(cx, |desk, cx| desk.go(Screen::Settings, cx))),
            );
            any(empty(
                Icon::Folder,
                tr(cx, "nogame.title"),
                tr(cx, "nogame.about"),
                Some(choose),
                cx,
            ))
        } else {
            match (&desk.library, &self.board) {
                (Load::Failed(message), _) => {
                    let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                        .on_click(cx.listener(|home, _, _, cx| {
                            home.desk.update(cx, |desk, cx| desk.read_library(true, cx))
                        }));
                    any(failed(message, Some(again), cx))
                }
                (Load::Waiting, _) => any(waiting(tr(cx, "library.reading"), desk.reading.as_ref(), cx)),
                (_, Load::Waiting) => any(waiting(tr(cx, "library.reading"), None, cx)),
                (_, Load::Failed(message)) => {
                    let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                        .on_click(cx.listener(|home, _, _, cx| home.load(cx)));
                    any(failed(message, Some(again), cx))
                }
                (_, Load::Ready(rows)) if rows.is_empty() => any(empty(
                    Icon::Clock,
                    tr(cx, "home.empty"),
                    tr(cx, "home.empty.about"),
                    None,
                    cx,
                )),
                (_, Load::Ready(rows)) => {
                    let rows: Vec<_> = rows
                        .iter()
                        .enumerate()
                        .map(|(place, row)| departure(place, row, cx))
                        .collect();
                    any(div()
                        .flex()
                        .flex_col()
                        .children(rows.into_iter().enumerate().map(|(place, row)| {
                            row.on_click(cx.listener(move |home, _, _, cx| home.take(place, cx)))
                        })))
                }
            }
        };
        card(cx)
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .child(head)
            .child(body)
    }

    /// What went wrong the last time or will keep the next drive from starting. It stands above everything one could begin.
    fn warnings(&self, cx: &mut Context<Self>) -> Option<Div> {
        let desk = self.desk.read(cx);
        let state = desk.state.ready();
        let crash = state.is_some_and(|state| state.crash.is_some());
        let cannot_play = state.is_some_and(|state| !state.can_play);
        let safe = desk.choice.safe_mode != SafeMode::Off;
        (crash || cannot_play || safe).then(|| {
            card(cx)
                .p(u(14.0))
                .gap(u(10.0))
                .when(cannot_play, |this| {
                    this.child(div().id("no-program").child(notice(
                        Level::Warning,
                        tr(cx, "home.no_program"),
                        cx,
                    )))
                })
                .when(crash, |this| {
                    this.child(
                        div()
                            .id("crash")
                            .child(notice(Level::Warning, tr(cx, "home.crash"), cx)),
                    )
                })
                .when(safe, |this| {
                    this.child(
                        div()
                            .id("safe")
                            .child(notice(Level::Note, tr(cx, "home.safe"), cx)),
                    )
                })
                .when(crash || safe, |this| {
                    this.child(
                        button(
                            "to-help",
                            Kind::Plain,
                            Some(Icon::Help),
                            tr(cx, "home.to_help"),
                            cx,
                        )
                        .on_click(cx.listener(|home, _, _, cx| {
                            home.desk.update(cx, |desk, cx| desk.go(Screen::Help, cx));
                        })),
                    )
                })
        })
    }

    fn beside(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let desk = self.desk.read(cx);
        let state = desk.state.ready();
        let read = learn::done(&desk.memory.lessons);
        let next = learn::next(&desk.memory.lessons);
        let version = state
            .and_then(|state| state.game.as_ref())
            .and_then(|game| game.version.clone());
        let has_game = state.is_some_and(|state| state.game.is_some());
        // without a game there is nothing to count
        let library = desk
            .library
            .ready()
            .map(|library| (library.sceneries, library.skins))
            .filter(|_| has_game);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(u(14.0))
            .child(
                card(cx)
                    .p(u(14.0))
                    .gap(u(10.0))
                    .child(title(tr(cx, "home.lesson"), cx))
                    .child(match next {
                        Some(lesson) => div()
                            .flex()
                            .flex_col()
                            .gap(u(3.0))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_size(u(16.0))
                                    .line_height(u(21.0))
                                    .child(text(tr(cx, lesson.title))),
                            )
                            .child(faint(tr(cx, lesson.about), cx)),
                        None => faint(tr(cx, "learn.all"), cx),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_start()
                            .gap(u(8.0))
                            .child(
                                button(
                                    "to-lessons",
                                    Kind::Plain,
                                    Some(Icon::Learn),
                                    tr(cx, "home.lesson.go"),
                                    cx,
                                )
                                .on_click(cx.listener(|home, _, _, cx| {
                                    home.desk.update(cx, |desk, cx| desk.go(Screen::Learn, cx));
                                })),
                            )
                            .child(faint(
                                trf(
                                    cx,
                                    "learn.done",
                                    &[
                                        ("done", &read.to_string()),
                                        ("all", &learn::LESSONS.len().to_string()),
                                    ],
                                ),
                                cx,
                            )),
                    ),
            )
            .children(library.map(|(sceneries, vehicles)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(u(2.0))
                    .px(u(4.0))
                    .text_color(ink(p.faint))
                    .child(faint(
                        format!(
                            "{}, {}",
                            trn(cx, "count.sceneries", sceneries),
                            trn(cx, "count.vehicles", vehicles)
                        ),
                        cx,
                    ))
                    .children(
                        version.map(|version| faint(trf(cx, "home.game", &[("version", &version)]), cx)),
                    )
            }))
    }
}

/// The choice of a scenery with the train of it which is the first to take.
fn chosen(view: &SceneryView, cx: &App) -> Choice {
    let mut choice = Choice::default();
    choice.take_scenery(&view.file, &view.title);
    choice.train = home::train_of(view).map(|train| ChosenTrain {
        place: Some(rsz_launcher_core::train::TrainPlace {
            file: train.train.file.clone(),
            lines: train.train.lines,
        }),
        title: train_title(train, look(cx).language),
    });
    choice
}

/// The one large button of a page.
pub fn large(id: &'static str, words: SharedString, cx: &App) -> Button {
    button(id, Kind::Go, None, words, cx)
        .min_h(u(50.0))
        .px(u(24.0))
        .gap(u(12.0))
        .text_size(u(19.0))
        .line_height(u(25.0))
        .child(tinted(Icon::Right, 18.0))
}

/// A line of the board: when, what, and where.
fn departure(place: usize, row: &Row, cx: &App) -> Button {
    let look = look(cx);
    let p = look.palette;
    let scenery = scenery_title(&row.of.file, &row.of.title, look.language);
    let train = row
        .view
        .as_ref()
        .and_then(home::train_of)
        .map(|train| train_title(train, look.language));
    let time = row
        .view
        .as_ref()
        .and_then(home::begins)
        .unwrap_or_else(|| "–".to_owned());
    let new = row.of.addon.is_some();
    let said = format!("{time}, {scenery}, {}", train.clone().unwrap_or_default());
    Button::new(("departure", place))
        .accessibility_label(said)
        .w_full()
        .justify_start()
        .gap(u(14.0))
        .px(u(14.0))
        .py(u(8.0))
        .border_b_1()
        .border_color(ink(p.rule))
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.raised)))
        .focus_visible(move |style| style.bg(ink(p.sign)).text_color(ink(p.on_sign)))
        .child(
            div()
                .flex_none()
                .w(u(62.0))
                .font_family(MONO)
                .text_size(u(19.0))
                .line_height(u(24.0))
                .child(silent(time)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(u(16.0))
                        .line_height(u(21.0))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(silent(scenery)),
                )
                .child(
                    div()
                        .text_size(u(14.0))
                        .line_height(u(19.0))
                        .truncate()
                        .opacity(0.86)
                        .child(silent(train.unwrap_or_else(|| " ".to_owned()))),
                ),
        )
        .when(new, |this| {
            this.child(
                div()
                    .flex_none()
                    .text_size(u(13.0))
                    .child(silent(tr(cx, "home.addon"))),
            )
        })
        .child(icon(Icon::Right, 16.0).text_color(ink(p.faint)))
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = room(window, cx);
        let narrow = room < NARROW;
        let name = self
            .desk
            .read(cx)
            .state
            .ready()
            .map(|state| state.player.name.trim().to_owned());
        let name = name.filter(|name| !name.is_empty());
        let hello = match name {
            Some(name) => trf(cx, "home.hello", &[("name", &name)]),
            None => tr(cx, "home.welcome"),
        };
        div()
            .id("home")
            .role(Role::Region)
            .aria_label(hello)
            .flex()
            .size_full()
            .child(scroll(
                "home-scroll",
                &self.scroll.clone(),
                div()
                    .flex()
                    .flex_col()
                    .gap(u(16.0))
                    .p(u(9.0))
                    .child(self.hero(window, cx))
                    .children(self.warnings(cx))
                    .child(self.saves.clone())
                    .child(
                        div()
                            .flex()
                            .gap(u(16.0))
                            .when(narrow, |this| this.flex_col())
                            .child(self.board(cx))
                            .child(self.beside(cx).when(!narrow, |this| this.w(u(286.0)))),
                    ),
            ))
    }
}
