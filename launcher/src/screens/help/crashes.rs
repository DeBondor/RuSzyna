// SPDX-License-Identifier: MPL-2.0
//! The reports of games which ended badly. They stay on this computer until the player gives one to somebody.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, SharedString, Window, div};
use rsz_launcher_core::launcher::{RecordRequest, RecordResponse};
use rsz_launcher_core::run::{CrashReport, Phase};

use super::rows::{Line, Which};
use super::troubles::prose;
use super::{Help, fault};
use crate::answer;
use crate::ask::ask_records;
use crate::desk::Dialog;
use crate::format;
use crate::load::Load;
use crate::logic::log::scenery_name;
use crate::screens::together::{home, tell_written};
use crate::text::{tr, trf};
use crate::theme::{look, u};
use crate::ui::{Kind, any, button, faint, heading, wrap};

/// How far the game had come when it ended.
fn phase(of: Phase) -> &'static str {
    match of {
        Phase::Startup => "help.crashes.startup",
        Phase::Graphics => "help.crashes.graphics",
        Phase::Loading => "help.crashes.loading",
        Phase::FirstFrame => "help.crashes.first",
        Phase::Running => "help.crashes.running",
    }
}

impl Help {
    /// Asks which reports there are.
    pub(super) fn ask_crashes(&mut self, cx: &mut Context<Self>) {
        self.send_crashes(RecordRequest::Crashes {}, cx);
    }

    fn send_crashes(&mut self, request: RecordRequest, cx: &mut Context<Self>) {
        let backend = self.desk.read(cx).backend();
        ask_records(&backend, request, cx, |help, result, cx| {
            help.crashes = answer!(result, RecordResponse::Crashes(all) => all).into();
            cx.notify();
        });
    }

    /// Deletes a report, or all of them, after a question.
    fn remove_crash(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let name = match &id {
            Some(_) => "help.crashes.remove",
            None => "help.crashes.remove_all",
        };
        let words = (tr(cx, name), tr(cx, "help.crashes.remove.body"), tr(cx, name));
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let request = RecordRequest::RemoveCrash { id: id.clone() };
                    let _gone = this.update(cx, |help, cx| help.send_crashes(request, cx));
                },
                cx,
            );
        });
    }

    fn read_crash(&mut self, id: String, cx: &mut Context<Self>) {
        let backend = self.desk.read(cx).backend();
        let title = id.clone();
        ask_records(
            &backend,
            RecordRequest::Crash { id },
            cx,
            move |help, result, cx| {
                help.desk.update(
                    cx,
                    |desk, cx| match answer!(result, RecordResponse::Text(text) => text) {
                        Ok(text) => {
                            let dialog = Dialog::Read {
                                title: title.into(),
                                text: text.into(),
                                file: None,
                            };
                            desk.show(dialog, cx);
                        }
                        Err(message) => desk.tell_failure(&message, cx),
                    },
                );
            },
        );
    }

    fn save_crash(&mut self, id: String, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_new_path(&home(), Some(&format!("{id}.txt")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else {
                return;
            };
            let _gone = this.update(cx, |this, cx| {
                let backend = this.desk.read(cx).backend();
                ask_records(
                    &backend,
                    RecordRequest::SaveCrash { id, to },
                    cx,
                    |this, result, cx| {
                        tell_written(
                            &this.desk,
                            answer!(result, RecordResponse::File(file) => file),
                            cx,
                        );
                    },
                );
            });
        })
        .detach();
    }

    fn crash(&self, place: usize, report: &CrashReport, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let day = format::day(
            report.at,
            format::now(),
            language,
            &tr(cx, "today"),
            &tr(cx, "yesterday"),
        );
        let mut about = Vec::new();
        if !report.mark.scenery.is_empty() {
            let board = self.desk.read(cx).board.ready();
            about.push(scenery_name(
                &report.mark.scenery,
                board.map(|board| &**board),
                language,
            ));
        }
        if !report.mark.build.is_empty() {
            let version = [("version", report.mark.build.as_str())];
            about.push(trf(cx, "help.version", &version).to_string());
        }
        // what the system calls it is in the report. Here it is told what the player saw
        let mut what = tr(cx, phase(report.mark.phase)).to_string();
        if let Some(seconds) = report.seconds.filter(|seconds| *seconds >= 60) {
            let time = format::duration(seconds);
            what.push(' ');
            what.push_str(&trf(cx, "help.crashes.after", &[("time", &time)]));
        }
        let (read, save, gone) = (report.id.clone(), report.id.clone(), report.id.clone());
        let deeds = wrap(8.0)
            .child(
                button(
                    ("crash-read", place),
                    Kind::Plain,
                    None,
                    tr(cx, "help.report.read"),
                    cx,
                )
                .on_click(cx.listener(move |help, _, _, cx| help.read_crash(read.clone(), cx))),
            )
            .child(
                button(
                    ("crash-save", place),
                    Kind::Plain,
                    None,
                    tr(cx, "help.report.save"),
                    cx,
                )
                .on_click(cx.listener(move |help, _, _, cx| help.save_crash(save.clone(), cx))),
            )
            .child(
                button(
                    ("crash-remove", place),
                    Kind::Grave,
                    None,
                    tr(cx, "help.crashes.remove"),
                    cx,
                )
                .on_click(cx.listener(move |help, _, _, cx| help.remove_crash(Some(gone.clone()), cx))),
            );
        let more = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(12.0))
            .child(prose(what))
            .child(deeds)
            .child(faint(report.id.clone(), cx));
        let line = Line {
            which: Which::Crash(report.id.clone()),
            id: ("crash-report", place).into(),
            sign: None,
            name: day.into(),
            about: (!about.is_empty()).then(|| SharedString::from(about.join(" · "))),
        };
        // the newest is the one somebody came for
        self.opening(line, place == 0, Some(any(more)), window, cx)
    }

    /// The reports, if there are any.
    pub(super) fn crash_reports(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let part = div()
            .flex()
            .flex_col()
            .items_stretch()
            .child(heading(tr(cx, "help.crashes")).pb(u(8.0)));
        match &self.crashes {
            // most have none, so nothing is said of looking for them
            Load::Waiting => None,
            // the same trouble with the disk is told once
            Load::Failed(_) if matches!(self.diagnosis, Load::Failed(_)) => None,
            Load::Failed(message) => Some(part.child(fault(message, cx))),
            Load::Ready(all) if all.is_empty() => None,
            Load::Ready(all) => {
                let rows: Vec<_> = all
                    .iter()
                    .enumerate()
                    .map(|(place, report)| self.crash(place, report, window, cx))
                    .collect();
                let several = all.len() > 1;
                Some(part.children(rows).when(several, |this| {
                    this.child(
                        div().flex().ml(u(-10.0)).child(
                            button(
                                "crashes-remove",
                                Kind::Quiet,
                                None,
                                tr(cx, "help.crashes.remove_all"),
                                cx,
                            )
                            .on_click(cx.listener(|help, _, _, cx| help.remove_crash(None, cx))),
                        ),
                    )
                }))
            }
        }
    }
}
