// SPDX-License-Identifier: MPL-2.0
//! Help: what is wrong and how to repair it, what is in the computer, and a report for whoever helps.

mod crashes;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, ScrollHandle, SharedString, Subscription, Window, div};
use rsz_launcher_core::diagnosis::{Diagnosis, Finding, Repair};
use rsz_launcher_core::launcher::{HardwareView, Request, Response};
use rsz_launcher_core::run::{CrashReport, SafeMode};
use rsz_launcher_core::text::Level;

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, Dialog, News, Screen};
use crate::format;
use crate::load::Load;
use crate::screens::drive::{SAFE_MODES, safe_mode_name};
use crate::screens::settings::quality_name;
use crate::screens::together::{home, tell_written};
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::select;
use crate::ui::old::{card, head, title};
use crate::ui::states::{bar, notice, notices};
use crate::ui::{Kind, any, button, faint, icon, room, scroll, text, wrap};

/// Help.
pub struct Help {
    desk: Entity<Desk>,
    diagnosis: Load<Box<Diagnosis>>,
    hardware: Load<Box<HardwareView>>,
    crashes: Load<Vec<CrashReport>>,
    /// Something is being repaired.
    repairing: bool,
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Help {
    /// Looks for problems.
    pub fn new(desk: Entity<Desk>, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&desk, |help, _, news, cx| {
                if matches!(news, News::Went(Screen::Help) | News::DriveEnded) {
                    help.diagnose(cx);
                    help.ask_crashes(cx);
                }
            }),
        ];
        let mut help = Self {
            desk,
            diagnosis: Load::Waiting,
            hardware: Load::Waiting,
            crashes: Load::Waiting,
            repairing: false,
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        help.diagnose(cx);
        help.ask_crashes(cx);
        ask(
            &help.desk.read(cx).backend(),
            Request::Hardware {},
            cx,
            |help, result, cx| {
                help.hardware = answer!(result, Response::Hardware(hardware) => hardware).into();
                cx.notify();
            },
        );
        help
    }

    fn diagnose(&mut self, cx: &mut Context<Self>) {
        self.diagnosis = Load::Waiting;
        ask(
            &self.desk.read(cx).backend(),
            Request::Diagnose {},
            cx,
            |help, result, cx| {
                help.diagnosis = answer!(result, Response::Diagnosis(diagnosis) => diagnosis).into();
                cx.notify();
            },
        );
        cx.notify();
    }

    fn repair(&mut self, repair: Repair, cx: &mut Context<Self>) {
        self.repairing = true;
        ask(
            &self.desk.read(cx).backend(),
            Request::Repair { repair },
            cx,
            |help, result, cx| {
                help.repairing = false;
                match answer!(result, Response::Diagnosis(diagnosis) => diagnosis) {
                    Ok(diagnosis) => {
                        help.diagnosis = Load::Ready(diagnosis);
                        help.desk.update(cx, |desk, cx| {
                            desk.tell(Level::Note, tr(cx, "help.repaired"), cx);
                            desk.ask_state(cx);
                            // what was switched on or off changes what there is to drive
                            desk.read_library(false, cx);
                        });
                    }
                    Err(message) => help.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx)),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn report(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::Report { to: None },
            cx,
            |help, result, cx| {
                help.desk.update(
                    cx,
                    |desk, cx| match answer!(result, Response::Report(report) => report) {
                        Ok(report) => desk.show(
                            Dialog::Read {
                                title: tr(cx, "help.report"),
                                text: report.into(),
                                file: None,
                            },
                            cx,
                        ),
                        Err(message) => desk.tell_failure(&message, cx),
                    },
                );
            },
        );
    }

    fn copy_report(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::Report { to: None },
            cx,
            |help, result, cx| {
                help.desk.update(
                    cx,
                    |desk, cx| match answer!(result, Response::Report(report) => report) {
                        Ok(report) => desk.copy(&report, cx),
                        Err(message) => desk.tell_failure(&message, cx),
                    },
                );
            },
        );
    }

    fn save_report(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_new_path(&home(), Some("ruszyna-report.txt"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else {
                return;
            };
            let _gone = this.update(cx, |this, cx| {
                let request = Request::Report { to: Some(to.clone()) };
                ask(
                    &this.desk.read(cx).backend(),
                    request,
                    cx,
                    move |this, result, cx| {
                        let written = answer!(result, Response::Report(_) => to);
                        tell_written(&this.desk, written, cx);
                    },
                );
            });
        })
        .detach();
    }

