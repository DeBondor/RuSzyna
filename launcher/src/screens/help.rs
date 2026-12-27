// SPDX-License-Identifier: MPL-2.0
//! Help: what was found wrong, what goes wrong most and what to do, and a report for whoever helps.

mod crashes;
mod rows;
mod troubles;

use std::collections::HashMap;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, ScrollHandle, SharedString, Subscription, Window, div};
use rsz_launcher_core::date::Date;
use rsz_launcher_core::diagnosis::{Diagnosis, Finding, Repair};
use rsz_launcher_core::launcher::{HardwareView, Request, Response};
use rsz_launcher_core::run::{CrashNote, CrashReport};
use rsz_launcher_core::text::{Level, Message};

use crate::answer;
use crate::ask::ask;
use crate::desk::{Desk, Dialog, News, Screen};
use crate::format;
use crate::load::Load;
use crate::screens::together::{home, tell_written};
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::page::work;
use crate::ui::states::{bar, level, notice, notices};
use crate::ui::{Kind, any, button, faint, heading, icon, lamp, room, scroll, text, wrap};
use rows::{Line, Which, first_sentence};
use troubles::prose;

/// With so much room the report and the computer stand beside the rows.
const TWO: f32 = 1060.0;
/// With so much what goes wrong most stands beside what was found, too.
const THREE: f32 = 1600.0;

/// Help.
pub struct Help {
    desk: Entity<Desk>,
    diagnosis: Load<Box<Diagnosis>>,
    hardware: Load<Box<HardwareView>>,
    crashes: Load<Vec<CrashReport>>,
    /// Something is being repaired.
    repairing: bool,
    /// The rows the player has opened or shut. The others are as they come.
    turned: HashMap<Which, bool>,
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
            turned: HashMap::new(),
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

    /// Something which was found: its first sentence, and below it the rest and what can be done.
    fn finding(
        &self,
        place: usize,
        finding: &Finding,
        first: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let language = look(cx).language;
        let words = finding.notice.message.text(language);
        let (name, rest) = first_sentence(words);
        let rest = rest.map(|rest| prose(rest.to_owned()));
        let deed = finding.repair.clone().map(|offer| {
            let repair = offer.repair;
            button(
                ("fix", place),
                Kind::Plain,
                None,
                offer.text.text(language).to_owned(),
                cx,
            )
            .disabled(self.repairing)
            .on_click(cx.listener(move |help, _, _, cx| help.repair(repair.clone(), cx)))
        });
        let more = (rest.is_some() || deed.is_some()).then(|| {
            any(div()
                .flex()
                .flex_col()
                .items_start()
                .gap(u(12.0))
                .children(rest)
                .children(deed))
        });
        let line = Line {
            which: Which::Finding(words.to_owned()),
            id: ("finding", place).into(),
            sign: Some(sign(finding.notice.level, cx)),
            name: name.trim_end_matches('.').to_owned().into(),
            about: None,
        };
        self.opening(line, first, more, window, cx)
    }

    /// What the game wrote down when it stopped, where there is no report of the same.
    fn note(&self, crash: &CrashNote, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let reports = self.crashes.ready().map_or(&[][..], Vec::as_slice);
        let told = |report: &CrashReport| report.note.as_ref().is_some_and(|note| note.at == crash.at);
        if reports.iter().any(told) {
            return None;
        }
        let day = format::date(Date::of(crash.at), look(cx).language);
        let trace = SharedString::from(format!("{}\n{}\n{}", crash.message, crash.place, crash.trace));
        let read = button("crash", Kind::Plain, None, tr(cx, "help.crash.read"), cx).on_click(cx.listener(
            move |help, _, _, cx| {
                let text = trace.clone();
                help.desk.update(cx, |desk, cx| {
                    let title = tr(cx, "help.crash.read");
                    let dialog = Dialog::Read {
                        title,
                        text,
                        file: None,
                    };
                    desk.show(dialog, cx);
                });
            },
        ));
        let line = Line {
            which: Which::Note,
            id: "crash-note".into(),
            sign: Some(sign(Level::Warning, cx)),
            name: trf(cx, "help.crash", &[("day", &day), ("version", &crash.build)]),
            about: None,
        };
        let more = div().flex().flex_col().items_start().gap(u(12.0)).child(read);
        Some(self.opening(line, true, Some(any(more)), window, cx))
    }

    /// What was found on this computer. Where that is nothing, one line says so.
    fn found(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let part = div().flex().flex_col();
        let diagnosis = match &self.diagnosis {
            Load::Waiting => {
                let looking = bar(tr(cx, "help.looking"), None, cx);
                return part.child(looking.max_w(u(420.0)).min_h(u(52.0)));
            }
            Load::Failed(message) => return part.child(fault(message, cx)),
            Load::Ready(diagnosis) => diagnosis,
        };
        let crash = diagnosis.crash.as_ref();
        let crash = crash.and_then(|crash| self.note(crash, window, cx));
        let grave = |finding: &Finding| finding.notice.level != Level::Note;
        let good = crash.is_none() && !diagnosis.findings.iter().any(grave);
        let mendable = diagnosis.findings.iter().position(|one| one.repair.is_some());
        let rows: Vec<_> = diagnosis
            .findings
            .iter()
            .enumerate()
            .map(|(place, finding)| self.finding(place, finding, mendable == Some(place), window, cx))
            .collect();
        let state = if good {
            div()
                .flex()
                .items_center()
                .gap(u(12.0))
                .min_h(u(36.0))
                .child(lamp(palette(cx).clear, 1.0))
                .child(div().lead().child(text(tr(cx, "help.good"))))
        } else {
            heading(tr(cx, "help.found"))
        };
        part.child(state.pb(u(8.0))).children(crash).children(rows)
    }

