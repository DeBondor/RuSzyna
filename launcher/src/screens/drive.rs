// SPDX-License-Identifier: MPL-2.0
//! Choosing a drive: the board of departures on the left, and beside it the duty with its picture, its train and its timetable. How it
//! begins stands at the foot.

mod departure;
mod details;
mod graph;

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, ScrollHandle, ScrollStrategy, SharedString,
    Subscription, UniformListScrollHandle, Window, div,
};
use rsz_launcher_core::launcher::{DutyKind, Request, Response, SceneryView};
use rsz_scenery::timetable::Timetable;

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, Dialog, News, Screen};
use crate::load::Load;
use crate::logic::board::{Board, Filter, Row};
use crate::logic::drive::scenery_title;

use crate::stage::photograph::Place;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::segments;
use crate::ui::duty;
use crate::ui::input::{field, search_state};
use crate::ui::letters::Letters as _;
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, waiting};

use crate::ui::{Kind, any, button, page, silent};

pub use departure::{Departure, SAFE_MODES, safe_mode_name};

/// Where the picture of this page is, in a window of this size.
pub fn picture(size: (f32, f32)) -> Place {
    page::picture(size, true, departure::FOOT)
}

/// Choosing a drive.
pub struct Drive {
    desk: Entity<Desk>,
    search: Entity<InputState>,
    filter: Filter,
    rows: Rc<Vec<Row>>,
    /// What the scenery of the chosen duty tells besides.
    view: Option<(String, Load<Box<SceneryView>>)>,
    timetable: Option<(String, Load<Box<Timetable>>)>,
    departure: Entity<Departure>,
    /// With little room the board gives way to the duty which was chosen.
    looking: bool,
    /// All other trains of the scenery are listed, not only the first of them.
    all_others: bool,
    list: (FocusHandle, UniformListScrollHandle),
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Drive {
    /// Shows the board when it is there.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_state(tr(cx, "drive.search"), window, cx);
        let words = tr(cx, "drive.search.words");
        search.update(cx, |state, cx| state.set_placeholder(words, window, cx));
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |drive, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    drive.filter.words = drive.search.read(cx).value().trim().to_owned();
                    drive.sort_out(cx);
                }
            }),
            cx.subscribe(&desk, |drive, _, news, cx| match news {
                News::BoardChanged => {
                    drive.sort_out(cx);
                    drive.follow(true, cx);
                }
                // another page may have chosen another duty
                News::Went(Screen::Drive) => drive.follow(true, cx),
                _ => {}
            }),
        ];
        let departure = cx.new(|cx| Departure::new(desk.clone(), window, cx));
        let mut drive = Self {
            desk,
            search,
            filter: Filter::default(),
            rows: Rc::default(),
            view: None,
            timetable: None,
            departure,
            looking: false,
            all_others: false,
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        drive.sort_out(cx);
        drive.follow(true, cx);
        drive
    }

    fn board(&self, cx: &App) -> Option<Arc<Board>> {
        self.desk.read(cx).board.ready().cloned()
    }

    fn sort_out(&mut self, cx: &mut Context<Self>) {
        let language = look(cx).language;
        self.rows = self
            .board(cx)
            .map(|board| Rc::new(board.rows(&self.filter, language)))
            .unwrap_or_default();
        self.list.1.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// The row of what is chosen.
    fn chosen(&self, cx: &App) -> Option<usize> {
        let desk = self.desk.read(cx);
        let board = desk.board.ready()?;
        let place = desk.choice.train.as_ref().and_then(|train| train.place.as_ref());
        if let Some(place) = place.and_then(|place| board.find(place)) {
            return self.rows.iter().position(|row| *row == Row::Duty(place));
        }
        let (file, _) = desk.choice.scenery.as_ref()?;
        self.rows.iter().position(|row| match row {
            Row::Scenery(place) => board.sceneries.get(*place).is_some_and(|row| row.file == *file),
            _ => false,
        })
    }

    fn pick(&mut self, place: usize, cx: &mut Context<Self>) {
        match self.rows.get(place).cloned() {
            Some(Row::Duty(place)) => self.take(place, cx),
            Some(Row::Scenery(place)) => {
                let row = self
                    .board(cx)
                    .and_then(|board| board.sceneries.get(place).cloned());
                if let Some(row) = row {
                    self.desk.update(cx, |desk, cx| {
                        desk.choice.take_scenery(&row.file, &row.title);
                        desk.show_choice(cx);
                        cx.notify();
                    });
                }
                self.looking = true;
                self.follow(false, cx);
            }
            Some(Row::Line(_)) | None => {}
        }
    }

    /// Chooses a duty of the board.
    fn take(&mut self, place: usize, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| desk.take_duty(place, cx));
        self.looking = true;
        self.follow(false, cx);
    }

    /// Shows what is chosen: its train, and what its scenery and its timetable tell. Without a choice it is the next departure.
    fn follow(&mut self, came: bool, cx: &mut Context<Self>) {
        let Some(board) = self.board(cx) else {
            return;
        };
        if self.desk.read(cx).screen != Screen::Drive {
            return;
        }
        if self.desk.read(cx).choice.scenery.is_none() {
            let next = board.next(crate::format::time_of_day(), 1).first().copied();
            let any = || board.entries.iter().position(|entry| !entry.duty.automatic);
            if let Some(place) = next.or_else(any) {
                self.desk.update(cx, |desk, cx| desk.take_duty(place, cx));
            }
        } else if came {
            self.desk.update(cx, |desk, cx| desk.show_choice(cx));
        }
        if came && let Some(row) = self.chosen(cx) {
            self.list.1.scroll_to_item(row, ScrollStrategy::Center);
        }
        self.scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)));
        self.ask_scenery(cx);
        self.ask_timetable(cx);
        cx.notify();
    }

    fn ask_scenery(&mut self, cx: &mut Context<Self>) {
        let Some((file, _)) = self.desk.read(cx).choice.scenery.clone() else {
            self.view = None;
            return;
        };
        if self
            .view
            .as_ref()
            .is_some_and(|(known, view)| *known == file && view.ready().is_some())
        {
            return;
        }
        self.all_others = false;
        self.view = Some((file.clone(), Load::Waiting));
        let backend = self.desk.read(cx).backend();
        let of = file.clone();
        ask(
            &backend,
            Request::Scenery { file },
            cx,
            move |drive, result, cx| {
                if let Some((known, view)) = &mut drive.view
                    && *known == of
                {
                    *view = answer!(result, Response::Scenery(view) => view).into();
                    cx.notify();
                }
            },
        );
    }

    fn ask_timetable(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let Some(name) = desk.duty().and_then(|entry| entry.duty.timetable.clone()) else {
            self.timetable = None;
            return;
        };
        if self.timetable.as_ref().is_some_and(|(known, _)| *known == name) {
            return;
        }
        self.timetable = Some((name.clone(), Load::Waiting));
        let request = Request::Timetable { name: name.clone() };
        ask(&desk.backend(), request, cx, move |drive, result, cx| {
            if let Some((known, table)) = &mut drive.timetable
                && *known == name
            {
                *table = answer!(result, Response::Timetable(table) => table).into();
                cx.notify();
            }
        });
    }

    fn filters(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let drive = cx.entity();
        let kinds = [
            (None, tr(cx, "drive.kind.all")),
            (Some(DutyKind::Passenger), tr(cx, "drive.kind.passenger")),
            (Some(DutyKind::Freight), tr(cx, "drive.kind.freight")),
            (Some(DutyKind::Light), tr(cx, "drive.kind.light")),
        ];
        div()
            .flex()
            .flex_col()
            .items_start()
            .flex_none()
            .gap(u(10.0))
            .px(u(16.0))
            .pt(u(12.0))
            .pb(u(8.0))
            .child(field("search-duties", Some(Icon::Search), &self.search, window, cx).w_full())
            .child(
                segments(
                    "kind",
                    tr(cx, "drive.kind"),
                    kinds,
                    Some(self.filter.kind),
                    move |kind, _, cx| {
                        drive.update(cx, |drive, cx| {
                            drive.filter.kind = kind;
                            drive.sort_out(cx);
                        });
                    },
                    cx,
                )
                .across(),
            )
    }

    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let desk = self.desk.read(cx);
        let no_game = desk.state.ready().is_some_and(|state| state.game.is_none());
        let content: AnyElement = match &desk.board {
            _ if no_game => {
                let choose = button("find-game", Kind::Plain, None, tr(cx, "nogame.find"), cx).on_click(
                    cx.listener(|drive, _, _, cx| {
                        drive.desk.update(cx, |desk, cx| desk.go(Screen::Settings, cx));
                    }),
                );
                any(empty(
                    tr(cx, "nogame.title"),
                    tr(cx, "nogame.about"),
                    Some(choose),
                    cx,
                ))
            }
            Load::Waiting => any(waiting(tr(cx, "library.reading"), desk.reading.as_ref(), cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, None, tr(cx, "again"), cx).on_click(cx.listener(
                    |drive, _, _, cx| drive.desk.update(cx, |desk, cx| desk.read_library(true, cx)),
                ));
                any(failed(message, Some(again), cx))
            }
            Load::Ready(_) if self.rows.is_empty() => {
                any(empty(tr(cx, "drive.none"), tr(cx, "drive.none.about"), None, cx))
            }
            Load::Ready(board) => {
                let (board, rows, of_heading) = (board.clone(), self.rows.clone(), self.rows.clone());
                let (of_pick, of_open) = (cx.entity(), self.departure.clone());
                any(div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .pl(u(8.0))
                    .pr(u(4.0))
                    .child(
                        Rows {
                            id: "duties",
                            label: tr(cx, "home.board"),
                            count: rows.len(),
                            chosen: self.chosen(cx),
                            heading: Some(Rc::new(move |place| {
                                matches!(of_heading.get(place), Some(Row::Line(_)))
                            })),
                        }
                        .show(
                            &self.list.0,
                            &self.list.1,
                            move |place, _, cx| row(&board, rows.get(place), cx),
                            move |place, _, cx| of_pick.update(cx, |drive, cx| drive.pick(place, cx)),
                            move |_, _, cx| of_open.update(cx, |departure, cx| departure.go(cx)),
                            cx,
                        ),
                    )
                    // the rows go away under the search, and aren't cut off by it
                    .child(div().absolute().top_0().left_0().right_0().h(u(16.0)).bg(
                        gpui_kit::linear_gradient(
                            180.0,
                            gpui_kit::linear_color_stop(ink(p.ground), 0.0),
                            gpui_kit::linear_color_stop(ink(p.ground).opacity(0.0), 1.0),
                        ),
                    )))
            }
        };
        div()
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .child(self.filters(window, cx))
            .child(content)
    }
}