    fn last_log(&mut self, classic: bool, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::LastLog { classic },
            cx,
            |help, result, cx| {
                help.desk
                    .update(cx, |desk, cx| match answer!(result, Response::Log(log) => log) {
                        Ok(Some(log)) => {
                            // the errors come first: nobody finds them among thousands of lines
                            let mut words = String::new();
                            if !log.errors.is_empty() {
                                words.push_str(&tr(cx, "help.log.errors"));
                                words.push('\n');
                                words.push_str(&log.errors.join("\n"));
                                words.push_str("\n\n");
                                words.push_str(&tr(cx, "help.log.all"));
                                words.push('\n');
                            }
                            words.push_str(&log.lines.join("\n"));
                            desk.show(
                                Dialog::Read {
                                    title: tr(cx, "help.log"),
                                    text: words.into(),
                                    file: None,
                                },
                                cx,
                            );
                        }
                        Ok(None) => desk.tell(Level::Note, tr(cx, "help.log.none"), cx),
                        Err(message) => desk.tell_failure(&message, cx),
                    });
            },
        );
    }

    fn finding(&self, place: usize, finding: &Finding, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let words = finding.notice.message.text(language).to_owned();
        let deed = finding.repair.clone().map(|offer| {
            let about = offer.text.text(language).to_owned();
            let repair = offer.repair;
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(u(5.0))
                .pl(u(26.0))
                .child(faint(about, cx))
                .child(
                    button(
                        ("fix", place),
                        Kind::Plain,
                        Some(Icon::Tools),
                        tr(cx, "help.fix"),
                        cx,
                    )
                    .disabled(self.repairing)
                    .on_click(cx.listener(move |help, _, _, cx| help.repair(repair.clone(), cx))),
                )
        });
        any(div()
            .id(("finding", place))
            .flex()
            .flex_col()
            .gap(u(6.0))
            .py(u(10.0))
            .border_b_1()
            .border_color(ink(palette(cx).line))
            .child(notice(finding.notice.level, words, cx))
            .children(deed))
    }

    fn problems(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let part = div().flex().flex_col().gap(u(8.0)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(u(10.0))
                .child(title(tr(cx, "help.problems"), cx).flex_1())
                .child(
                    button(
                        "look-again",
                        Kind::Quiet,
                        Some(Icon::Reload),
                        tr(cx, "help.look_again"),
                        cx,
                    )
                    .disabled(self.diagnosis.is_waiting())
                    .on_click(cx.listener(|help, _, _, cx| help.diagnose(cx))),
                ),
        );
        match &self.diagnosis {
            Load::Waiting => part.child(bar(tr(cx, "help.looking"), None, cx)),
            Load::Failed(message) => part.child(notice(
                Level::Fault,
                message.text(look(cx).language).to_owned(),
                cx,
            )),
            Load::Ready(diagnosis) => {
                let crash = diagnosis.crash.as_ref().map(|crash| {
                    let at = rsz_launcher_core::date::Date::of(crash.at);
                    let day = format::date(at, look(cx).language);
                    let words = trf(cx, "help.crash", &[("day", &day), ("version", &crash.build)]);
                    let trace =
                        SharedString::from(format!("{}\n{}\n{}", crash.message, crash.place, crash.trace));
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(u(6.0))
                        .child(notice(Level::Warning, words, cx))
                        .child(
                            button(
                                "crash",
                                Kind::Plain,
                                Some(Icon::Document),
                                tr(cx, "help.crash.read"),
                                cx,
                            )
                            .on_click(cx.listener(move |help, _, _, cx| {
                                let text = trace.clone();
                                help.desk.update(cx, |desk, cx| {
                                    let title = tr(cx, "help.crash.read");
                                    desk.show(
                                        Dialog::Read {
                                            title,
                                            text,
                                            file: None,
                                        },
                                        cx,
                                    );
                                });
                            })),
                        )
                });
                let good = diagnosis
                    .findings
                    .iter()
                    .all(|finding| finding.notice.level == Level::Note)
                    && crash.is_none();
                let rows: Vec<_> = diagnosis
                    .findings
                    .iter()
                    .enumerate()
                    .map(|(place, finding)| self.finding(place, finding, cx))
                    .collect();
                part.when(good, |this| {
                    this.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(8.0))
                            .py(u(6.0))
                            .child(icon(Icon::Check, 20.0).text_color(ink(p.clear)))
                            .child(text(tr(cx, "help.good"))),
                    )
                })
                .children(crash)
                .children(rows)
            }
        }
    }

    fn start(&self, cx: &mut Context<Self>) -> Div {
        let of = self.desk.clone();
        let mode = self.desk.read(cx).choice.safe_mode;
        let about = match mode {
            SafeMode::Off => "safe.off.about",
            SafeMode::Low => "safe.low.about",
            SafeMode::Lowest => "safe.lowest.about",
            SafeMode::WithoutAddons => "safe.without_addons.about",
        };
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(title(tr(cx, "help.safe"), cx))
            .child(faint(tr(cx, "help.safe.about"), cx))
            .child(select(
                "safe-mode",
                tr(cx, "help.safe"),
                SAFE_MODES
                    .into_iter()
                    .map(|mode| (mode, tr(cx, safe_mode_name(mode))))
                    .collect(),
                &mode,
                move |mode, _, cx| {
                    of.update(cx, |desk, cx| {
                        desk.choice.safe_mode = *mode;
                        cx.notify();
                    });
                },
                cx,
            ))
            .child(faint(tr(cx, about), cx))
    }

    fn tell(&self, cx: &mut Context<Self>) -> Div {
        let classic = self
            .desk
            .read(cx)
            .state
            .ready()
            .and_then(|state| state.game.as_ref());
        let classic = classic.is_some_and(|game| game.found.check.has_program);
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(title(tr(cx, "help.report"), cx))
            .child(faint(tr(cx, "help.report.about"), cx))
            .child(
                wrap(8.0)
                    .child(
                        button(
                            "report",
                            Kind::Plain,
                            Some(Icon::Document),
                            tr(cx, "help.report.read"),
                            cx,
                        )
                        .on_click(cx.listener(|help, _, _, cx| help.report(cx))),
                    )
                    .child(
                        button(
                            "report-copy",
                            Kind::Plain,
                            Some(Icon::Copy),
                            tr(cx, "help.report.copy"),
                            cx,
                        )
                        .on_click(cx.listener(|help, _, _, cx| help.copy_report(cx))),
                    )
                    .child(
                        button(
                            "report-save",
                            Kind::Plain,
                            Some(Icon::Folder),
                            tr(cx, "help.report.save"),
                            cx,
                        )
                        .on_click(cx.listener(|help, _, _, cx| help.save_report(cx))),
                    ),
            )
            .child(
                wrap(8.0)
                    .child(
                        button("log", Kind::Plain, Some(Icon::Log), tr(cx, "help.log"), cx)
                            .on_click(cx.listener(|help, _, _, cx| help.last_log(false, cx))),
                    )
                    .when(classic, |this| {
                        this.child(
                            button(
                                "classic-log",
                                Kind::Plain,
                                Some(Icon::Log),
                                tr(cx, "help.log.classic"),
                                cx,
                            )
                            .on_click(cx.listener(|help, _, _, cx| help.last_log(true, cx))),
                        )
                    }),
            )
    }

    fn computer(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(title(tr(cx, "help.computer"), cx))
            .child(computer(&self.hardware, cx))
    }
}

