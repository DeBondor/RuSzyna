// SPDX-License-Identifier: MPL-2.0
//! The driver: which vehicles and which lines they know, what others see of them, and what becomes of the log.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Window, div, relative};
use rsz_launcher_core::launcher::{ProfileView, Request};
use rsz_launcher_core::profile::{ExportFormat, Series};

use super::Log;
use crate::format;
use crate::logic::log as logic;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::switch;
use crate::ui::input::field;
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::{Kind, any, button, faint, heading, page, room, text, wrap};

/// So many vehicles and lines are shown before the player asks for all.
const FEW: usize = 6;
/// With so much room beside the board there are two columns.
const BESIDE: f32 = 760.0;

impl Log {
    /// The part beside the board, about the driver.
    pub(super) fn driver(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(profile) = self.profile.ready().cloned() else {
            return div();
        };
        let language = look(cx).language;
        let has = !profile.drives.is_empty();
        let facts = has.then(|| {
            let mut sums = self.sums(&profile, cx);
            let all = &profile.statistics;
            if all.stops > 0 {
                let part = format::percent(f64::from(all.on_time) / f64::from(all.stops), language);
                sums.push(trf(cx, "log.punctual", &[("part", &part)]).to_string());
            }
            sums.join(" · ").into()
        });
        let hero = div()
            .flex()
            .flex_col()
            .items_start()
            .children(self.back(window, cx))
            .child(page::name_on_picture(
                self.driver_name(&profile, cx),
                facts,
                window,
                cx,
            ));
        let here = if cx.reduce_motion() {
            1.0
        } else {
            appeared("told-driver", MOVE, window, cx)
        };
        let known = has.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(u(32.0))
                .children(self.vehicles(&profile, cx))
                .children(self.lines(&profile, cx))
                .children(self.all_known(&profile, cx))
        });
        let own = div()
            .flex()
            .flex_col()
            .gap(u(32.0))
            .child(self.identity(&profile, window, cx))
            .child(self.black_box(cx))
            .when(has, |this| this.child(self.whole(cx)));
        let content = div().id("told").opacity(here).pb(u(24.0));
        let content = if page::beside(window, cx) >= BESIDE && has {
            content
                .flex()
                .items_start()
                .gap(u(48.0))
                .children(known.map(|known| known.flex_1().min_w_0()))
                .child(own.flex_none().w(u(320.0)))
        } else {
            content
                .flex()
                .flex_col()
                .gap(u(32.0))
                .max_w(u(640.0))
                .children(known)
                .child(own)
        };
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = page::shares(size, false, 0.0);
        page::told("driver-side", shares, hero, None, content, &self.side)
    }

    fn vehicles(&self, profile: &ProfileView, cx: &Context<Self>) -> Option<Div> {
        let series = &profile.statistics.series;
        let most = if self.all_known { series.len() } else { FEW };
        let rows = series.iter().take(most).enumerate();
        let rows: Vec<_> = rows
            .map(|(place, series)| self.vehicle(place, series, cx))
            .collect();
        (!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .child(heading(tr(cx, "log.series")).pb(u(4.0)))
                .children(rows)
        })
    }

    /// A series of vehicles: how well it is known, and how far it is to the next stage, as a line which fills.
    fn vehicle(&self, place: usize, series: &Series, cx: &Context<Self>) -> AnyElement {
        let look = look(cx);
        let p = look.palette;
        let left = series.next.map(|next| {
            let next = tr(cx, logic::qualification(next)).to_lowercase();
            if logic::needs_a_better_score(series) && series.kilometres_left <= 0.0 && series.drives_left == 0
            {
                return trf(
                    cx,
                    "log.needs_score",
                    &[("next", &next), ("score", &format!("{:.0}", series.score_needed))],
                );
            }
            let mut left = Vec::new();
            if series.kilometres_left > 0.0 {
                left.push(format::kilometres(series.kilometres_left, look.language));
            }
            if series.drives_left > 0 {
                left.push(trn(cx, "count.drives", series.drives_left as usize).to_string());
            }
            trf(cx, "log.left", &[("next", &next), ("left", &left.join(", "))])
        });
        let driven = [
            tr(cx, logic::qualification(series.qualification)).to_string(),
            trn(cx, "count.drives", series.drives as usize).to_string(),
            format::kilometres(series.kilometres, look.language),
        ];
        any(div()
            .id(("series", place))
            .flex()
            .flex_col()
            .justify_center()
            .py(u(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(16.0))
                    .child(
                        div()
                            .flex_none()
                            .w(u(72.0))
                            .control()
                            .strong()
                            .truncate()
                            .child(text(series.name.clone())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .data()
                            .truncate()
                            .child(text(driven.join(" · "))),
                    ),
            )
            .children(logic::way(series).map(|part| {
                div()
                    .ml(u(88.0))
                    .mt(u(6.0))
                    .mb(u(4.0))
                    .h(u(2.0))
                    .rounded_full()
                    .bg(ink(p.line))
                    .child(div().h_full().w(relative(part)).rounded_full().bg(ink(p.ink)))
            }))
            .children(left.map(|left| div().pl(u(88.0)).child(faint(left, cx)))))
    }

    fn lines(&self, profile: &ProfileView, cx: &Context<Self>) -> Option<Div> {
        let p = palette(cx);
        let language = look(cx).language;
        let lines = logic::lines(&profile.drives);
        let most = if self.all_known { lines.len() } else { FEW };
        let rows = lines.iter().take(most).enumerate().map(|(place, line)| {
            let way = format::kilometres(line.kilometres, language);
            div()
                .id(("line", place))
                .flex()
                .items_center()
                .gap(u(16.0))
                .h(u(32.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .control()
                        .truncate()
                        .child(text(self.scenery(&line.scenery, cx))),
                )
                .child(div().flex_none().data().text_color(ink(p.soft)).child(text(trn(
                    cx,
                    "count.drives",
                    line.drives,
                ))))
                .child(div().flex_none().w(u(64.0)).text_right().data().child(text(way)))
        });
        let rows: Vec<_> = rows.collect();
        (!rows.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .child(heading(tr(cx, "log.lines")).pb(u(4.0)))
                .children(rows)
        })
    }

    /// The way to all vehicles and lines, when there are more than are shown.
    fn all_known(&self, profile: &ProfileView, cx: &mut Context<Self>) -> Option<Div> {
        let more = profile.statistics.series.len() > FEW || logic::lines(&profile.drives).len() > FEW;
        more.then(|| {
            let key = if self.all_known { "log.fewer" } else { "log.all" };
            div().flex().ml(u(-10.0)).mt(u(-16.0)).child(
                button("all-known", Kind::Quiet, None, tr(cx, key), cx).on_click(cx.listener(
                    |log, _, _, cx| {
                        log.all_known = !log.all_known;
                        cx.notify();
                    },
                )),
            )
        })
    }

    /// What others see of the driver.
    fn identity(&self, profile: &ProfileView, window: &Window, cx: &mut Context<Self>) -> Div {
        let has = profile.player.avatar.is_some();
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(heading(tr(cx, "log.identity")))
            .child(field("name", None, &self.name, window, cx).w_full())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(12.0))
                    .child(self.portrait(profile, 56.0, cx))
                    .child(
                        button("avatar", Kind::Plain, None, tr(cx, "log.avatar"), cx)
                            .on_click(cx.listener(|log, _, window, cx| log.choose_avatar(window, cx))),
                    )
                    .when(has, |this| {
                        this.child(
                            button("avatar-away", Kind::Quiet, None, tr(cx, "log.avatar.away"), cx).on_click(
                                cx.listener(|log, _, window, cx| {
                                    log.send(Request::SetAvatar { path: None }, window, cx);
                                }),
                            ),
                        )
                    }),
            )
    }

    /// What can be done with the log as a whole.
    fn whole(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(8.0))
            .child(heading(tr(cx, "log.whole")).pb(u(4.0)))
            .child(
                wrap(8.0)
                    .child(
                        button("html", Kind::Plain, None, tr(cx, "log.html"), cx)
                            .on_click(cx.listener(|log, _, _, cx| log.export(ExportFormat::Html, cx))),
                    )
                    .child(
                        button("csv", Kind::Plain, None, tr(cx, "log.csv"), cx)
                            .on_click(cx.listener(|log, _, _, cx| log.export(ExportFormat::Csv, cx))),
                    ),
            )
            .child(switch(
                "with-name",
                tr(cx, "log.with_name"),
                self.with_name,
                move |on, _, cx| {
                    this.update(cx, |log, cx| {
                        log.with_name = on;
                        cx.notify();
                    });
                },
                cx,
            ))
            .child(
                button("forget-all", Kind::Grave, None, tr(cx, "log.forget_all.yes"), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.forget(None, cx))),
            )
    }
}