/// A row of the board.
fn row(board: &Board, row: Option<&Row>, cx: &mut App) -> AnyElement {
    let p = palette(cx);
    match row {
        Some(Row::Line(name)) => {
            let name = if name.is_empty() {
                tr(cx, "drive.no_duty")
            } else {
                name.clone().into()
            };
            any(div()
                .flex()
                .items_end()
                .h(u(52.0))
                .px(u(12.0))
                .pb(u(6.0))
                .heading()
                .child(div().truncate().child(silent(name))))
        }
        Some(Row::Duty(place)) => match board.entries.get(*place) {
            Some(entry) => any(duty::departure(entry, false, cx)),
            None => any(div().h(u(52.0))),
        },
        Some(Row::Scenery(place)) => match board.sceneries.get(*place) {
            Some(row) => {
                let title = scenery_title(&row.file, &row.title, look(cx).language);
                let about = trn(cx, "count.under_way", row.trains);
                any(duty::line(None, &title, &about, false, p.ink, cx))
            }
            None => any(div().h(u(52.0))),
        },
        None => any(div().h(u(52.0))),
    }
}

/// Shows a text of a scenery or an add-on in a window of its own.
pub fn show_document<V: 'static>(
    desk: &Entity<Desk>,
    title: SharedString,
    request: Request,
    cx: &mut Context<V>,
) {
    let of = desk.clone();
    ask(&desk.read(cx).backend(), request, cx, move |_, result, cx| {
        of.update(cx, |desk, cx| {
            match answer!(result, Response::Document(document) => document) {
                Ok(document) => {
                    let words = document
                        .text
                        .map_or_else(|| tr(cx, "read.no_text"), SharedString::from);
                    desk.show(
                        Dialog::Read {
                            title,
                            text: words,
                            file: Some(document.file),
                        },
                        cx,
                    );
                }
                Err(message) => desk.tell_failure(&message, cx),
            }
        });
    });
}

impl Render for Drive {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (board, told) = page::seen(self.looking, window, cx);
        let list = board.then(|| self.list(window, cx));
        let told = told.then(|| self.details(window, cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(page::with_board(list, told, window, cx))
            .child(self.departure.clone())
    }
}
