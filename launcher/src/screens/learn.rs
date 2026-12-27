// SPDX-License-Identifier: MPL-2.0
//! The lessons: a list like the pages of a rule book, and the lesson which is open.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FontWeight, ScrollHandle, Subscription, Window, div};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::settings::keys::{Keys, Place};

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::load::Load;
use crate::logic::learn::{self, LESSONS, Lesson, Part};
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::old::MONO;
use crate::ui::old::{card, head, mark};
use crate::ui::signal::signal;
use crate::ui::{Kind, any, button, faint, icon, ring, room, scroll, silent, text};

/// The lessons.
pub struct Learn {
    desk: Entity<Desk>,
    open: Option<&'static Lesson>,
    keys: Load<Box<Keys>>,
    list: ScrollHandle,
    page: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Learn {
    /// Asks for the keys of the player, which the lessons name.
    pub fn new(desk: Entity<Desk>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |learn, _, news, cx| {
                // the keys may have been changed meanwhile
                if *news == News::Went(Screen::Learn) {
                    learn.ask_keys(cx);
                }
            }),
        ];
        let mut learn = Self {
            open: learn::next(&desk.read(cx).memory.lessons),
            desk,
            keys: Load::Waiting,
            list: ScrollHandle::new(),
            page: ScrollHandle::new(),
            _watching: watching,
        };
        learn.ask_keys(cx);
        learn
    }

    fn ask_keys(&mut self, cx: &mut Context<Self>) {
        let request = Request::Keys {
            place: Place::Driving,
            search: String::new(),
        };
        ask(&self.desk.read(cx).backend(), request, cx, |learn, result, cx| {
            learn.keys = answer!(result, Response::Keys(keys) => keys).into();
            cx.notify();
        });
    }

    fn show(&mut self, lesson: Option<&'static Lesson>, cx: &mut Context<Self>) {
        self.open = lesson;
        self.page.set_offset(gpui_kit::Point::default());
        cx.notify();
    }

    /// Notes that the lesson was read, and turns the page.
    fn finish(&mut self, lesson: &'static Lesson, cx: &mut Context<Self>) {
        self.desk.update(cx, |desk, cx| {
            desk.remember(
                |memory| {
                    memory.lessons.insert(lesson.id.to_owned());
                },
                cx,
            );
        });
        let next = learn::next(&self.desk.read(cx).memory.lessons);
        self.show(next, cx);
    }

    fn row(&self, place: usize, lesson: &'static Lesson, cx: &mut Context<Self>) -> Button {
        let p = palette(cx);
        let on = self.open.is_some_and(|open| open.id == lesson.id);
        let read = self.desk.read(cx).memory.lessons.contains(lesson.id);
        let time = trf(cx, "learn.minutes", &[("count", &lesson.minutes.to_string())]);
        let name = tr(cx, lesson.title);
        let state = if read { tr(cx, "learn.read") } else { time.clone() };
        Button::new(("lesson", place))
            .accessibility_label(format!("{name}, {state}"))
            .selected(on)
            .w_full()
            .justify_start()
            .gap(u(12.0))
            .pl(u(16.0))
            .pr(u(12.0))
            .py(u(10.0))
            .border_b_1()
            .border_color(ink(p.line))
            .relative()
            .when(on, |this| this.bg(ink(p.raised)))
            .child(mark(on, cx))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.raised)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .on_click(cx.listener(move |learn, _, _, cx| learn.show(Some(lesson), cx)))
            .child(
                // the number of a paragraph, as in a book of rules
                div()
                    .flex_none()
                    .w(u(30.0))
                    .font_family(MONO)
                    .text_size(u(17.0))
                    .line_height(u(22.0))
                    .text_color(ink(p.soft))
                    .child(silent(format!("§{}", place + 1))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.5))
                            .line_height(u(21.0))
                            .font_weight(FontWeight::BOLD)
                            .child(silent(name)),
                    )
                    .child(
                        div()
                            .text_size(u(13.5))
                            .line_height(u(18.0))
                            .text_color(ink(p.soft))
                            .child(silent(tr(cx, lesson.about))),
                    ),
            )
            .child(if read {
                any(icon(Icon::Check, 18.0).text_color(ink(p.clear)))
            } else {
                any(div()
                    .flex_none()
                    .text_size(u(13.0))
                    .text_color(ink(p.soft))
                    .child(silent(time)))
            })
    }

    fn part(&self, place: usize, part: &Part, cx: &App) -> AnyElement {
        let p = palette(cx);
        let words = |key: &'static str| {
            div()
                .text_size(u(16.0))
                .line_height(u(25.0))
                .child(text(tr(cx, key)))
        };
        match part {
            Part::Text(key) => any(div().id(("part", place)).child(words(key))),
            Part::Steps(steps) => {
                let steps = steps.iter().enumerate().map(|(number, key)| {
                    div()
                        .id(("step", number))
                        .flex()
                        .gap(u(12.0))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(u(26.0))
                                .rounded(u(3.0))
                                .bg(ink(p.raised))
                                .text_color(ink(p.ink))
                                .font_family(MONO)
                                .text_size(u(14.0))
                                .child(text((number + 1).to_string())),
                        )
                        .child(words(key).flex_1().min_w_0())
                });
                any(div()
                    .id(("part", place))
                    .flex()
                    .flex_col()
                    .gap(u(10.0))
                    .children(steps))
            }
            Part::Remember(key) => any(div()
                .id(("part", place))
                .flex()
                .gap(u(12.0))
                .p(u(14.0))
                .border_l_4()
                .border_color(ink(p.ink))
                .bg(ink(p.raised))
                .child(words(key).flex_1().min_w_0())),
            Part::Signals(signals) => {
                let signals = signals.iter().enumerate().map(|(number, (lights, name, about))| {
                    div()
                        .id(("signal", number))
                        .flex()
                        .items_center()
                        .gap(u(18.0))
                        .py(u(8.0))
                        .border_b_1()
                        .border_color(ink(p.line))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .justify_center()
                                .w(u(44.0))
                                .child(signal(lights, 14.0)),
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
                                        .line_height(u(22.0))
                                        .font_weight(FontWeight::BOLD)
                                        .child(text(tr(cx, name))),
                                )
                                .child(
                                    div()
                                        .text_size(u(15.0))
                                        .line_height(u(21.0))
                                        .child(text(tr(cx, about))),
                                ),
                        )
                });
                any(div().id(("part", place)).flex().flex_col().children(signals))
            }
            Part::Keys(actions) => any(self.keys(place, actions, cx)),
        }
    }

    /// The keys of the player for some actions. While they aren't known the lesson does without.
    fn keys(&self, place: usize, actions: &'static [&'static str], cx: &App) -> Div {
        let p = palette(cx);
        let Some(keys) = self.keys.ready() else {
            return div();
        };
        let rows = learn::keys(actions, keys, look(cx).language)
            .into_iter()
            .enumerate();
        let rows = rows.map(|(number, (name, chords))| {
            let none = chords.is_empty();
            div()
                .id(("key", number))
                .flex()
                .items_center()
                .gap(u(10.0))
                .py(u(4.0))
                .border_b_1()
                .border_color(ink(p.line))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(u(15.0))
                        .line_height(u(20.0))
                        .child(text(name)),
                )
                .children(
                    chords
                        .into_iter()
                        .take(3)
                        .enumerate()
                        .map(|(number, chord)| div().id(("chord", number)).child(cap(chord, cx))),
                )
                .when(none, |this| this.child(faint(tr(cx, "keys.none"), cx)))
        });
        div().child(
            div()
                .id(("part", place))
                .flex()
                .flex_col()
                .child(faint(tr(cx, "learn.keys"), cx).pb(u(4.0)))
                .children(rows.collect::<Vec<_>>()),
        )
    }

    fn page(&self, lesson: &'static Lesson, narrow: bool, cx: &mut Context<Self>) -> Div {
        let read = self.desk.read(cx).memory.lessons.contains(lesson.id);
        let parts: Vec<_> = lesson
            .parts
            .iter()
            .enumerate()
            .map(|(place, part)| self.part(place, part, cx))
            .collect();
        let back = button("back", Kind::Quiet, Some(Icon::Left), tr(cx, "learn.back"), cx)
            .on_click(cx.listener(|learn, _, _, cx| learn.show(None, cx)));
        let content = div()
            .flex()
            .flex_col()
            .gap(u(18.0))
            .max_w(u(700.0))
            .when(narrow, |this| this.child(div().flex().child(back)))
            .child(
                div()
                    .id("lesson-title")
                    .role(gpui_kit::Role::Heading)
                    .text_size(u(26.0))
                    .line_height(u(33.0))
                    .font_weight(FontWeight::BOLD)
                    .child(text(tr(cx, lesson.title))),
            )
            .children(parts)
            .child(
                div().flex().pt(u(4.0)).child(
                    button(
                        "finish",
                        Kind::Go,
                        Some(Icon::Check),
                        tr(cx, if read { "learn.next" } else { "learn.finish" }),
                        cx,
                    )
                    .on_click(cx.listener(move |learn, _, _, cx| learn.finish(lesson, cx))),
                ),
            );
        card(cx)
            .size_full()
            .child(scroll("lesson", &self.page, content.p(u(18.0))))
    }

    fn all_read(&self, cx: &mut Context<Self>) -> Div {
        let go = button("to-drive", Kind::Go, Some(Icon::Go), tr(cx, "learn.to_drive"), cx).on_click(
            cx.listener(|learn, _, _, cx| learn.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx))),
        );
        card(cx).size_full().child(crate::ui::states::empty(
            tr(cx, "learn.all"),
            tr(cx, "learn.all.about"),
            Some(go),
            cx,
        ))
    }
}

