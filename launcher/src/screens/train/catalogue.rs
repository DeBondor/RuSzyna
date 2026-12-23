// SPDX-License-Identifier: MPL-2.0
//! The lists beside the track: vehicles to take and trains which were kept.

use gpui_kit::base::TestSupportExt as _;

use super::*;

impl Train {
    pub(super) fn vehicles(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let of_shelf = cx.entity();
        let shelves = Shelf::ALL.map(|shelf| {
            let key = match shelf {
                Shelf::All => "shelf.all",
                Shelf::Locomotives => "shelf.locomotives",
                Shelf::Units => "shelf.units",
                Shelf::Wagons => "shelf.wagons",
                Shelf::Others => "shelf.others",
            };
            (shelf, tr(cx, key))
        });
        let body = match &self.hits {
            _ if self.desk.read(cx).library.is_waiting() => any(waiting(
                tr(cx, "library.reading"),
                self.desk.read(cx).reading.as_ref(),
                cx,
            )),
            Load::Waiting => any(waiting(tr(cx, "library.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                    .on_click(cx.listener(|train, _, _, cx| train.look_for(cx)));
                any(failed(message, Some(again), cx))
            }
            Load::Ready(hits) if hits.is_empty() => any(empty(
                Icon::Search,
                tr(cx, "train.none"),
                tr(cx, "train.none.about"),
                None,
                cx,
            )),
            Load::Ready(hits) => {
                let (of_row, of_pick, of_open) = (cx.entity(), cx.entity(), cx.entity());
                let rows = Rows {
                    id: "vehicles",
                    label: tr(cx, "train.vehicles"),
                    count: hits.len(),
                    chosen: self.picked,
                };
                any(rows.show(
                    &self.list.0,
                    &self.list.1,
                    move |place, _, cx| of_row.update(cx, |train, cx| train.vehicle(place, cx)),
                    move |place, _, cx| {
                        of_pick.update(cx, |train, cx| {
                            train.picked = Some(place);
                            cx.notify();
                        });
                    },
                    move |place, _, cx| of_open.update(cx, |train, cx| train.add_hit(place, cx)),
                    cx,
                ))
            }
        };
        let pick = move |shelf, cx: &mut gpui_kit::App| {
            of_shelf.update(cx, |train, cx| {
                train.shelf = shelf;
                train.look_for(cx);
            });
        };
        let label = tr(cx, "train.shelf");
        let shelf = if (1000.0..crate::ui::WIDE).contains(&room(window, cx)) {
            // half of the place is too narrow for all of them side by side
            let shelves = shelves.into_iter().collect();
            let list = select(
                "shelf",
                label,
                shelves,
                &self.shelf,
                move |shelf, _, cx| pick(*shelf, cx),
                cx,
            );
            any(div().flex_none().w(u(150.0)).child(list))
        } else {
            any(segments(
                "shelf",
                label,
                shelves,
                Some(self.shelf),
                move |shelf, _, cx| pick(shelf, cx),
                cx,
            ))
        };
        let picked = self.picked;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(8.0))
                    .p(u(10.0))
                    .child(div().flex_1().min_w(u(170.0)).child(field(
                        "search-vehicles",
                        Some(Icon::Search),
                        &self.search,
                        window,
                        cx,
                    )))
                    .child(shelf),
            )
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
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(u(10.0))
                    .px(u(10.0))
                    .py(u(6.0))
                    .border_t_1()
                    .border_color(ink(palette(cx).rule))
                    .child(faint(trn(cx, "count.vehicles", self.total), cx))
                    .child(
                        button("add", Kind::Plain, Some(Icon::Plus), tr(cx, "train.add"), cx)
                            .disabled(picked.is_none())
                            .on_click(cx.listener(move |train, _, _, cx| {
                                if let Some(picked) = picked {
                                    train.add_hit(picked, cx);
                                }
                            })),
                    ),
            )
    }

    pub(super) fn add_hit(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(hit) = self.hits.ready().and_then(|hits| hits.get(place)) {
            let fetched = Fetched::of(hit);
            self.add(&fetched, None, cx);
        }
    }

    /// A row of the list of vehicles. The rows at the end ask for the next page.
    pub(super) fn vehicle(&mut self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let known = self.hits.ready().map_or(0, Vec::len);
        if place + PAGE / 2 > known && known < self.total && !self.more_asked {
            self.ask_hits(known, cx);
        }
        let Some(hit) = self.hits.ready().and_then(|hits| hits.get(place)).cloned() else {
            return any(div());
        };
        let p = palette(cx);
        let picture = self.picture(hit.skin.picture.as_deref(), cx);
        let shape = Shape::of(hit.kind, &[]);
        let fetched = Fetched::of(&hit);
        let mut below = vec![hit.model.clone()];
        if let Some(info) = &hit.skin.info {
            let location = info.location.trim();
            // some authors write a question mark for what they do not know
            if !matches!(location, "" | "?" | "-") {
                below.push(location.to_owned());
            }
            let author = info.texture_author.trim();
            if !matches!(author, "" | "?" | "-") {
                below.push(trf(cx, "train.texture", &[("author", author)]).to_string());
            }
        } else {
            below.push(hit.folder.clone());
        }
        let (title, below) = (fetched.title.clone(), below.join(" · "));
        any(div()
            .id(("vehicle", place))
            .test_support()
            .flex()
            .items_center()
            .gap(u(12.0))
            .h(u(52.0))
            .px(u(8.0))
            .on_drag(fetched, |fetched, _, _, cx| cx.new(|_| fetched.clone()))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_end()
                    .w(u(136.0))
                    .h(u(HEIGHT * 6.0))
                    .overflow_hidden()
                    .child(side_view(picture, shape, 19.0, 6.0, false, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(14.5))
                            .line_height(u(19.0))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(text(title)),
                    )
                    .child(
                        div()
                            .text_size(u(13.0))
                            .line_height(u(17.0))
                            .text_color(ink(p.faint))
                            .truncate()
                            .child(text(below)),
                    ),
            ))
    }

    pub(super) fn kept(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let trains = match &self.kept {
            Load::Waiting => return any(waiting(tr(cx, "train.kept.reading"), None, cx)),
            Load::Failed(message) => return any(failed(message, None, cx)),
            Load::Ready(trains) if trains.is_empty() => {
                return any(empty(
                    Icon::Train,
                    tr(cx, "train.kept.none"),
                    tr(cx, "train.kept.none.about"),
                    None,
                    cx,
                ));
            }
            Load::Ready(trains) => trains,
        };
        let (of_row, of_open) = (cx.entity(), cx.entity());
        let of_pick = of_open.clone();
        let rows = Rows {
            id: "kept",
            label: tr(cx, "train.kept"),
            count: trains.len(),
            chosen: None,
        };
        let open = move |this: &Entity<Self>, place: usize, window: &mut Window, cx: &mut App| {
            this.update(cx, |train, cx| {
                if let Some(kept) = train.kept.ready().and_then(|trains| trains.get(place)).cloned() {
                    train.begin(kept.name, kept.cars, window, cx);
                }
            });
        };
        any(rows.show(
            &self.kept_list.0,
            &self.kept_list.1,
            move |place, _, cx| of_row.update(cx, |train, cx| train.kept_row(place, cx)),
            move |place, window, cx| open(&of_pick, place, window, cx),
            move |place, window, cx| open(&of_open, place, window, cx),
            cx,
        ))
    }

    pub(super) fn kept_row(&mut self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(kept) = self.kept.ready().and_then(|trains| trains.get(place)).cloned() else {
            return any(div());
        };
        let language = look(cx).language;
        let day = format::date(rsz_launcher_core::date::Date::of(kept.at), language);
        let about = format!("{} · {day}", trn(cx, "count.cars", kept.cars.len()));
        any(div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .h(u(52.0))
            .px(u(10.0))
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
                            .child(text(kept.name.clone())),
                    )
                    .child(faint(about, cx)),
            )
            .child(
                icon_button(
                    ("forget", place),
                    Icon::Bin,
                    trf(cx, "train.forget", &[("name", &kept.name)]),
                    cx,
                )
                .on_click(cx.listener(move |train, _, _, cx| {
                    cx.stop_propagation();
                    train.forget(place, cx);
                })),
            ))
    }
}
