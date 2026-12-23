// SPDX-License-Identifier: MPL-2.0
//! Choosing a drive: the sceneries, the trains of one, and the ticket with the rest.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, ObjectFit, Role, ScrollHandle,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, div, img,
};
use rsz_launcher_core::launcher::{Request, Response, SceneryRow, SceneryView, TrainRow};
use rsz_launcher_core::library::Document;
use rsz_launcher_core::text::Level;
use rsz_launcher_core::train::TrainPlace;
use rsz_scenery::timetable::{Clock, Timetable, station_caption};

use crate::answer;
use crate::ask::ask;
use crate::assets::{Icon, MONO};
use crate::desk::{Desk, Dialog, News, Screen};
use crate::format;
use crate::load::{Load, Turn};
use crate::logic::drive::{
    ChosenTrain, categories, in_category, scenery_title, train_title, trains_to_drive,
};
use crate::pictures::{Album, album};
use crate::screens::ticket::Ticket;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{lamp, select, switch};
use crate::ui::input::{field, field_state};
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, notice, waiting};
use crate::ui::{
    Kind, WIDE, any, button, card, faint, head, icon, icon_button, ring, room, scroll, silent, text,
};

/// The size a picture of a scenery is asked for in a row, and beside its text.
const SIDES: (u32, u32) = (160, 720);

/// Choosing a drive.
pub struct Drive {
    desk: Entity<Desk>,
    search: Entity<InputState>,
    rows: Load<Vec<SceneryRow>>,
    drivable: bool,
    category: Option<String>,
    /// The places in `rows` which are shown.
    shown: Vec<usize>,
    view: Option<Load<SceneryView>>,
    timetable: Option<(String, Load<Timetable>)>,
    ticket: Entity<Ticket>,
    /// With little room the list gives way to the scenery which was chosen.
    looking: bool,
    turn: Turn,
    view_turn: Turn,
    list: (FocusHandle, UniformListScrollHandle),
    scroll: ScrollHandle,
    side: ScrollHandle,
    album: Entity<Album>,
    _watching: Vec<Subscription>,
}

