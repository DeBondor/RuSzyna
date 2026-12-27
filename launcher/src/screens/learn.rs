// SPDX-License-Identifier: MPL-2.0
//! The lessons: on the left all of them in their order, and beside them the one which is read, with the keys it needs and a drive to try
//! it on.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, BoxShadow, Context, Div, Entity, FocusHandle, Role, ScrollHandle, SharedString,
    Subscription, UniformListScrollHandle, Window, div, point, px,
};
use rsz_launcher_core::launcher::{DutyKind, Request, Response};
use rsz_launcher_core::settings::keys::{Keys, Place as Where};
use rsz_launcher_core::train::Car;

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::load::Load;
use crate::logic::learn::{self, LESSONS, Lesson, Part, Trial};
use crate::stage::Sight;
use crate::stage::photograph::Place;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::rows::Rows;
use crate::ui::signal::signal;
use crate::ui::{Kind, any, button, duty, faint, heading, lamp, page, ring, room, text};

/// With so much room beside the board the keys stand beside the lesson.
const BESIDE: f32 = 760.0;
/// The widest a line of prose may be, to be read with ease.
const PROSE: f32 = 640.0;

/// Where the picture of this page is, in a window of this size.
pub fn picture(size: (f32, f32)) -> Place {
    page::picture(size, false, 0.0)
}