    /// The report for whoever helps.
    fn ask_for_help(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(12.0))
            .child(heading(tr(cx, "help.report")))
            .child(prose(tr(cx, "help.report.about")))
            .child(
                wrap(8.0)
                    .child(
                        button("report-copy", Kind::Plain, None, tr(cx, "help.report.copy"), cx)
                            .on_click(cx.listener(|help, _, _, cx| help.copy_report(cx))),
                    )
                    .child(
                        button("report-save", Kind::Plain, None, tr(cx, "help.report.save"), cx)
                            .on_click(cx.listener(|help, _, _, cx| help.save_report(cx))),
                    )
                    .child(
                        button("report", Kind::Quiet, None, tr(cx, "help.report.read"), cx)
                            .on_click(cx.listener(|help, _, _, cx| help.report(cx))),
                    ),
            )
    }

    /// What is in the computer, in a few lines which need no captions, and what may trouble the game.
    fn computer(&self, cx: &mut Context<Self>) -> Div {
        let part = div()
            .flex()
            .flex_col()
            .gap(u(4.0))
            .child(heading(tr(cx, "help.computer")).pb(u(8.0)));
        let language = look(cx).language;
        let view = match &self.hardware {
            Load::Waiting => return part.child(bar(tr(cx, "help.computer.looking"), None, cx)),
            Load::Failed(message) => return part.child(fault(message, cx)),
            Load::Ready(view) => view,
        };
        let of = &view.hardware;
        let memory = format::memory(of.memory, language);
        let mut lines: Vec<SharedString> = Vec::new();
        for card in &of.cards {
            let memory = card.memory.map(|memory| format::memory(memory, language));
            let all = [Some(card.name.clone()), memory];
            lines.push(all.into_iter().flatten().collect::<Vec<_>>().join(", ").into());
            if let Some(driver) = &card.driver {
                lines.push(trf(cx, "help.driver", &[("driver", driver)]));
            }
        }
        let threads = [
            ("name", of.processor.as_str()),
            ("count", &of.threads.to_string()),
        ];
        lines.push(trf(cx, "help.threads", &threads));
        lines.push(trf(cx, "help.memory", &[("size", &memory)]));
        lines.push(of.system.clone().into());
        let lines = lines.into_iter().filter(|line| !line.trim().is_empty());
        let lines = lines.enumerate().map(|(place, line)| {
            div()
                .id(("part", place))
                .prose()
                .text_color(ink(palette(cx).soft))
                .child(text(line))
        });
        let lines: Vec<_> = lines.collect();
        let all = notices("hardware-notices", &view.notices, cx);
        part.children(lines).children(all.map(|all| all.pt(u(12.0))))
    }
}

/// The sign of a level, whose shape tells as much as its colour.
fn sign(of: Level, cx: &gpui_kit::App) -> AnyElement {
    let (sign, colour, name) = level(of, cx);
    any(div()
        .id("level")
        .role(gpui_kit::Role::Image)
        .aria_label(name)
        .flex()
        .child(icon(sign, 18.0).text_color(ink(colour))))
}

fn fault(message: &Message, cx: &gpui_kit::App) -> Div {
    notice(Level::Fault, message.text(look(cx).language).to_owned(), cx)
}

impl Render for Help {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = room(window, cx) >= TWO;
        let state = self.desk.read(cx).state.ready();
        let version = state.map(|state| state.version.clone()).unwrap_or_default();
        let column = || div().flex().flex_col().gap(u(40.0));
        let found = self.found(window, cx);
        let crashes = self.crash_reports(window, cx);
        let troubles = self.troubles(window, cx);
        let left = column().flex_1().min_w_0().child(found).children(crashes);
        let left = if room(window, cx) >= THREE {
            div()
                .flex()
                .items_start()
                .flex_1()
                .min_w_0()
                .gap(u(72.0))
                .child(left)
                .child(troubles.flex_1().min_w_0())
        } else {
            left.child(troubles)
        };
        let right = column()
            .child(self.ask_for_help(cx))
            .child(self.computer(cx))
            .child(faint(trf(cx, "app.version", &[("version", &version)]), cx));
        let content = if wide {
            div()
                .flex()
                .items_start()
                .gap(u(72.0))
                .child(left)
                .child(right.flex_none().w(u(380.0)))
        } else {
            div().flex().flex_col().gap(u(40.0)).child(left).child(right)
        };
        let again = button("look-again", Kind::Plain, None, tr(cx, "help.look_again"), cx)
            .disabled(self.diagnosis.is_waiting())
            .on_click(cx.listener(|help, _, _, cx| {
                help.diagnose(cx);
                help.ask_crashes(cx);
            }));
        let content = div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            // with the room a scrolled place keeps for frames and its bar this is under the title
            .pl(u(23.0))
            .child(scroll("help", &self.scroll, content.px(u(12.0)).pb(u(40.0))));
        work(tr(cx, "nav.help"), Some(any(again)), content)
    }
}