impl Drive {
    /// Asks for the sceneries when they are known.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = field_state(tr(cx, "drive.search"), "", window, cx);
        let words = tr(cx, "drive.search.words");
        search.update(cx, |state, cx| state.set_placeholder(words, window, cx));
        let pictures = desk.read(cx).pictures.clone();
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.observe(&pictures, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |drive, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    drive.load(cx);
                }
            }),
            cx.subscribe(&desk, |drive, _, news, cx| match news {
                News::ContentChanged => drive.load(cx),
                // another screen may have chosen another scenery
                News::Went(Screen::Drive) => drive.follow_choice(cx),
                _ => {}
            }),
        ];
        let ticket = cx.new(|cx| Ticket::new(desk.clone(), window, cx));
        let mut drive = Self {
            desk,
            search,
            rows: Load::Waiting,
            drivable: true,
            category: None,
            shown: Vec::new(),
            view: None,
            timetable: None,
            ticket,
            looking: false,
            turn: Turn::default(),
            view_turn: Turn::default(),
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            scroll: ScrollHandle::new(),
            side: ScrollHandle::new(),
            album: album(cx),
            _watching: watching,
        };
        if drive.desk.read(cx).library.ready().is_some() {
            drive.load(cx);
        }
        drive.follow_choice(cx);
        drive
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let turn = self.turn.next();
        let request = Request::Sceneries {
            search: self.search.read(cx).value().trim().to_owned(),
            drivable: self.drivable,
        };
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |drive, result, cx| {
                if drive.turn.is(turn) {
                    drive.rows = answer!(result, Response::Sceneries(rows) => rows).into();
                    drive.sort_out(cx);
                }
            },
        );
    }

    fn sort_out(&mut self, cx: &mut Context<Self>) {
        let language = look(cx).language;
        if let Some(rows) = self.rows.ready() {
            // a group which isn't there any more, as after another search, holds nobody back
            let known = self.category.as_ref().is_none_or(|wanted| {
                rows.iter()
                    .any(|row| row.category.text(language).trim() == wanted)
            });
            if !known {
                self.category = None;
            }
            self.shown = in_category(rows, self.category.as_deref(), language);
        }
        cx.notify();
    }

    fn chosen(&self, cx: &App) -> Option<usize> {
        let (file, _) = self.desk.read(cx).choice.scenery.as_ref()?;
        let rows = self.rows.ready()?;
        self.shown
            .iter()
            .position(|place| rows.get(*place).is_some_and(|row| row.file == *file))
    }

    fn pick(&mut self, place: usize, cx: &mut Context<Self>) {
        let row = self
            .shown
            .get(place)
            .and_then(|place| self.rows.ready()?.get(*place));
        let Some((file, title)) = row.map(|row| (row.file.clone(), row.title.clone())) else {
            return;
        };
        self.looking = true;
        self.desk.update(cx, |desk, cx| {
            desk.choice.take_scenery(&file, &title);
            cx.notify();
        });
        self.follow_choice(cx);
    }

    /// Looks at the scenery which is chosen, if it isn't in sight already.
    fn follow_choice(&mut self, cx: &mut Context<Self>) {
        let Some((file, _)) = self.desk.read(cx).choice.scenery.clone() else {
            return;
        };
        let known = matches!(&self.view, Some(Load::Ready(view)) if view.file == file);
        if known {
            return;
        }
        self.looking = true;
        self.view = Some(Load::Waiting);
        self.timetable = None;
        self.scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)));
        let turn = self.view_turn.next();
        ask(
            &self.desk.read(cx).backend(),
            Request::Scenery { file },
            cx,
            move |drive, result, cx| {
                if !drive.view_turn.is(turn) {
                    return;
                }
                let view: Load<SceneryView> = answer!(result, Response::Scenery(view) => *view).into();
                // the first train is a good guess, and one press away from any other
                let first = view.ready().and_then(|view| {
                    trains_to_drive(&view.trains)
                        .first()
                        .map(|train| (*train).clone())
                });
                drive.view = Some(view);
                match first {
                    Some(train) if !drive.desk.read(cx).choice.has_train_place() => {
                        drive.take_train(&train, cx)
                    }
                    _ => {
                        let train = drive.chosen_train(cx).cloned();
                        drive.ask_timetable(train.as_ref(), cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn chosen_train(&self, cx: &App) -> Option<&TrainRow> {
        let place = self.desk.read(cx).choice.train.as_ref()?.place.clone()?;
        let view = self.view.as_ref()?.ready()?;
        view.trains
            .iter()
            .find(|train| train.train.file == place.file && train.train.lines == place.lines)
    }

    fn take_train(&mut self, train: &TrainRow, cx: &mut Context<Self>) {
        let title = train_title(train, look(cx).language);
        let place = TrainPlace {
            file: train.train.file.clone(),
            lines: train.train.lines,
        };
        self.desk.update(cx, |desk, cx| {
            desk.choice.train = Some(ChosenTrain {
                place: Some(place),
                title,
            });
            cx.notify();
        });
        self.ask_timetable(Some(train), cx);
    }

    fn ask_timetable(&mut self, train: Option<&TrainRow>, cx: &mut Context<Self>) {
        let Some(name) = train.and_then(|train| train.train.timetable.clone()) else {
            self.timetable = None;
            return;
        };
        self.timetable = Some((name.clone(), Load::Waiting));
        ask(
            &self.desk.read(cx).backend(),
            Request::Timetable { name: name.clone() },
            cx,
            move |drive, result, cx| {
                if let Some((known, timetable)) = &mut drive.timetable
                    && *known == name
                {
                    *timetable = answer!(result, Response::Timetable(table) => *table).into();
                    cx.notify();
                }
            },
        );
    }

    fn open_document(&mut self, document: &Document, cx: &mut Context<Self>) {
        let request = Request::Document {
            path: document.path.clone(),
            addon: None,
        };
        let title: SharedString = document_name(document).into();
        show_document(&self.desk, title, request, cx);
    }

    /// Takes the train to the workshop, to build another from it.
    fn change_train(&mut self, cx: &mut Context<Self>) {
        let Some(train) = self.chosen_train(cx) else {
            return;
        };
        let (cars, name) = (train.train.cars.clone(), train_title(train, look(cx).language));
        self.desk.update(cx, |desk, cx| {
            // what was built already is worked on further
            desk.workshop = desk.choice.cars.clone().or(Some((name, cars)));
            desk.go(Screen::Train, cx);
        });
    }

    fn filters(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let groups = self
            .rows
            .ready()
            .map(|rows| categories(rows, language))
            .unwrap_or_default();
        let mut options = vec![(None, tr(cx, "drive.all_groups"))];
        options.extend(
            groups
                .into_iter()
                .map(|(name, count)| (Some(name.clone()), format!("{name} ({count})").into())),
        );
        let drive = cx.entity();
        let of_group = drive.clone();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(u(8.0))
            .p(u(10.0))
            .child(field(
                "search-sceneries",
                Some(Icon::Search),
                &self.search,
                window,
                cx,
            ))
            .child(select(
                "group",
                tr(cx, "drive.group"),
                options,
                &self.category,
                move |group, _, cx| {
                    of_group.update(cx, |drive, cx| {
                        drive.category.clone_from(group);
                        drive.list.1.scroll_to_item(0, ScrollStrategy::Top);
                        drive.sort_out(cx);
                    });
                },
                cx,
            ))
            .child(switch(
                "drivable",
                tr(cx, "drive.drivable"),
                self.drivable,
                move |on, _, cx| {
                    drive.update(cx, |drive, cx| {
                        drive.drivable = on;
                        drive.load(cx);
                    });
                },
                cx,
            ))
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let desk = self.desk.read(cx);
        let body = match (&desk.library, &self.rows) {
            _ if desk.state.ready().is_some_and(|state| state.game.is_none()) => {
                let find = button(
                    "find-game",
                    Kind::Plain,
                    Some(Icon::Folder),
                    tr(cx, "nogame.find"),
                    cx,
                )
                .on_click(cx.listener(|drive, _, _, cx| {
                    drive.desk.update(cx, |desk, cx| desk.go(Screen::Settings, cx))
                }));
                any(empty(
                    Icon::Folder,
                    tr(cx, "nogame.title"),
                    tr(cx, "nogame.about"),
                    Some(find),
                    cx,
                ))
            }
            (Load::Waiting, _) => any(waiting(tr(cx, "library.reading"), desk.reading.as_ref(), cx)),
            (Load::Failed(message), _) | (_, Load::Failed(message)) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx).on_click(
                    cx.listener(|drive, _, _, cx| {
                        drive.desk.update(cx, |desk, cx| desk.read_library(true, cx))
                    }),
                );
                any(failed(message, Some(again), cx))
            }
            (_, Load::Waiting) => any(waiting(tr(cx, "library.reading"), None, cx)),
            (_, Load::Ready(_)) if self.shown.is_empty() => any(empty(
                Icon::Search,
                tr(cx, "drive.none"),
                tr(cx, "drive.none.about"),
                None,
                cx,
            )),
            (_, Load::Ready(_)) => {
                let (of_row, of_pick, of_open) = (cx.entity(), cx.entity(), cx.entity());
                let rows = Rows {
                    id: "sceneries",
                    label: tr(cx, "drive.sceneries"),
                    count: self.shown.len(),
                    chosen: self.chosen(cx),
                };
                any(rows.show(
                    &self.list.0,
                    &self.list.1,
                    move |place, _, cx| of_row.update(cx, |drive, cx| drive.row(place, cx)),
                    move |place, _, cx| of_pick.update(cx, |drive, cx| drive.pick(place, cx)),
                    move |place, _, cx| of_open.update(cx, |drive, cx| drive.pick(place, cx)),
                    cx,
                ))
            }
        };
        let count = self
            .rows
            .ready()
            .map(|_| trn(cx, "count.sceneries", self.shown.len()));
        card(cx)
            .size_full()
            .child(self.filters(window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(ink(palette(cx).rule))
                    .child(body),
            )
            .children(count.map(|count| {
                faint(count, cx)
                    .px(u(12.0))
                    .py(u(6.0))
                    .border_t_1()
                    .border_color(ink(palette(cx).rule))
            }))
    }

    fn row(&mut self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx);
        let p = look.palette;
        let row = self
            .shown
            .get(place)
            .and_then(|place| self.rows.ready()?.get(*place))
            .cloned();
        let Some(row) = row else {
            return any(div());
        };
        let pictures = self.desk.read(cx).pictures.clone();
        let picture = row
            .picture
            .as_ref()
            .and_then(|path| pictures.update(cx, |pictures, cx| pictures.get(path, SIDES.0, cx)));
        let trains = trn(cx, "count.trains", row.drivable);
        any(div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .h(u(62.0))
            .px(u(8.0))
            .child(frame(picture, 74.0, 46.0, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.0))
                            .line_height(u(20.0))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(text(scenery_title(&row.file, &row.title, look.language))),
                    )
                    .child(
                        div()
                            .text_size(u(13.0))
                            .line_height(u(18.0))
                            .text_color(ink(p.faint))
                            .truncate()
                            .child(text(match row.category.text(look.language).trim() {
                                "" => trains,
                                group => format!("{group} · {trains}").into(),
                            })),
                    ),
            )
            .when(row.addon.is_some(), |this| {
                this.child(icon(Icon::Addons, 15.0).text_color(ink(p.faint)))
            }))
    }

    fn details(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let view = match &self.view {
            None => {
                return any(card(cx).size_full().child(empty(
                    Icon::Drive,
                    tr(cx, "drive.choose"),
                    tr(cx, "drive.choose.about"),
                    None,
                    cx,
                )));
            }
            Some(Load::Waiting) => {
                return any(card(cx)
                    .size_full()
                    .child(waiting(tr(cx, "drive.opening"), None, cx)));
            }
            Some(Load::Failed(message)) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx).on_click(
                    cx.listener(|drive, _, _, cx| {
                        drive.view = None;
                        drive.follow_choice(cx);
                    }),
                );
                return any(card(cx).size_full().child(failed(message, Some(again), cx)));
            }
            Some(Load::Ready(view)) => view.clone(),
        };
        let look = look(cx);
        let p = look.palette;
        let pictures = self.desk.read(cx).pictures.clone();
        let picture = view
            .picture
            .as_ref()
            .and_then(|path| pictures.update(cx, |pictures, cx| pictures.get(path, SIDES.1, cx)));
        let description = view.description.text(look.language).trim().to_owned();
        let documents: Vec<_> = view
            .documents
            .iter()
            .filter(|document| document.there)
            .cloned()
            .collect();
        let trains: Vec<TrainRow> = trains_to_drive(&view.trains).into_iter().cloned().collect();
        let others = view.trains.len() - trains.len();
        let content = div()
            .flex()
            .flex_col()
            .gap(u(14.0))
            .p(u(9.0))
            .children(picture.map(|picture| {
                img(picture)
                    .w_full()
                    .h(u(190.0))
                    .rounded(u(3.0))
                    .object_fit(ObjectFit::Cover)
            }))
            .child(
                div()
                    .text_size(u(22.0))
                    .line_height(u(28.0))
                    .font_weight(FontWeight::BOLD)
                    .child(text(scenery_title(&view.file, &view.title, look.language))),
            )
            .when(view.old, |this| {
                this.child(notice(Level::Note, tr(cx, "drive.old"), cx))
            })
            .when(!description.is_empty(), |this| {
                this.child(
                    div()
                        .text_size(u(15.0))
                        .line_height(u(22.0))
                        .child(text(description)),
                )
            })
            .when(!documents.is_empty(), |this| {
                this.child(div().flex().flex_wrap().gap(u(8.0)).children(
                    documents.into_iter().enumerate().map(|(place, document)| {
                        button(
                            ("document", place),
                            Kind::Plain,
                            Some(Icon::Document),
                            document_name(&document),
                            cx,
                        )
                        .on_click(cx.listener(move |drive, _, _, cx| drive.open_document(&document, cx)))
                    }),
                ))
            })
            .child(crate::ui::title(tr(cx, "drive.trains"), cx))
            .when(trains.is_empty(), |this| {
                this.child(notice(Level::Warning, tr(cx, "drive.no_train"), cx))
            })
            .child(
                div()
                    .id("trains")
                    .role(Role::RadioGroup)
                    .aria_label(tr(cx, "drive.trains"))
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(ink(p.rule))
                    .children(
                        trains
                            .iter()
                            .enumerate()
                            .map(|(place, train)| self.train(place, train, cx))
                            .collect::<Vec<_>>(),
                    ),
            )
            .when(others > 0, |this| {
                this.child(faint(trn(cx, "drive.others", others), cx))
            });
        any(card(cx)
            .size_full()
            .child(scroll("scenery", &self.scroll.clone(), content)))
    }

    fn train(&self, place: usize, train: &TrainRow, cx: &mut Context<Self>) -> Div {
        let look = look(cx);
        let p = look.palette;
        let chosen = self.chosen_train(cx).is_some_and(|chosen| {
            chosen.train.lines == train.train.lines && chosen.train.file == train.train.file
        });
        let title = train_title(train, look.language);
        let mut facts = vec![trn(cx, "count.cars", train.train.cars.len()).to_string()];
        if train.mass + train.load > 0.0 {
            facts.push(format::tonnes(train.mass + train.load, look.language));
        }
        if train.length > 0.0 {
            facts.push(format::metres(train.length, look.language));
        }
        let facts = facts.join(" · ");
        let rest = train.train.description.text(look.language).trim();
        let rest = rest
            .strip_prefix(title.as_str())
            .unwrap_or(rest)
            .trim()
            .to_owned();
        let task = train.train.task.text(look.language).trim().to_owned();
        let row = gpui_kit::base::Button::new(("train", place))
            .role(Role::RadioButton)
            .accessibility_label(format!("{title}, {facts}"))
            .aria_toggled(if chosen {
                gpui_kit::Toggled::True
            } else {
                gpui_kit::Toggled::False
            })
            .w_full()
            .justify_start()
            .items_start()
            .gap(u(12.0))
            .px(u(8.0))
            .py(u(9.0))
            .cursor_pointer()
            .when(chosen, |this| this.bg(ink(p.raised)))
            .hover(move |style| style.bg(ink(p.raised)))
            .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
            .on_click({
                let train = train.clone();
                cx.listener(move |drive, _, _, cx| drive.take_train(&train, cx))
            })
            .child(lamp(chosen, cx).mt(u(1.0)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.5))
                            .line_height(u(20.0))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2)
                            .child(silent(title)),
                    )
                    .child(
                        div()
                            .text_size(u(13.5))
                            .line_height(u(18.0))
                            .text_color(ink(p.faint))
                            .child(silent(facts)),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(ink(p.rule))
            .child(row)
            .when(chosen, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(u(10.0))
                        .pl(u(38.0))
                        .pr(u(8.0))
                        .pb(u(12.0))
                        .bg(ink(p.raised))
                        .when(!rest.is_empty(), |this| {
                            this.child(div().text_size(u(14.5)).line_height(u(21.0)).child(text(rest)))
                        })
                        .when(!task.is_empty(), |this| {
                            this.child(div().text_size(u(14.5)).line_height(u(21.0)).child(text(task)))
                        })
                        .children(self.timetable.as_ref().map(|(_, table)| timetable(table, cx)))
                        .child(
                            div().flex().child(
                                button(
                                    "change-train",
                                    Kind::Plain,
                                    Some(Icon::Train),
                                    tr(cx, "drive.change_train"),
                                    cx,
                                )
                                .on_click(cx.listener(|drive, _, _, cx| drive.change_train(cx))),
                            ),
                        ),
                )
            })
    }
}

