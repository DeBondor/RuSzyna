// SPDX-License-Identifier: MPL-2.0
//! The driver's log: who drives, what was driven and how well, and the vehicles one knows.

use gpui_kit::base::Button;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, FocusHandle, FontWeight, ObjectFit, PathPromptOptions, ScrollHandle,
    Subscription, UniformListScrollHandle, Window, div, img, relative,
};
use rsz_launcher_core::date::Date;
use rsz_launcher_core::launcher::{DriveRow, ProfileView, Request, Response};
use rsz_launcher_core::profile::{ExportFormat, Series};
use rsz_launcher_core::text::{Language, Level};

use crate::answer;
use crate::ask::ask;
use crate::assets::{Icon, MONO};
use crate::desk::{Desk, News, Screen};
use crate::format;
use crate::load::Load;
use crate::logic::log::{mistakes, mode, needs_a_better_score, qualification, way};
use crate::screens::together::{home, tell_written};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{segments, switch};
use crate::ui::input::{field, field_state, name};
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, waiting};
use crate::ui::{
    Kind, any, badge, button, card, fact, faint, head, icon, icon_button, ring, room, scroll, text, title,
    wrap,
};

/// What the list shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Drives,
    Series,
}

/// The driver's log.
pub struct Log {
    desk: Entity<Desk>,
    profile: Load<Box<ProfileView>>,
    name: Entity<InputState>,
    chosen: Option<usize>,
    tab: Tab,
    with_name: bool,
    list: (FocusHandle, UniformListScrollHandle),
    side: ScrollHandle,
    series: ScrollHandle,
    language: Language,
    _watching: Vec<Subscription>,
}