/// The lessons.
pub struct Learn {
    desk: Entity<Desk>,
    open: &'static Lesson,
    /// With little room the list gives way to the lesson which was chosen.
    looking: bool,
    keys: Load<Box<Keys>>,
    list: (FocusHandle, UniformListScrollHandle),
    page: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Learn {
    /// Asks for the keys of the player, which the lessons name.
    pub fn new(desk: Entity<Desk>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |learn, _, news, cx| match news {
                // the keys may have been changed meanwhile, and the picture was that of another page
                News::Went(Screen::Learn) => {
                    learn.ask_keys(cx);
                    learn.show_sight(cx);
                }
                News::BoardChanged => learn.show_sight(cx),
                _ => {}
            }),
        ];
        let mut learn = Self {
            open: learn::next(&desk.read(cx).memory.lessons).unwrap_or(&LESSONS[0]),
            looking: false,
            desk,
            keys: Load::Waiting,
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            page: ScrollHandle::new(),
            _watching: watching,
        };
        learn.ask_keys(cx);
        learn.show_sight(cx);
        learn
    }

    fn ask_keys(&mut self, cx: &mut Context<Self>) {
        let request = Request::Keys {
            place: Where::Driving,
            search: String::new(),
        };
        ask(&self.desk.read(cx).backend(), request, cx, |learn, result, cx| {
            learn.keys = answer!(result, Response::Keys(keys) => keys).into();
            cx.notify();
        });
    }

    /// Shows the picture which goes with the lesson.
    fn show_sight(&self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        if desk.screen != Screen::Learn {
            return;
        }
        let (stage, width) = (desk.stage.clone(), desk.width);
        let goods = matches!(self.open.trial, Trial::Freight | Trial::Light);
        let sight = Sight {
            cars: &[Car::default()],
            led: 0,
            series: self.open.series,
            kind: if goods {
                DutyKind::Freight
            } else {
                DutyKind::Passenger
            },
            wires: self.open.trial != Trial::Light,
            seed: self.open.id,
        };
        stage.show_photo(sight, width, cx);
    }

    fn show(&mut self, lesson: &'static Lesson, cx: &mut Context<Self>) {
        if self.open.id != lesson.id {
            self.open = lesson;
            self.page.set_offset(gpui_kit::Point::default());
            self.show_sight(cx);
        }
        cx.notify();
    }

    /// Notes that the lesson was read, and turns the page.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let lesson = self.open;
        self.desk.update(cx, |desk, cx| {
            desk.remember(
                |memory| {
                    memory.lessons.insert(lesson.id.to_owned());
                },
                cx,
            );
        });
        if let Some(next) = learn::next(&self.desk.read(cx).memory.lessons) {
            self.show(next, cx);
        }
        cx.notify();
    }

    fn is_read(&self, lesson: &Lesson, cx: &App) -> bool {
        self.desk.read(cx).memory.lessons.contains(lesson.id)
    }

    fn row(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = palette(cx);
        let Some(lesson) = LESSONS.get(place) else {
            return any(div().h(u(52.0)));
        };
        let read = self.is_read(lesson, cx);
        let state = tr(cx, if read { "learn.read" } else { "learn.unread" });
        any(div()
            .flex()
            .items_center()
            .gap(u(12.0))
            .h(u(52.0))
            .px(u(12.0))
            .child(
                div()
                    .flex_none()
                    .w(u(16.0))
                    .data()
                    .strong()
                    .child(text((place + 1).to_string())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().control().truncate().child(text(tr(cx, lesson.title))))
                    .child(
                        div()
                            .note()
                            .text_color(ink(p.soft))
                            .truncate()
                            .child(text(tr(cx, lesson.about))),
                    ),
            )
            .child(
                div()
                    .id("state")
                    .role(Role::Image)
                    .aria_label(state)
                    .flex_none()
                    .child(if read {
                        lamp(p.clear, 1.0)
                    } else {
                        lamp(p.quiet, 0.0)
                    }),
            ))
    }

    fn board(&self, cx: &mut Context<Self>) -> Div {
        let (of_row, of_pick, of_open) = (cx.entity(), cx.entity(), cx.entity());
        let pick = |learn: &Entity<Self>, place: usize, cx: &mut App| {
            learn.update(cx, |learn, cx| {
                if let Some(lesson) = LESSONS.get(place) {
                    learn.looking = true;
                    learn.show(lesson, cx);
                }
            });
        };
        let rows = Rows {
            id: "lessons",
            label: tr(cx, "nav.learn"),
            count: LESSONS.len(),
            chosen: Some(learn::place(self.open)),
            heading: None,
        };
        div()
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .pt(u(12.0))
            .pl(u(8.0))
            .pr(u(4.0))
            .child(rows.show(
                &self.list.0,
                &self.list.1,
                move |place, _, cx| of_row.update(cx, |learn, cx| learn.row(place, cx)),
                move |place, _, cx| pick(&of_pick, place, cx),
                move |place, _, cx| pick(&of_open, place, cx),
                cx,
            ))
    }

    fn part(&self, place: usize, part: &Part, width: f32, cx: &App) -> AnyElement {
        let p = palette(cx);
        match part {
            // the first words are what the lesson is about
            Part::Text(key) if place == 0 => any(div()
                .id(("part", place))
                .max_w(u(PROSE))
                .lead()
                .child(text(tr(cx, key)))),
            Part::Text(key) => any(div()
                .id(("part", place))
                .max_w(u(PROSE))
                .prose()
                .child(text(tr(cx, key)))),
            Part::Steps(steps) => {
                let steps = steps.iter().enumerate().map(|(number, key)| {
                    div()
                        .id(("step", number))
                        .flex()
                        .gap(u(12.0))
                        .child(
                            div()
                                .flex_none()
                                .w(u(16.0))
                                .pt(u(1.0))
                                .data()
                                .strong()
                                .text_color(ink(p.soft))
                                .child(text((number + 1).to_string())),
                        )
                        .child(div().flex_1().min_w_0().prose().child(text(tr(cx, key))))
                });
                any(div()
                    .id(("part", place))
                    .flex()
                    .flex_col()
                    .gap(u(10.0))
                    .max_w(u(PROSE))
                    .children(steps))
            }
            Part::Remember(key) => any(div()
                .id(("part", place))
                .max_w(u(PROSE))
                .lead()
                .strong()
                .child(text(tr(cx, key)))),
            Part::Signals(signals) => {
                // two beside each other where there is room
                let wide = if width >= 600.0 {
                    (width - 32.0) / 2.0
                } else {
                    width
                };
                let signals = signals.iter().enumerate().map(|(number, (lights, name, about))| {
                    div()
                        .id(("signal", number))
                        .flex()
                        .items_start()
                        .gap(u(20.0))
                        .w(u(wide.min(420.0)))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .justify_center()
                                .w(u(28.0))
                                .child(signal(lights, 12.0)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(u(4.0))
                                .pt(u(4.0))
                                .child(div().lead().strong().child(text(tr(cx, name))))
                                .child(div().prose().child(text(tr(cx, about)))),
                        )
                });
                any(div()
                    .id(("part", place))
                    .flex()
                    .flex_wrap()
                    .gap_x(u(32.0))
                    .gap_y(u(20.0))
                    .children(signals))
            }
            Part::Keys(actions) => any(div()
                .id(("part", place))
                .max_w(u(PROSE))
                .children(self.keys(actions, cx))),
        }
    }

    /// The keys of the player for some actions. While they aren't known the lesson does without.
    fn keys(&self, actions: &'static [&'static str], cx: &App) -> Option<Div> {
        let p = palette(cx);
        let keys = self.keys.ready()?;
        let rows = learn::keys(actions, keys, look(cx).language)
            .into_iter()
            .enumerate();
        let rows = rows.map(|(number, (name, chords))| {
            let none = chords.is_empty();
            let chords = chords.into_iter().take(2).enumerate().map(|(place, chord)| {
                let caps = learn::caps(&chord).into_iter().enumerate();
                let caps = caps.map(|(place, key)| {
                    div()
                        .id(("cap", place))
                        .child(cap(SharedString::from(key.to_owned()), cx))
                });
                div()
                    .id(("chord", place))
                    .flex()
                    .gap(u(4.0))
                    .children(caps.collect::<Vec<_>>())
            });
            div()
                .id(("key", number))
                .flex()
                .items_center()
                .gap(u(16.0))
                .min_h(u(40.0))
                .py(u(4.0))
                .child(div().flex_1().min_w_0().control().child(text(name)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .items_end()
                        .gap(u(8.0))
                        .children(chords.collect::<Vec<_>>())
                        .when(none, |this| {
                            this.child(
                                div()
                                    .note()
                                    .text_color(ink(p.quiet))
                                    .child(text(tr(cx, "keys.none"))),
                            )
                        }),
                )
        });
        Some(
            div()
                .flex()
                .flex_col()
                .child(heading(tr(cx, "learn.keys")).pb(u(4.0)))
                .children(rows.collect::<Vec<_>>()),
        )
    }

    /// The drive a lesson is tried on, as it stands on the board of departures. Pressed it is chosen there.
    fn trial(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = palette(cx);
        let part = |about: &'static str| {
            div()
                .flex()
                .flex_col()
                .max_w(u(PROSE))
                .child(heading(tr(cx, "learn.try")))
                .child(faint(tr(cx, about), cx).pb(u(8.0)))
        };
        if self.open.trial == Trial::Together {
            let go = button("try", Kind::Plain, None, tr(cx, "learn.try.session"), cx).on_click(cx.listener(
                |learn, _, _, cx| {
                    learn.desk.update(cx, |desk, cx| desk.go(Screen::Together, cx));
                },
            ));
            return Some(part("learn.try.together").child(div().flex().child(go)));
        }
        let board = self.desk.read(cx).board.ready().cloned()?;
        let place = learn::duty(self.open, &board)?;
        let entry = board.entries.get(place)?;
        let row = Button::new("try")
            .accessibility_label(format!("{} {}", entry.time().unwrap_or_default(), entry.title))
            .w_full()
            .justify_start()
            .rounded(u(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .on_click(cx.listener(move |learn, _, _, cx| {
                learn.desk.update(cx, |desk, cx| {
                    desk.take_duty(place, cx);
                    desk.go(Screen::Drive, cx);
                });
            }))
            .child(duty::departure(entry, false, cx).flex_1().min_w_0());
        Some(part("learn.try.about").child(div().ml(u(-12.0)).child(row)))
    }

    /// The end of the lesson: it was read, or on to the next one.
    fn end(&self, cx: &mut Context<Self>) -> Option<Div> {
        let deed = if self.is_read(self.open, cx) {
            let next = learn::after(self.open)?;
            let words = trf(cx, "learn.next", &[("lesson", &tr(cx, next.title))]);
            button("finish", Kind::Plain, None, words, cx)
                .on_click(cx.listener(move |learn, _, _, cx| learn.show(next, cx)))
        } else {
            button("finish", Kind::Go, None, tr(cx, "learn.finish"), cx)
                .on_click(cx.listener(|learn, _, _, cx| learn.finish(cx)))
        };
        Some(div().flex().child(deed))
    }

    fn told(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let lesson = self.open;
        let back = (!page::is_two(window, cx)).then(|| {
            div().pb(u(12.0)).child(
                button("back", Kind::Plain, Some(Icon::Left), tr(cx, "learn.back"), cx).on_click(
                    cx.listener(|learn, _, _, cx| {
                        learn.looking = false;
                        cx.notify();
                    }),
                ),
            )
        });
        let facts = trf(
            cx,
            "learn.facts",
            &[
                ("number", &(learn::place(lesson) + 1).to_string()),
                ("all", &LESSONS.len().to_string()),
                ("count", &lesson.minutes.to_string()),
            ],
        );
        let hero = div()
            .flex()
            .flex_col()
            .items_start()
            .children(back)
            .child(page::name_on_picture(
                tr(cx, lesson.title),
                Some(facts),
                window,
                cx,
            ));
        let here = if cx.reduce_motion() {
            1.0
        } else {
            appeared(SharedString::new_static(lesson.id), MOVE, window, cx)
        };
        let width = page::beside(window, cx) - 50.0;
        let keys = lesson.parts.iter().find_map(|part| match part {
            Part::Keys(actions) => Some(*actions),
            _ => None,
        });
        let two = page::beside(window, cx) >= BESIDE && keys.is_some();
        let parts = lesson.parts.iter().enumerate();
        let parts: Vec<_> = parts
            .filter(|(_, part)| !two || !matches!(part, Part::Keys(_)))
            .map(|(place, part)| self.part(place, part, width, cx))
            .collect();
        let read = div()
            .flex()
            .flex_col()
            .gap(u(20.0))
            .min_w_0()
            .children(parts)
            .children(self.end(cx).map(|end| end.pt(u(4.0))));
        let trial = self.trial(cx);
        let content = div().id("told").opacity(here).pb(u(24.0)).flex();
        let content = if two {
            let keys = keys.and_then(|actions| self.keys(actions, cx));
            content
                .items_start()
                .gap(u(56.0))
                .child(read.flex_1().max_w(u(PROSE)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(u(28.0))
                        .w(u((width * 0.4).clamp(280.0, 400.0)))
                        .children(keys)
                        .children(trial),
                )
        } else {
            content.flex_col().gap(u(28.0)).child(read).children(trial)
        };
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = page::shares(size, false, 0.0);
        page::told("lesson", shares, hero, None, content, &self.page)
    }
}

/// A key as it is on the keyboard: a cap one looks at from above, with its front edge below.
pub fn cap(name: impl Into<SharedString>, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(u(28.0))
        .h(u(28.0))
        .mb(u(3.0))
        .px(u(9.0))
        .rounded(u(6.0))
        .bg(ink(p.chosen))
        .shadow(vec![BoxShadow {
            color: ink(p.quiet),
            offset: point(px(0.0), px(2.5 * look(cx).scale)),
            blur_radius: px(0.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .text_color(ink(p.ink))
        .data()
        .strong()
        .child(text(name))
}

impl Render for Learn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (board, told) = page::seen(self.looking, window, cx);
        let board = board.then(|| self.board(cx));
        let told = told.then(|| self.told(window, cx));
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(page::with_board(board, told, window, cx))
    }
}