/// What is in the computer, what may trouble the game, and which quality suits it.
pub fn computer(hardware: &Load<Box<HardwareView>>, cx: &gpui_kit::App) -> Div {
    let language = look(cx).language;
    let view = match hardware {
        Load::Waiting => return bar(tr(cx, "help.computer.looking"), None, cx),
        Load::Failed(message) => {
            return div().child(notice(Level::Fault, message.text(language).to_owned(), cx));
        }
        Load::Ready(view) => view,
    };
    let of = &view.hardware;
    let mut lines = vec![
        ("help.system", of.system.clone()),
        (
            "help.processor",
            trf(
                cx,
                "help.threads",
                &[("name", &of.processor), ("count", &of.threads.to_string())],
            )
            .to_string(),
        ),
        ("help.memory", format::memory(of.memory, language)),
    ];
    for card in &of.cards {
        let memory = card.memory.map(|memory| format::memory(memory, language));
        let all = [Some(card.name.clone()), memory, card.driver.clone()];
        lines.push((
            "help.card",
            all.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        ));
    }
    let rows = lines.into_iter().enumerate().map(|(place, (key, value))| {
        div()
            .id(("part", place))
            .flex()
            .gap(u(12.0))
            .py(u(3.0))
            .child(faint(tr(cx, key), cx).flex_none().w(u(120.0)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(u(14.5))
                    .line_height(u(20.0))
                    .child(text(value)),
            )
    });
    let quality = tr(cx, quality_name(view.suggested));
    div()
        .flex()
        .flex_col()
        .gap(u(4.0))
        .children(rows)
        .child(
            div()
                .pt(u(6.0))
                .text_size(u(14.5))
                .line_height(u(20.0))
                .child(text(trf(cx, "settings.suggested", &[("quality", &quality)]))),
        )
        .child(faint(view.reason.text(language).to_owned(), cx))
        .children(notices("hardware-notices", &view.notices, cx))
}

impl Render for Help {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = room(window, cx) >= 1000.0;
        let version = self
            .desk
            .read(cx)
            .state
            .ready()
            .map(|state| state.version.clone())
            .unwrap_or_default();
        let left = div()
            .flex()
            .flex_col()
            .gap(u(22.0))
            .flex_1()
            .min_w_0()
            .child(self.problems(cx))
            .children(self.crash_reports(cx))
            .child(self.start(cx));
        let right = div()
            .flex()
            .flex_col()
            .gap(u(22.0))
            .child(self.tell(cx))
            .child(self.computer(cx))
            .child(faint(trf(cx, "app.version", &[("version", &version)]), cx));
        let columns = if wide {
            div()
                .flex()
                .items_start()
                .gap(u(34.0))
                .child(left)
                .child(right.flex_1().min_w_0())
        } else {
            div().flex().flex_col().gap(u(22.0)).child(left).child(right)
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .child(head(tr(cx, "nav.help"), tr(cx, "help.about"), cx))
            .child(
                card(cx)
                    .flex_1()
                    .min_h_0()
                    .child(scroll("help", &self.scroll, columns.p(u(12.0)))),
            )
    }
}