impl Log {
    /// Asks for the log.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = field_state(tr(cx, "log.name"), "", window, cx);
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe_in(&desk, window, |log, _, news, window, cx| {
                if *news == News::DriveEnded {
                    log.load(window, cx);
                }
            }),
            // Enter and leaving the field keep the name
            cx.subscribe_in(&name, window, |log, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    log.set_name(window, cx);
                }
            }),
        ];
        let mut log = Self {
            desk,
            profile: Load::Waiting,
            name,
            chosen: None,
            tab: Tab::Drives,
            with_name: true,
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            side: ScrollHandle::new(),
            series: ScrollHandle::new(),
            language: look(cx).language,
            _watching: watching,
        };
        log.name_fields(window, cx);
        log.load(window, cx);
        log
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        let (label, words) = (tr(cx, "log.name"), tr(cx, "log.name.words"));
        self.name.update(cx, |state, cx| {
            name(state, label);
            state.set_placeholder(words, window, cx);
        });
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send(Request::Profile {}, window, cx);
    }

    fn send(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |log, result, cx| {
                match answer!(result, Response::Profile(profile) => profile) {
                    Ok(profile) => {
                        let name = profile.player.name.clone();
                        let known = log.profile.ready().map(|profile| profile.player.name.clone());
                        log.chosen = log.chosen.filter(|chosen| *chosen < profile.drives.len());
                        log.profile = Load::Ready(profile);
                        // what the player is typing isn't taken from under their hands
                        if known.as_ref() != Some(&name) {
                            let field = log.name.clone();
                            cx.defer(move |cx| {
                                let _gone = handle.update(cx, |_, window, cx| {
                                    field.update(cx, |state, cx| state.set_value(name, window, cx));
                                });
                            });
                            log.desk.update(cx, |desk, cx| desk.ask_state(cx));
                        }
                    }
                    Err(message) if log.profile.ready().is_some() => {
                        log.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                    }
                    Err(message) => log.profile = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    fn set_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().trim().to_owned();
        let known = self.profile.ready().map(|profile| profile.player.name.clone());
        if known.is_some_and(|known| known != typed) {
            self.send(Request::SetName { name: typed }, window, cx);
        }
    }

    fn choose_avatar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(cx, "log.avatar")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let _gone = this.update_in(cx, |this, window, cx| {
                    this.send(Request::SetAvatar { path: Some(path) }, window, cx);
                });
            }
        })
        .detach();
    }

    fn export(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        let file = match format {
            ExportFormat::Html => "ruszyna.html",
            ExportFormat::Csv => "ruszyna.csv",
        };
        let asked = cx.prompt_for_new_path(&home(), Some(file));
        let with_name = self.with_name;
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else {
                return;
            };
            let _gone = this.update(cx, |this, cx| {
                let request = Request::ExportDrives {
                    to,
                    format,
                    with_name,
                };
                ask(&this.desk.read(cx).backend(), request, cx, |this, result, cx| {
                    tell_written(&this.desk, answer!(result, Response::File(file) => file), cx);
                });
            });
        })
        .detach();
    }

    /// Forgets a drive, or all of them, after a question.
    fn forget(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let words = if id.is_some() {
            (
                tr(cx, "log.forget"),
                tr(cx, "log.forget.body"),
                tr(cx, "log.forget.yes"),
            )
        } else {
            (
                tr(cx, "log.forget_all"),
                tr(cx, "log.forget_all.body"),
                tr(cx, "log.forget_all.yes"),
            )
        };
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |window, cx| {
                    let id = id.clone();
                    let _gone = this.update(cx, |this, cx| {
                        this.chosen = None;
                        this.send(Request::RemoveDrive { id }, window, cx);
                    });
                },
                cx,
            );
        });
    }

    fn player(&self, profile: &ProfileView, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let avatar = profile.player.avatar.clone();
        let has = avatar.is_some();
        // the picture as on an identity card
        let picture = Button::new("avatar")
            .accessibility_label(tr(cx, "log.avatar"))
            .flex_none()
            .w(u(62.0))
            .h(u(74.0))
            .rounded(u(3.0))
            .border_1()
            .border_color(ink(p.edge))
            .bg(ink(p.raised))
            .overflow_hidden()
            .cursor_pointer()
            .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
            .on_click(cx.listener(|log, _, window, cx| log.choose_avatar(window, cx)))
            .map(|this| match avatar {
                Some(avatar) => this.child(img(avatar).size_full().object_fit(ObjectFit::Cover)),
                None => this.child(icon(Icon::Player, 34.0).text_color(ink(p.edge))),
            });
        div().flex().items_center().gap(u(14.0)).child(picture).child(
            div()
                .flex()
                .flex_col()
                .w(u(230.0))
                .gap(u(4.0))
                .child(faint(tr(cx, "log.name"), cx))
                .child(field("name", None, &self.name, window, cx))
                .when(has, |this| {
                    this.child(
                        div().flex().child(
                            button("avatar-away", Kind::Quiet, None, tr(cx, "log.avatar.away"), cx)
                                .min_h(u(24.0))
                                .px(u(4.0))
                                .on_click(cx.listener(|log, _, window, cx| {
                                    log.send(Request::SetAvatar { path: None }, window, cx);
                                })),
                        ),
                    )
                }),
        )
    }

    fn figures(&self, profile: &ProfileView, cx: &Context<Self>) -> Div {
        let language = look(cx).language;
        let all = &profile.statistics;
        let on_time = (all.stops > 0).then(|| {
            fact(
                tr(cx, "log.on_time"),
                format::percent(f64::from(all.on_time) / f64::from(all.stops), language),
                cx,
            )
        });
        wrap(26.0)
            .child(fact(tr(cx, "log.drives"), format::whole(all.drives.into()), cx))
            .child(fact(
                tr(cx, "log.distance"),
                format::kilometres(all.kilometres, language),
                cx,
            ))
            .child(fact(tr(cx, "log.time"), format::duration(all.seconds), cx))
            .children(on_time)
            .children(
                all.score
                    .map(|score| fact(tr(cx, "log.score"), format::decimal(score, 0, language), cx)),
            )
    }

    fn row(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.profile.ready().and_then(|profile| profile.drives.get(place)) else {
            return any(div());
        };
        let look = look(cx);
        let p = look.palette;
        let day = format::day(
            row.drive.began,
            format::now(),
            look.language,
            &tr(cx, "today"),
            &tr(cx, "yesterday"),
        );
        let what = row
            .drive
            .vehicle
            .as_ref()
            .map(|vehicle| vehicle.series.clone())
            .unwrap_or_default();
        let mut facts = vec![format::duration(row.drive.seconds)];
        facts.extend(
            row.drive
                .kilometres
                .map(|way| format::kilometres(way, look.language)),
        );
        if !row.drive.train.is_empty() {
            facts.insert(0, row.drive.train.clone());
        }
        any(div()
            .flex()
            .items_center()
            .gap(u(12.0))
            .h(u(54.0))
            .px(u(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(u(92.0))
                    .child(div().text_size(u(14.0)).line_height(u(19.0)).child(text(day)))
                    .child(
                        div()
                            .font_family(MONO)
                            .text_size(u(14.0))
                            .line_height(u(19.0))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(text(what)),
                    ),
            )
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
                            .child(text(scenery_name(row))),
                    )
                    .child(faint(facts.join(" · "), cx).truncate()),
            )
            .children(mode(row).map(|key| badge(tr(cx, key), p.note)))
            .child(
                div()
                    .flex_none()
                    .w(u(44.0))
                    .text_right()
                    .font_family(MONO)
                    .text_size(u(17.0))
                    .child(text(
                        row.score
                            .map_or_else(|| "–".to_owned(), |score| format!("{score:.0}")),
                    )),
            ))
    }

    fn drive(&self, row: &DriveRow, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let drive = &row.drive;
        let id = drive.id.clone();
        let mut facts = vec![
            fact(
                tr(cx, "log.day"),
                format::date(Date::of(drive.began), language),
                cx,
            ),
            fact(tr(cx, "log.time"), format::duration(drive.seconds), cx),
        ];
        facts.extend(
            drive
                .kilometres
                .map(|way| fact(tr(cx, "log.distance"), format::kilometres(way, language), cx)),
        );
        facts.extend(
            row.score
                .map(|score| fact(tr(cx, "log.score"), format::decimal(score, 0, language), cx)),
        );
        let vehicle = drive.vehicle.as_ref().map(|vehicle| {
            let skin = vehicle.skin.as_deref().unwrap_or(&vehicle.model);
            if vehicle.series.is_empty() {
                skin.to_owned()
            } else {
                format!("{} · {skin}", vehicle.series)
            }
        });
        let mistakes: Vec<_> = mistakes(row)
            .into_iter()
            .map(|(key, times)| trn(cx, key, times as usize))
            .collect();
        let stops: Vec<_> = drive
            .stops
            .iter()
            .enumerate()
            .map(|(place, stop)| {
                let minutes = stop.late.div_euclid(60);
                let late = if stop.late.abs() < 60 {
                    tr(cx, "log.stop.on_time").to_string()
                } else {
                    format!(
                        "{}{} min",
                        if minutes > 0 { "+" } else { "−" },
                        (stop.late.abs()) / 60
                    )
                };
                div()
                    .id(("stop", place))
                    .flex()
                    .justify_between()
                    .gap(u(10.0))
                    .py(u(3.0))
                    .border_b_1()
                    .border_color(ink(p.rule))
                    .text_size(u(14.5))
                    .line_height(u(20.0))
                    .child(div().min_w_0().truncate().child(text(stop.station.clone())))
                    .child(div().flex_none().font_family(MONO).child(text(late)))
            })
            .collect();
        let classic = drive.program == rsz_launcher_core::profile::Program::Classic;
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(title(scenery_name(row), cx))
            .when(!drive.train.is_empty(), |this| {
                this.child(faint(drive.train.clone(), cx))
            })
            .children(vehicle.map(|vehicle| faint(vehicle, cx)))
            .child(wrap(24.0).children(facts))
            .when(classic, |this| this.child(faint(tr(cx, "log.classic.about"), cx)))
            .when(!mistakes.is_empty(), |this| {
                this.child(title(tr(cx, "log.mistakes"), cx)).children(
                    mistakes
                        .into_iter()
                        .enumerate()
                        .map(|(place, words)| {
                            div().id(("mistake", place)).child(crate::ui::states::notice(
                                Level::Warning,
                                words,
                                cx,
                            ))
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .when(mistakes_free(row), |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .child(icon(Icon::Check, 18.0).text_color(ink(p.clear)))
                        .child(text(tr(cx, "log.clean"))),
                )
            })
            .when(!stops.is_empty(), |this| {
                this.child(title(tr(cx, "log.stops"), cx)).children(stops)
            })
            .child(
                div().flex().child(
                    button(
                        "forget",
                        Kind::Grave,
                        Some(Icon::Bin),
                        tr(cx, "log.forget.yes"),
                        cx,
                    )
                    .on_click(cx.listener(move |log, _, _, cx| log.forget(Some(id.clone()), cx))),
                ),
            )
    }

    fn one_series(&self, place: usize, series: &Series, cx: &Context<Self>) -> AnyElement {
        let look = look(cx);
        let p = look.palette;
        let part = way(series);
        let left = series.next.map(|next| {
            let next = tr(cx, qualification(next));
            if needs_a_better_score(series) && series.kilometres_left <= 0.0 && series.drives_left == 0 {
                return trf(
                    cx,
                    "log.needs_score",
                    &[("next", &next), ("score", &format!("{:.0}", series.score_needed))],
                );
            }
            trf(
                cx,
                "log.left",
                &[
                    ("next", &next),
                    (
                        "way",
                        &format::kilometres(series.kilometres_left.max(0.0), look.language),
                    ),
                    ("drives", &trn(cx, "count.drives", series.drives_left as usize)),
                ],
            )
        });
        any(div()
            .id(("series", place))
            .flex()
            .items_center()
            .gap(u(14.0))
            .py(u(10.0))
            .border_b_1()
            .border_color(ink(p.rule))
            .child(
                // the plate on the side of a vehicle
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .min_w(u(86.0))
                    .px(u(8.0))
                    .py(u(4.0))
                    .rounded(u(2.0))
                    .bg(ink(p.sign))
                    .text_color(ink(p.on_sign))
                    .font_family(MONO)
                    .text_size(u(17.0))
                    .line_height(u(23.0))
                    .child(text(series.name.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(u(4.0))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(u(12.0))
                            .child(
                                div()
                                    .text_size(u(15.0))
                                    .line_height(u(20.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(text(tr(cx, qualification(series.qualification)))),
                            )
                            .child(faint(
                                format!(
                                    "{} · {} · {}",
                                    trn(cx, "count.drives", series.drives as usize),
                                    format::kilometres(series.kilometres, look.language),
                                    format::duration(series.seconds),
                                ),
                                cx,
                            )),
                    )
                    .children(part.map(|part| {
                        div()
                            .h(u(6.0))
                            .w_full()
                            .rounded(u(1.0))
                            .bg(ink(p.raised))
                            .border_1()
                            .border_color(ink(p.edge))
                            .child(div().h_full().w(relative(part)).bg(ink(p.ink)))
                    }))
                    .children(left.map(|left| faint(left, cx))),
            ))
    }

    fn body(&mut self, profile: &ProfileView, wide: bool, cx: &mut Context<Self>) -> Div {
        if profile.drives.is_empty() {
            let go = button("to-drive", Kind::Go, Some(Icon::Go), tr(cx, "learn.to_drive"), cx).on_click(
                cx.listener(|log, _, _, cx| log.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx))),
            );
            return card(cx).flex_1().min_h_0().child(empty(
                Icon::Log,
                tr(cx, "log.empty"),
                tr(cx, "log.empty.about"),
                Some(go),
                cx,
            ));
        }
        let this = cx.entity();
        let tabs = segments(
            "tabs",
            tr(cx, "nav.log"),
            [
                (Tab::Drives, tr(cx, "log.drives")),
                (Tab::Series, tr(cx, "log.series")),
            ],
            Some(self.tab),
            move |tab, _, cx| {
                this.update(cx, |log, cx| {
                    log.tab = tab;
                    cx.notify();
                });
            },
            cx,
        );
        let chosen = self.chosen.and_then(|chosen| profile.drives.get(chosen));
        let whole = !wide && chosen.is_some() && self.tab == Tab::Drives;
        let list = match self.tab {
            Tab::Series => {
                let rows: Vec<_> = profile
                    .statistics
                    .series
                    .iter()
                    .enumerate()
                    .map(|(place, series)| self.one_series(place, series, cx))
                    .collect();
                any(scroll(
                    "series",
                    &self.series,
                    div()
                        .flex()
                        .flex_col()
                        .px(u(8.0))
                        .child(faint(tr(cx, "log.series.about"), cx))
                        .children(rows),
                ))
            }
            Tab::Drives => {
                let (of_row, of_pick, of_open) = (cx.entity(), cx.entity(), cx.entity());
                let pick = |log: &Entity<Self>, place: usize, cx: &mut gpui_kit::App| {
                    log.update(cx, |log, cx| {
                        log.chosen = Some(place);
                        log.side.set_offset(gpui_kit::Point::default());
                        cx.notify();
                    });
                };
                let rows = Rows {
                    id: "drives",
                    label: tr(cx, "log.drives"),
                    count: profile.drives.len(),
                    chosen: self.chosen,
                };
                any(rows.show(
                    &self.list.0,
                    &self.list.1,
                    move |place, _, cx| of_row.update(cx, |log, cx| log.row(place, cx)),
                    move |place, _, cx| pick(&of_pick, place, cx),
                    move |place, _, cx| pick(&of_open, place, cx),
                    cx,
                ))
            }
        };
        let back = button("back", Kind::Quiet, Some(Icon::Left), tr(cx, "log.back"), cx).on_click(
            cx.listener(|log, _, _, cx| {
                log.chosen = None;
                cx.notify();
            }),
        );
        let side = chosen.map(|row| {
            let content = div()
                .flex()
                .flex_col()
                .gap(u(10.0))
                .when(whole, |this| this.child(div().flex().child(back)))
                .child(self.drive(row, cx));
            card(cx)
                .size_full()
                .child(scroll("drive-side", &self.side, content.p(u(10.0))))
        });
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(u(14.0))
            .when(!whole, |this| {
                this.child(
                    card(cx)
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .p(u(8.0))
                                .border_b_1()
                                .border_color(ink(palette(cx).rule))
                                .child(tabs),
                        )
                        .child(div().flex().flex_col().flex_1().min_h_0().child(list)),
                )
            })
            .when(self.tab == Tab::Drives, |this| {
                this.children(side.map(|side| {
                    let column = div().h_full().child(side);
                    if whole {
                        column.flex_1().min_w_0()
                    } else {
                        column.flex_none().w(u(370.0))
                    }
                }))
            })
    }

    fn exports(&self, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        wrap(8.0)
            .flex_none()
            .child(
                button("html", Kind::Plain, Some(Icon::Document), tr(cx, "log.html"), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.export(ExportFormat::Html, cx))),
            )
            .child(
                button("csv", Kind::Plain, Some(Icon::Copy), tr(cx, "log.csv"), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.export(ExportFormat::Csv, cx))),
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
            .child(div().flex_1())
            .child(
                icon_button("forget-all", Icon::Bin, tr(cx, "log.forget_all.yes"), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.forget(None, cx))),
            )
    }
}