/// A picture in a frame of a fixed size, or an empty frame while there is none.
pub fn frame(picture: Option<std::path::PathBuf>, width: f32, height: f32, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(u(width))
        .h(u(height))
        .rounded(u(2.0))
        .overflow_hidden()
        .bg(ink(p.raised))
        .map(|this| match picture {
            Some(picture) => this.child(img(picture).size_full().object_fit(ObjectFit::Cover)),
            None => this
                .border_1()
                .border_color(ink(p.rule))
                .child(icon(Icon::Drive, height * 0.45).text_color(ink(p.edge))),
        })
}

fn document_name(document: &Document) -> String {
    let name = document.label.trim();
    if name.is_empty() {
        document
            .path
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&document.path)
            .to_owned()
    } else {
        name.to_owned()
    }
}

/// Asks for a document and shows it: a text in the window, anything else in the program the system has for it, which the
/// player opens.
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

/// The stops of a train, as in the book the driver has.
fn timetable(table: &Load<Timetable>, cx: &App) -> AnyElement {
    let p = palette(cx);
    let table = match table {
        Load::Waiting => return any(faint(tr(cx, "timetable.reading"), cx)),
        Load::Failed(_) => return any(faint(tr(cx, "timetable.none"), cx)),
        Load::Ready(table) => table,
    };
    if let Some(speed) = table.speed_limit {
        return any(faint(
            trf(cx, "timetable.speed", &[("speed", &format!("{speed:.0}"))]),
            cx,
        ));
    }
    let time = |clock: Option<Clock>| {
        clock.map_or_else(
            || "|".to_owned(),
            |at| format::clock(at.hour.into(), at.minute as i64),
        )
    };
    let cell = |width: f32, words: String| {
        div()
            .flex_none()
            .w(u(width))
            .font_family(MONO)
            .text_size(u(14.0))
            .line_height(u(22.0))
            .child(text(words))
    };
    let number = [table.category.trim(), table.train.trim(), table.label.trim()];
    let number: Vec<_> = number.into_iter().filter(|part| !part.is_empty()).collect();
    let rows = table.stops.iter().enumerate().map(|(place, stop)| {
        div()
            .id(("stop", place))
            .role(Role::Row)
            .flex()
            .gap(u(10.0))
            .px(u(8.0))
            .border_b_1()
            .border_color(ink(p.rule))
            .child(div().id("a").child(cell(48.0, time(stop.arrival))))
            .child(div().id("d").child(cell(48.0, time(stop.departure))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(u(14.5))
                    .line_height(u(22.0))
                    .child(text(station_caption(&stop.station.written))),
            )
    });
    any(div()
        .id("timetable")
        .role(Role::Table)
        .aria_label(tr(cx, "timetable.label"))
        .flex()
        .flex_col()
        .rounded(u(2.0))
        .border_1()
        .border_color(ink(p.edge))
        .bg(ink(p.card))
        .child(
            div()
                .flex()
                .justify_between()
                .gap(u(10.0))
                .px(u(8.0))
                .py(u(4.0))
                .border_b_1()
                .border_color(ink(p.edge))
                .child(div().font_weight(FontWeight::BOLD).child(text(number.join(" "))))
                .child(faint(tr(cx, "timetable.label"), cx)),
        )
        .children(rows))
}

impl Render for Drive {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let room = room(window, cx);
        let wide = room >= WIDE;
        let two = room >= 800.0;
        let list = (two || !self.looking).then(|| self.list(window, cx));
        let shown = two || self.looking;
        let back = icon_button("back", Icon::Left, tr(cx, "drive.back"), cx).on_click(cx.listener(
            |drive, _, _, cx| {
                drive.looking = false;
                cx.notify();
            },
        ));
        let ticket = self.ticket.clone();
        div()
            .image_cache(self.album.clone())
            .id("drive")
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .child(
                head(tr(cx, "nav.drive"), tr(cx, "drive.about"), cx)
                    .when(!two && self.looking, |this| this.child(back)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(u(14.0))
                    .children(list.map(|list| {
                        let column = div().h_full().child(list);
                        if two {
                            column.flex_none().w(u(if wide { 300.0 } else { 270.0 }))
                        } else {
                            column.flex_1()
                        }
                    }))
                    .when(shown && wide, |this| {
                        this.child(div().flex_1().min_w_0().h_full().child(self.details(cx)))
                            .child(div().flex_none().w(u(292.0)).h_full().child(ticket.clone()))
                    })
                    .when(shown && !wide, |this| {
                        // the ticket stands under the scenery, so that both have the whole width
                        this.child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .gap(u(10.0))
                                .child(div().flex_1().min_h_0().child(self.details(cx)))
                                .child(div().flex_none().max_h(gpui_kit::relative(0.62)).child(ticket)),
                        )
                    }),
            )
    }
}
