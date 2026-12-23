// SPDX-License-Identifier: MPL-2.0
//! What is shown of a scenery: its trains, its papers and the timetable.

use super::*;

impl Drive {
    pub(super) fn details(&mut self, cx: &mut Context<Self>) -> AnyElement {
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
        let documents: Vec<_> = documents(&view.documents, look.language)
            .into_iter()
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

    pub(super) fn train(&self, place: usize, train: &TrainRow, cx: &mut Context<Self>) -> Div {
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

pub(super) fn document_name(document: &Document) -> String {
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

/// The stops of a train, as in the book the driver has.
pub(super) fn timetable(table: &Load<Timetable>, cx: &App) -> AnyElement {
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
    let mut number: Vec<_> = number.into_iter().filter(|part| !part.is_empty()).collect();
    // many a number begins with the kind of the train, which is then not said twice
    if let [kind, number_of, ..] = number.as_slice()
        && number_of.starts_with(kind)
    {
        number.remove(0);
    }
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