/// A key as it is on the keyboard.
pub fn cap(name: impl Into<gpui_kit::SharedString>, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex_none()
        .px(u(7.0))
        .rounded(u(3.0))
        .border_1()
        .border_b_2()
        .border_color(ink(p.quiet))
        .bg(ink(p.ground))
        .text_color(ink(p.ink))
        .font_family(MONO)
        .text_size(u(13.5))
        .line_height(u(20.0))
        .child(text(name))
}

impl Render for Learn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = room(window, cx) >= 1000.0;
        let done = learn::done(&self.desk.read(cx).memory.lessons);
        let rows: Vec<_> = LESSONS
            .iter()
            .enumerate()
            .map(|(place, lesson)| self.row(place, lesson, cx))
            .collect();
        let list = (wide || self.open.is_none()).then(|| {
            card(cx)
                .size_full()
                .child(scroll(
                    "lessons",
                    &self.list,
                    div().flex().flex_col().children(rows),
                ))
                .child(
                    faint(
                        trf(
                            cx,
                            "learn.done",
                            &[("done", &done.to_string()), ("all", &LESSONS.len().to_string())],
                        ),
                        cx,
                    )
                    .p(u(10.0))
                    .border_t_1()
                    .border_color(ink(palette(cx).line)),
                )
        });
        let page = match self.open {
            Some(lesson) => Some(self.page(lesson, !wide, cx)),
            None if wide => Some(self.all_read(cx)),
            None => None,
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .child(head(tr(cx, "nav.learn"), tr(cx, "learn.about"), cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(u(14.0))
                    .children(list.map(|list| {
                        let column = div().h_full().child(list);
                        if wide {
                            column.flex_none().w(u(370.0))
                        } else {
                            column.flex_1().min_w_0()
                        }
                    }))
                    .children(page.map(|page| div().flex_1().min_w_0().h_full().child(page))),
            )
    }
}