fn mistakes_free(row: &DriveRow) -> bool {
    row.score.is_some() && mistakes(row).is_empty()
}

/// The scenery of a drive, without the ending of its file.
fn scenery_name(row: &DriveRow) -> String {
    let file = &row.drive.scenery;
    file.rsplit_once('.')
        .map_or(file.as_str(), |(name, _)| name)
        .to_owned()
}

impl Render for Log {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let wide = room(window, cx) >= 1000.0;
        let frame = div()
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .child(head(tr(cx, "nav.log"), tr(cx, "log.about"), cx));
        let profile = match &self.profile {
            Load::Waiting => {
                return frame.child(card(cx).flex_1().child(waiting(tr(cx, "log.reading"), None, cx)));
            }
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                    .on_click(cx.listener(|log, _, window, cx| log.load(window, cx)));
                return frame.child(card(cx).flex_1().child(failed(message, Some(again), cx)));
            }
            Load::Ready(profile) => profile.clone(),
        };
        let has = !profile.drives.is_empty();
        let head = card(cx).flex_none().p(u(14.0)).child(
            wrap(30.0)
                .child(self.player(&profile, window, cx))
                .when(has, |this| this.child(self.figures(&profile, cx))),
        );
        let exports = has.then(|| self.exports(cx));
        frame
            .child(head)
            .child(self.body(&profile, wide, cx))
            .children(exports)
    }
}
