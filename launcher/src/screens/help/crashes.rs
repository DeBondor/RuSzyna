// SPDX-License-Identifier: MPL-2.0
//! The reports of games which ended badly. They stay on this computer until the player gives one to somebody.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};
use rsz_launcher_core::date::Date;
use rsz_launcher_core::launcher::{RecordRequest, RecordResponse};
use rsz_launcher_core::run::CrashReport;
use rsz_launcher_core::text::Level;

use super::Help;
use crate::answer;
use crate::ask::ask_records;
use crate::assets::Icon;
use crate::desk::Dialog;
use crate::format;
use crate::load::Load;
use crate::screens::together::{home, tell_written};
use crate::text::tr;
use crate::theme::{ink, look, u};
use crate::ui::old::MONO;
use crate::ui::old::title;
use crate::ui::states::notice;
use crate::ui::{Kind, button, faint, icon_button, text, wrap};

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

    fn crash(&self, place: usize, report: &CrashReport, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let look = look(cx);
        let p = look.palette;
        // a report without a word of the program has at least the number it ended with
        let what = [
            report.note.as_ref().map(|note| note.message.clone()),
            Some(report.meaning.clone()),
            report.code.map(|code| code.to_string()),
        ];
        let what = what.into_iter().flatten().find(|words| !words.trim().is_empty());
        let mut facts = vec![format::date(Date::of(report.at), look.language)];
        facts.extend([&report.mark.scenery, &report.mark.build].into_iter().cloned());
        facts.retain(|fact| !fact.is_empty());
        let (read, save, gone) = (report.id.clone(), report.id.clone(), report.id.clone());
        div()
            .id(("crash-report", place))
            .flex()
            .flex_col()
            .gap(u(4.0))
            .py(u(8.0))
            .border_b_1()
            .border_color(ink(p.line))
            .child(
                div()
                    .font_family(MONO)
                    .font_weight(FontWeight::BOLD)
                    .text_size(u(14.5))
                    .line_height(u(20.0))
                    .child(text(report.id.clone())),
            )
            .child(faint(facts.join(" · "), cx))
            .children(what.map(|what| div().text_size(u(14.5)).line_height(u(20.0)).child(text(what))))
            .child(
                wrap(8.0)
                    .child(
                        button(
                            ("crash-read", place),
                            Kind::Plain,
                            Some(Icon::Document),
                            tr(cx, "help.report.read"),
                            cx,
                        )
                        .on_click(cx.listener(move |help, _, _, cx| help.read_crash(read.clone(), cx))),
                    )
                    .child(
                        button(
                            ("crash-save", place),
                            Kind::Plain,
                            Some(Icon::Folder),
                            tr(cx, "help.report.save"),
                            cx,
                        )
                        .on_click(cx.listener(move |help, _, _, cx| help.save_crash(save.clone(), cx))),
                    )
                    .child(
                        icon_button(
                            ("crash-remove", place),
                            Icon::Bin,
                            tr(cx, "help.crashes.remove"),
                            cx,
                        )
                        .on_click(
                            cx.listener(move |help, _, _, cx| help.remove_crash(Some(gone.clone()), cx)),
                        ),
                    ),
            )
    }

    /// The reports, if there are any.
    pub(super) fn crash_reports(&self, cx: &mut Context<Self>) -> Option<Div> {
        let part = div()
            .flex()
            .flex_col()
            .gap(u(6.0))
            .child(title(tr(cx, "help.crashes"), cx))
            .child(faint(tr(cx, "help.crashes.about"), cx));
        match &self.crashes {
            // most have none, so nothing is said of looking for them
            Load::Waiting => None,
            Load::Failed(message) => {
                let words = message.text(look(cx).language).to_owned();
                Some(part.child(notice(Level::Fault, words, cx)))
            }
            Load::Ready(all) if all.is_empty() => None,
            Load::Ready(all) => {
                let rows: Vec<_> = all
                    .iter()
                    .enumerate()
                    .map(|(place, report)| self.crash(place, report, cx))
                    .collect();
                let several = all.len() > 1;
                Some(part.children(rows).when(several, |this| {
                    this.child(
                        div().flex().child(
                            button(
                                "crashes-remove",
                                Kind::Quiet,
                                Some(Icon::Bin),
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
